//! The ranked tiers of a filter

use std::collections::HashMap;

use sift_filter::{BlockId, Document, Operator};

/// A tier's place among those of its `$type`
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Rank {
    /// `s`, then `a` to `f`
    Letter(u8),
    /// `t1` and on, with an optional word as in `t1exalted`
    Number(u32),
}

impl Rank {
    fn of(tier: &str) -> Option<Self> {
        match tier.as_bytes() {
            [b's'] => return Some(Self::Letter(0)),
            [letter @ b'a'..=b'f'] => return Some(Self::Letter(*letter)),
            _ => {}
        }
        let rest = tier.strip_prefix('t')?;
        let word = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        let digits = rest.strip_suffix(word)?;
        word.bytes()
            .all(|byte| byte.is_ascii_alphabetic())
            .then(|| digits.parse().ok().map(Self::Number))
            .flatten()
    }

    /// The rank as players write it
    pub(super) fn label(self) -> String {
        match self {
            Self::Letter(0) => "S".to_owned(),
            Self::Letter(letter) => char::from(letter.to_ascii_uppercase()).to_string(),
            Self::Number(number) => format!("T{number}"),
        }
    }

    const fn is_like(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Letter(_), Self::Letter(_)) | (Self::Number(_), Self::Number(_))
        )
    }
}

pub(super) struct Rung<'d> {
    pub(super) rank: Rank,
    name: &'d str,
    pub(super) block: BlockId,
    pub(super) bases: Vec<&'d str>,
}

impl Rung<'_> {
    /// Whether the name is only the rank
    fn is_plain(&self) -> bool {
        self.name.bytes().skip(1).all(|byte| byte.is_ascii_digit())
    }
}

/// The ranked tiers of one `$type`, most valuable first
pub(super) struct Ladder<'d> {
    pub(super) kind: &'d str,
    pub(super) rungs: Vec<Rung<'d>>,
}

/// Every `$type` with two or more ranked tiers, in file order
pub(super) fn ladders(document: &Document) -> Vec<Ladder<'_>> {
    let mut places: HashMap<&str, usize> = HashMap::new();
    let mut ladders: Vec<Ladder<'_>> = Vec::new();
    for block in document.blocks().filter(|block| !block.continues()) {
        let Some(tag) = block.tier_tag() else {
            continue;
        };
        let line = block.base_line().ok();
        let list = line.filter(|line| line.operator() == Some(Operator::Exact));
        let (Some(rank), Some(list)) = (Rank::of(tag.tier), list) else {
            continue;
        };
        let rung = Rung {
            rank,
            name: tag.tier,
            block: block.id(),
            bases: list.args().collect(),
        };
        let place = *places.entry(tag.kind).or_insert(ladders.len());
        match ladders.get_mut(place) {
            Some(ladder) => ladder.rungs.push(rung),
            None => ladders.push(Ladder {
                kind: tag.kind,
                rungs: vec![rung],
            }),
        }
    }
    for ladder in &mut ladders {
        ladder.rungs.sort_by_key(|rung| rung.rank);
    }
    for ladder in &mut ladders {
        // `t4c` beside `t4` is a special case of that tier
        let plain: Vec<Rank> = ladder
            .rungs
            .iter()
            .filter(|rung| rung.is_plain())
            .map(|rung| rung.rank)
            .collect();
        ladder
            .rungs
            .retain(|rung| rung.is_plain() || !plain.contains(&rung.rank));
    }
    ladders.retain(|ladder| {
        // Two rules of one rank do not say which of them an item belongs in
        let ranked = |a: &Rung<'_>, b: &Rung<'_>| a.rank.is_like(b.rank) && a.rank < b.rank;
        ladder.rungs.len() > 1 && ladder.rungs.is_sorted_by(ranked)
    });
    ladders
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_read_numbers_and_letters_only() {
        for (tier, rank) in [
            ("t1", Some(Rank::Number(1))),
            ("t12", Some(Rank::Number(12))),
            ("t2divine", Some(Rank::Number(2))),
            ("s", Some(Rank::Letter(0))),
            ("b", Some(Rank::Letter(b'b'))),
            ("t", None),
            ("t1-2", None),
            ("restex", None),
            ("exhide", None),
            ("two", None),
            ("g", None),
            ("", None),
        ] {
            assert_eq!(Rank::of(tier), rank, "{tier}");
        }
        assert!(Rank::Letter(0) < Rank::Letter(b'a'));
    }
}
