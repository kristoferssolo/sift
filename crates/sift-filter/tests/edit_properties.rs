//! Any run of edits keeps the bytes it does not concern and can be undone
#![cfg(test)]

use std::{collections::HashSet, ops::Range};

use proptest::{
    collection::vec,
    option,
    prelude::*,
    sample::{Index, select},
};
use sift_filter::{
    AlertSound, Applied, BaseMove, Beam, Block, BlockId, Color, Condition, CustomSound, Document,
    Edit, Editor, EffectColor, FontSize, IconShape, IconSize, Keyword, LastBase, Line, LineEnding,
    MinimapIcon, Property, Setting, Severity, Sound, SoundFile, SoundId, Visibility, Volume,
};
use sift_game::Game;

const FIXTURES: [(Game, &str); 6] = [
    (Game::Poe1, include_str!("fixtures/poe1/tiers.filter")),
    (Game::Poe1, include_str!("fixtures/poe1/showcase.filter")),
    (Game::Poe1, include_str!("fixtures/poe1/crlf-bom.filter")),
    (Game::Poe2, include_str!("fixtures/poe2/tiers.filter")),
    (Game::Poe2, include_str!("fixtures/poe2/showcase.filter")),
    (
        Game::Poe2,
        include_str!("fixtures/poe2/mixed-endings.filter"),
    ),
];

fn source() -> impl Strategy<Value = (Game, String)> {
    let endings = select(vec![None, Some("\n"), Some("\r\n"), Some("\r")]);
    (select(FIXTURES.to_vec()), endings, any::<bool>()).prop_map(|((game, text), ending, cut)| {
        let text = ending.map_or_else(
            || text.to_owned(),
            |ending| text.replace("\r\n", "\n").replace('\n', ending),
        );
        let text = if cut { text.trim_end() } else { &text };
        (game, text.to_owned())
    })
}

fn color() -> impl Strategy<Value = Color> {
    (any::<[u8; 3]>(), option::of(any::<u8>())).prop_map(|([red, green, blue], alpha)| Color {
        red,
        green,
        blue,
        alpha,
    })
}

fn sound() -> impl Strategy<Value = Sound> {
    let volume = || option::of((0_u16..=300).prop_map(|volume| Volume::new(volume).unwrap()));
    prop_oneof![
        (1_u8..=16, volume(), any::<bool>()).prop_map(|(id, volume, positional)| {
            Sound::Alert(AlertSound {
                id: SoundId::new(id).unwrap(),
                volume,
                positional,
            })
        }),
        ("[a-z #;/é]{0,8}x", volume(), any::<bool>()).prop_map(|(file, volume, optional)| {
            Sound::Custom(CustomSound {
                file: SoundFile::new(file).unwrap(),
                volume,
                optional,
            })
        }),
    ]
}

fn setting() -> impl Strategy<Value = Setting> {
    let icon = (
        select(vec![IconSize::Large, IconSize::Medium, IconSize::Small]),
        select(EffectColor::ALL),
        select(IconShape::ALL),
    )
        .prop_map(|(size, color, shape)| MinimapIcon { size, color, shape });
    let beam = (select(EffectColor::ALL), any::<bool>())
        .prop_map(|(color, temporary)| Beam { color, temporary });
    prop_oneof![
        color().prop_map(Setting::TextColor),
        color().prop_map(Setting::BorderColor),
        color().prop_map(Setting::BackgroundColor),
        (1_u8..=45).prop_map(|size| Setting::FontSize(FontSize::new(size).unwrap())),
        option::of(icon).prop_map(Setting::MinimapIcon),
        option::of(beam).prop_map(Setting::Beam),
        option::of(sound()).prop_map(Setting::Sound),
    ]
}

