//! Condition evaluation against item facts

use sift_item::{Flag, Influence, Socket, Sockets};

use crate::{
    FilterRarity, InfluenceValue, SOCKET_LETTERS, SocketSpec, boolean,
    keyword::{Condition, ValueKind},
    matcher::facts::Facts,
    number,
    value::Operator,
};

/// Outcome of one condition
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Truth {
    Yes,
    No,
    /// The clipboard item does not carry the value the condition reads
    Unknown,
}

impl From<bool> for Truth {
    fn from(value: bool) -> Self {
        if value { Self::Yes } else { Self::No }
    }
}

impl From<Option<bool>> for Truth {
    fn from(value: Option<bool>) -> Self {
        value.map_or(Self::Unknown, Self::from)
    }
}

/// Evaluate a condition line that passed validation
pub(super) fn condition<'a>(
    condition: Condition,
    operator: Option<Operator>,
    args: impl ExactSizeIterator<Item = &'a str> + Clone,
    facts: &Facts<'_>,
) -> Truth {
    match read(condition, operator, args.clone(), facts) {
        Truth::Unknown if facts.plain && asks_for_property(condition, operator, args) => Truth::No,
        truth => truth,
    }
}

/// Whether the line matches only items that have a property which plain
/// items lack; `false` when it could match without it
fn asks_for_property<'a>(
    condition: Condition,
    operator: Option<Operator>,
    mut args: impl Iterator<Item = &'a str>,
) -> bool {
    let op = operator.unwrap_or(Operator::Equal);
    let every_item_has_it = matches!(
        condition,
        Condition::AlwaysShow
            | Condition::AreaLevel
            | Condition::BaseType
            | Condition::Class
            | Condition::DropLevel
            | Condition::Height
            | Condition::ItemLevel
            | Condition::Rarity
            | Condition::StackSize
            | Condition::Width
    );
    if every_item_has_it || op.is_negation() {
        return false;
    }
    match condition.value_kind() {
        ValueKind::Number => match op {
            Operator::Greater => true,
            Operator::GreaterEqual | Operator::Equal | Operator::Exact => {
                args.all(|arg| number(arg).is_some_and(|line| line > 0))
            }
            _ => false,
        },
        ValueKind::Boolean | ValueKind::BooleanOrNames => {
            args.all(|arg| boolean(arg) != Some(false))
        }
        ValueKind::Names => true,
        ValueKind::CountedNames | ValueKind::Rarity | ValueKind::Influence | ValueKind::Sockets => {
            false
        }
    }
}

fn read<'a>(
    condition: Condition,
    operator: Option<Operator>,
    args: impl ExactSizeIterator<Item = &'a str> + Clone,
    facts: &Facts<'_>,
) -> Truth {
    let op = operator.unwrap_or(Operator::Equal);
    let item = facts.item;
    match condition {
        Condition::AreaLevel => numbers(op, args, facts.area_level),
        Condition::ItemLevel => numbers(op, args, item.item_level()),
        Condition::GemLevel => numbers(op, args, item.gem_level()),
        // The client prints quality only when it matters
        Condition::Quality => numbers(op, args, Some(item.quality().unwrap_or(0))),
        Condition::StackSize => numbers(op, args, facts.stack_size),
        Condition::MapTier | Condition::WaystoneTier => numbers(op, args, item.map_tier()),
        Condition::UnidentifiedItemTier => numbers(op, args, facts.unidentified_tier()),
        Condition::LinkedSockets => numbers(
            op,
            args,
            u32::try_from(item.sockets().map_or(0, Sockets::max_links)).ok(),
        ),
        Condition::Class => names(op, args, item.class()),
        Condition::BaseType => names(op, args, facts.base_type),
        Condition::Rarity => rarity(op, args, facts.rarity()),
        Condition::Corrupted => booleans(op, args, Some(item.is_corrupted())),
        Condition::TwiceCorrupted => booleans(op, args, Some(facts.has_flag(Flag::TwiceCorrupted))),
        Condition::Mirrored => booleans(op, args, Some(item.is_mirrored())),
        Condition::Identified => booleans(op, args, Some(!item.is_unidentified())),
        Condition::FracturedItem => booleans(op, args, Some(facts.has_flag(Flag::Fractured))),
        Condition::SynthesisedItem => booleans(op, args, Some(facts.has_flag(Flag::Synthesised))),
        Condition::HasImplicitMod => booleans(op, args, Some(facts.has_implicit())),
        Condition::ShaperItem => influenced(op, args, facts, Influence::Shaper),
        Condition::ElderItem => influenced(op, args, facts, Influence::Elder),
        Condition::HasInfluence => influences(op, args, &facts.influences()),
        Condition::Sockets => sockets(op, args, item.sockets(), false),
        Condition::SocketGroup => sockets(op, args, item.sockets(), true),
        Condition::HasExplicitMod => counted_names(op, args, facts.explicit_mod_names()),
        _ => Truth::Unknown,
    }
}