/// An edit before its block and base type are picked from a document
#[derive(Clone, Debug)]
enum Plan {
    Visibility(Visibility),
    Set(Setting),
    Unset(Property),
    AddBase(&'static str),
    RemoveBase(Index, LastBase),
    MoveBase(Index, Index, LastBase),
    MoveBases(Vec<(Index, Index, Index)>, LastBase),
}

fn plan() -> impl Strategy<Value = (Index, Plan)> {
    let visibility = select(vec![
        Visibility::Show,
        Visibility::Hide,
        Visibility::Minimal,
    ]);
    let property = select(vec![
        Property::TextColor,
        Property::BorderColor,
        Property::BackgroundColor,
        Property::FontSize,
        Property::MinimapIcon,
        Property::Beam,
        Property::Sound,
    ]);
    let last = || select(vec![LastBase::Refuse, LastBase::CommentOut]);
    let plan = prop_oneof![
        1 => visibility.prop_map(Plan::Visibility),
        3 => setting().prop_map(Plan::Set),
        2 => property.prop_map(Plan::Unset),
        1 => select(vec!["Gold Ring", "Maelström Staff"]).prop_map(Plan::AddBase),
        2 => (any::<Index>(), last()).prop_map(|(base, last)| Plan::RemoveBase(base, last)),
        4 => (any::<Index>(), any::<Index>(), last())
            .prop_map(|(base, to, last)| Plan::MoveBase(base, to, last)),
        4 => (vec(any::<(Index, Index, Index)>(), 1..6), last())
            .prop_map(|(moves, last)| Plan::MoveBases(moves, last)),
    ];
    (any::<Index>(), plan)
}

/// Fit a plan to the document; `None` when no block can take it
fn resolve(document: &Document, at: Index, plan: Plan) -> Option<Edit> {
    let pick = |fits: fn(&Block<'_>) -> bool| {
        let blocks: Vec<_> = document.blocks().filter(fits).collect();
        (!blocks.is_empty()).then(|| *at.get(&blocks))
    };
    let base = |block: Block<'_>, index: Index| {
        let bases: Vec<_> = block.base_line().unwrap().args().collect();
        (*index.get(&bases)).to_owned()
    };
    Some(match plan {
        Plan::Visibility(to) => Edit::Visibility {
            block: pick(|_| true)?.id(),
            to,
        },
        Plan::Set(setting) => Edit::Set {
            block: pick(|_| true)?.id(),
            setting,
        },
        Plan::Unset(property) => Edit::Unset {
            block: pick(|_| true)?.id(),
            property,
        },
        Plan::AddBase(base) => Edit::AddBase {
            block: pick(|block| block.base_line().is_ok())?.id(),
            base: base.into(),
        },
        Plan::RemoveBase(index, last) => {
            let block = pick(|block| block.base_line().is_ok())?;
            Edit::RemoveBase {
                block: block.id(),
                base: base(block, index),
                last,
            }
        }
        Plan::MoveBase(index, to, last) => {
            let from = pick(|block| block.tiers().is_ok_and(|tiers| tiers.len() > 1))?;
            Edit::MoveBase {
                from: from.id(),
                to: to.get(&from.tiers().unwrap()).block.id(),
                base: base(from, index),
                last,
            }
        }
        Plan::MoveBases(moves, last) => {
            let tiers = pick(|block| block.tiers().is_ok_and(|tiers| tiers.len() > 1))?
                .tiers()
                .unwrap();
            let moves = moves.into_iter().map(|(from, to, index)| {
                let from = from.get(&tiers).block;
                BaseMove {
                    from: from.id(),
                    to: to.get(&tiers).block.id(),
                    base: base(from, index),
                }
            });
            Edit::MoveBases {
                moves: moves.collect(),
                last,
            }
        }
    })
}

/// Blocks an edit may rewrite; when it moves one base type, the one it may
/// comment out comes first
fn touched(edit: &Edit) -> Vec<BlockId> {
    match edit {
        Edit::Visibility { block, .. }
        | Edit::Set { block, .. }
        | Edit::Unset { block, .. }
        | Edit::AddBase { block, .. }
        | Edit::RemoveBase { block, .. } => vec![*block],
        Edit::MoveBase { from, to, .. } if from == to => vec![*from],
        Edit::MoveBase { from, to, .. } => vec![*from, *to],
        Edit::MoveBases { moves, .. } => {
            let mut ids: Vec<_> = moves.iter().flat_map(|m| [m.from, m.to]).collect();
            let mut seen = HashSet::new();
            ids.retain(|id| seen.insert(*id));
            ids
        }
    }
}

fn may_rewrite(edit: &Edit, keyword: Keyword) -> bool {
    use sift_filter::Action as A;
    let sounds = [
        A::PlayAlertSound,
        A::PlayAlertSoundPositional,
        A::CustomAlertSound,
        A::CustomAlertSoundOptional,
    ];
    let property = match edit {
        Edit::Visibility { .. } => return false,
        Edit::AddBase { .. }
        | Edit::RemoveBase { .. }
        | Edit::MoveBase { .. }
        | Edit::MoveBases { .. } => {
            return keyword == Keyword::Condition(Condition::BaseType);
        }
        Edit::Unset { property, .. } => *property,
        Edit::Set { setting, .. } => match setting {
            Setting::TextColor(_) => Property::TextColor,
            Setting::BorderColor(_) => Property::BorderColor,
            Setting::BackgroundColor(_) => Property::BackgroundColor,
            Setting::FontSize(_) => Property::FontSize,
            Setting::MinimapIcon(_) => Property::MinimapIcon,
            Setting::Beam(_) => Property::Beam,
            Setting::Sound(_) => Property::Sound,
        },
    };
    let Keyword::Action(action) = keyword else {
        return false;
    };
    match property {
        Property::TextColor => action == A::SetTextColor,
        Property::BorderColor => action == A::SetBorderColor,
        Property::BackgroundColor => action == A::SetBackgroundColor,
        Property::FontSize => action == A::SetFontSize,
        Property::MinimapIcon => action == A::MinimapIcon,
        Property::Beam => action == A::PlayEffect,
        Property::Sound => sounds.contains(&action),
    }
}

/// Whether the edit deletes the block's last line; a comment would keep it
fn deletes_last_line(block: Block<'_>, edit: &Edit) -> bool {
    let last = block.lines().last().unwrap();
    matches!(edit, Edit::Unset { .. })
        && last.comment().is_none()
        && block
            .rules()
            .any(|rule| rule.line().number() == last.number() && may_rewrite(edit, rule.keyword()))
}

/// Byte range from a block's header to the end of its last line's text, or of
/// its ending when the edit deletes that line
fn bytes(block: Block<'_>, edit: &Edit) -> Range<usize> {
    let last = block.lines().last().unwrap();
    let ending = if deletes_last_line(block, edit) {
        last.ending().as_str().len()
    } else {
        0
    };
    block.header().span().start..last.span().end.strict_add(ending)
}

/// Lines of a touched block that the edit must keep, with their endings
fn kept_lines(block: Block<'_>, edit: &Edit, commented_out: bool) -> Vec<(String, LineEnding)> {
    let mut rewritten: Vec<_> = block
        .rules()
        .filter(|rule| may_rewrite(edit, rule.keyword()))
        .map(|rule| rule.line().number())
        .collect();
    if matches!(edit, Edit::Visibility { .. }) {
        rewritten.push(block.header().number());
    }
    let commented = |line: Line<'_>| match line.tokens() {
        [] => line.text().to_owned(),
        _ => format!("#{}", line.text()),
    };
    if commented_out {
        return block
            .lines()
            .map(|line| (commented(line), line.ending()))
            .collect();
    }
    block
        .lines()
        .filter(|line| !rewritten.contains(&line.number()))
        .map(|line| (line.text().to_owned(), line.ending()))
        .collect()
}

fn errors(document: &Document) -> usize {
    let diagnostics = document.diagnostics().iter();
    diagnostics
        .filter(|d| d.severity == Severity::Error)
        .count()
}