fn numbers<'a>(op: Operator, mut args: impl Iterator<Item = &'a str>, value: Option<u32>) -> Truth {
    let Some(value) = value else {
        return Truth::Unknown;
    };
    let hit = |arg: &str| number(arg).is_some_and(|line| Operator::Equal.compare(&value, &line));
    Truth::from(match op {
        Operator::Equal | Operator::Exact => args.any(hit),
        Operator::Not | Operator::NotEqual => !args.any(hit),
        _ => args
            .next()
            .and_then(number)
            .is_some_and(|line| op.compare(&value, &line)),
    })
}

fn booleans<'a>(
    op: Operator,
    mut args: impl Iterator<Item = &'a str>,
    value: Option<bool>,
) -> Truth {
    let Some(value) = value else {
        return Truth::Unknown;
    };
    args.next()
        .and_then(boolean)
        .map_or(Truth::Unknown, |line| {
            Truth::from(op.compare(&value, &line))
        })
}

fn influenced<'a>(
    op: Operator,
    args: impl Iterator<Item = &'a str>,
    facts: &Facts<'_>,
    influence: Influence,
) -> Truth {
    booleans(
        op,
        args,
        Some(facts.item.influences().any(|i| i == influence)),
    )
}

/// `=` matches a substring of the value, `==` the whole value; `!` and `!=`
/// negate `=`
fn names<'a>(op: Operator, mut args: impl Iterator<Item = &'a str>, value: Option<&str>) -> Truth {
    let Some(value) = value else {
        return Truth::Unknown;
    };
    Truth::from(match op {
        Operator::Exact => args.any(|arg| arg == value),
        Operator::Not | Operator::NotEqual => !args.any(|arg| value.contains(arg)),
        _ => args.any(|arg| value.contains(arg)),
    })
}

/// `HasExplicitMod >=2 "A" "B"` counts item modifiers whose name matches any
/// listed name; without a count, one match is enough
fn counted_names<'a>(
    op: Operator,
    args: impl ExactSizeIterator<Item = &'a str> + Clone,
    mods: Option<Vec<&str>>,
) -> Truth {
    let Some(mods) = mods else {
        return Truth::Unknown;
    };
    let mut rest = args.clone();
    let count = (args.len() > 1)
        .then(|| rest.next().and_then(number))
        .flatten();
    let (names, name_op, count_op, wanted) = count
        .map_or((args, op, Operator::GreaterEqual, 1), |wanted| {
            (rest, Operator::Equal, op, wanted)
        });
    let exact = name_op == Operator::Exact;
    let matched = mods
        .iter()
        .filter(|name| {
            names.clone().any(|arg| {
                if exact {
                    arg == **name
                } else {
                    name.contains(arg)
                }
            })
        })
        .count();
    let matched = u32::try_from(matched).unwrap_or(u32::MAX);
    let truth = count_op.compare(&matched, &wanted);
    Truth::from(if name_op.is_negation() { !truth } else { truth })
}

fn rarity<'a>(
    op: Operator,
    mut args: impl Iterator<Item = &'a str>,
    value: Option<FilterRarity>,
) -> Truth {
    let Some(value) = value else {
        return Truth::Unknown;
    };
    let mut lines = args.by_ref().filter_map(FilterRarity::parse);
    Truth::from(match op {
        Operator::Equal | Operator::Exact => lines.any(|line| line == value),
        Operator::Not | Operator::NotEqual => !lines.any(|line| line == value),
        _ => lines.next().is_some_and(|line| op.compare(&value, &line)),
    })
}

/// `None` matches an item without influence
fn influences<'a>(
    op: Operator,
    mut args: impl Iterator<Item = &'a str>,
    value: &[Influence],
) -> Truth {
    let hit = |arg: &str| match InfluenceValue::parse(arg) {
        Some(InfluenceValue::Named(wanted)) => value.contains(&wanted),
        Some(InfluenceValue::Without) => value.is_empty(),
        None => false,
    };
    Truth::from(match op {
        Operator::Not | Operator::NotEqual => !args.any(hit),
        _ => args.any(hit),
    })
}

/// Colour counts in reference letter order
fn colours(group: &[Socket]) -> [u32; 6] {
    let mut counts = [0_u32; 6];
    for socket in group {
        let letter = match socket {
            Socket::Red => b'R',
            Socket::Green => b'G',
            Socket::Blue => b'B',
            Socket::Abyss => b'A',
            Socket::Delve => b'D',
            Socket::White => b'W',
            Socket::Rune => continue,
        };
        if let Some(slot) = SOCKET_LETTERS
            .iter()
            .position(|&l| l == letter)
            .and_then(|i| counts.get_mut(i))
        {
            *slot = slot.saturating_add(1);
        }
    }
    counts
}

/// The count compares with the operator; colour letters are minimums, which
/// the reference defines only for `=` and `>=` (and no operator)
fn spec_matches(op: Operator, spec: &SocketSpec, group: &[Socket]) -> Truth {
    let count = u32::try_from(group.len()).unwrap_or(u32::MAX);
    let count_ok = spec.count.is_none_or(|wanted| {
        let compare = if op.is_negation() {
            Operator::Equal
        } else {
            op
        };
        compare.compare(&count, &wanted)
    });
    if !spec.has_colours() {
        return Truth::from(count_ok);
    }
    if !matches!(
        op,
        Operator::Equal | Operator::GreaterEqual | Operator::Not | Operator::NotEqual
    ) {
        return Truth::Unknown;
    }
    let have = colours(group);
    let colours_ok = spec
        .colours
        .iter()
        .zip(have)
        .all(|(wanted, have)| have >= *wanted);
    Truth::from(count_ok && colours_ok)
}

fn sockets<'a>(
    op: Operator,
    args: impl Iterator<Item = &'a str>,
    value: Option<&Sockets>,
    grouped: bool,
) -> Truth {
    let all: Vec<Socket> =
        value.map_or_else(Vec::new, |s| s.groups().iter().flatten().copied().collect());
    let groups: Vec<&[Socket]> = match (grouped, value) {
        (true, Some(sockets)) => sockets.groups().iter().map(Vec::as_slice).collect(),
        (true, None) => Vec::new(),
        (false, _) => vec![all.as_slice()],
    };
    let mut any = Truth::No;
    for spec in args.filter_map(SocketSpec::parse) {
        for group in &groups {
            match spec_matches(op, &spec, group) {
                Truth::Yes => any = Truth::Yes,
                Truth::Unknown if any == Truth::No => any = Truth::Unknown,
                _ => {}
            }
        }
    }
    match (op.is_negation(), any) {
        (true, Truth::Yes) => Truth::No,
        (true, Truth::No) => Truth::Yes,
        (_, truth) => truth,
    }
}