fn check(before: &Document, edit: &Edit, applied: Applied, after: &Document) {
    let ids = touched(edit);
    let mut blocks: Vec<_> = ids.iter().map(|id| before.block(*id).unwrap()).collect();
    blocks.sort_by_key(|block| block.header().number());

    // Text before, between and after the touched blocks
    let (mut from, mut rest) = (0, after.text());
    for (index, block) in blocks.iter().enumerate() {
        let span = bytes(*block, edit);
        let gap = before.text().get(from..span.start).unwrap();
        let at = rest
            .find(gap)
            .unwrap_or_else(|| panic!("{gap:?} lost by {edit:?}"));
        assert!(index > 0 || at == 0, "{edit:?}");
        rest = rest.get(at.saturating_add(gap.len())..).unwrap();
        from = span.end;
    }
    let tail = before.text().get(from..).unwrap();
    assert!(rest.ends_with(tail), "{tail:?} lost by {edit:?}");

    // Lines inside them that the edit does not name, in order
    let mut lines = after.lines();
    for block in blocks {
        let commented_out = applied == Applied::CommentedOut
            && match edit {
                Edit::MoveBases { moves, .. } => {
                    let leaves = |name: &str| {
                        let id = block.id();
                        moves.iter().any(|m| m.from == id && m.base == name)
                    };
                    let mut names = block.base_line().unwrap().args();
                    names.all(leaves) && moves.iter().all(|m| m.to != block.id())
                }
                _ => ids.first() == Some(&block.id()),
            };
        for (text, ending) in kept_lines(block, edit, commented_out) {
            // The file's last line gains an ending when a new line follows it
            let kept = lines.any(|new| {
                new.text() == text && (new.ending() == ending || ending == LineEnding::None)
            });
            assert!(kept, "{text:?} with {ending:?} lost by {edit:?}");
        }
    }

    assert!(errors(after) <= errors(before), "{edit:?}");
    assert_eq!(before.has_bom(), after.has_bom());
    let endings = |document: &Document| -> Vec<LineEnding> {
        let mut endings: Vec<_> = document.lines().map(|line| line.ending()).collect();
        endings.dedup();
        endings.retain(|ending| *ending != LineEnding::None);
        endings.dedup();
        endings
    };
    if endings(before).len() == 1 {
        assert_eq!(endings(before), endings(after), "{edit:?}");
    }
}

fn run(game: Game, text: &str, plans: Vec<(Index, Plan)>) {
    let mut editor = Editor::new(Document::parse(text, game));
    let mut versions = vec![text.to_owned()];
    for (at, plan) in plans {
        let before = editor.document().clone();
        let Some(edit) = resolve(&before, at, plan) else {
            continue;
        };
        match editor.apply(&edit) {
            Ok(Applied::Unchanged) | Err(_) => assert_eq!(editor.document(), &before),
            Ok(applied) => {
                check(&before, &edit, applied, editor.document());
                versions.push(editor.document().text().to_owned());
                // Moves can trade a name between two tiers, so only they
                // have something to do twice
                let repeats = matches!(edit, Edit::MoveBases { .. });
                if applied != Applied::CommentedOut && !repeats {
                    assert_eq!(
                        editor.apply(&edit).unwrap_or(Applied::Unchanged),
                        Applied::Unchanged,
                        "{edit:?}"
                    );
                }
            }
        }
    }
    let modified = versions.last().unwrap() != text;
    assert_eq!(editor.is_modified(), modified);
    assert_eq!(editor.diff().is_empty(), !modified);

    for version in versions.iter().rev().skip(1) {
        assert!(editor.undo());
        assert_eq!(editor.document().text(), version);
    }
    assert!(!editor.undo());
    assert_eq!(editor.diff(), []);
    for version in versions.iter().skip(1) {
        assert!(editor.redo());
        assert_eq!(editor.document().text(), version);
    }
    assert!(!editor.redo());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn edits_keep_other_bytes_and_undo_exactly(
        (game, text) in source(),
        plans in vec(plan(), 1..12),
    ) {
        run(game, &text, plans);
    }
}

/// The first block's last line ends in `\r\n` and the line before it in `\n`
#[test]
fn a_deleted_line_takes_its_own_ending_and_no_other() {
    let text = include_str!("fixtures/poe2/mixed-endings.filter").trim_end();
    let without_last = text.strip_suffix("\tSetFontSize 32").unwrap();
    let without_both = without_last.replace(
        "\tItemLevel>=30\n\tSetFontSize 38\r\n\r\nshow",
        "\tItemLevel>=30\n\r\nshow",
    );
    assert_ne!(without_both, without_last);

    let mut editor = Editor::new(Document::parse(text, Game::Poe2));
    let blocks: Vec<_> = editor.document().blocks().map(|block| block.id()).collect();
    let deletions = [
        (*blocks.last().unwrap(), without_last),
        (*blocks.first().unwrap(), without_both.as_str()),
    ];
    for (block, expected) in deletions {
        let before = editor.document().clone();
        let property = Property::FontSize;
        let edit = Edit::Unset { block, property };
        let applied = editor.apply(&edit).unwrap();
        assert_eq!(editor.document().text(), expected);
        check(&before, &edit, applied, editor.document());
    }
}
