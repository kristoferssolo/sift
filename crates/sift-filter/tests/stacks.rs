//! Verdicts on every stack of an item, for tools that judge a filter by
//! base types alone
#![cfg(test)]

use std::sync::LazyLock;

use proptest::prelude::*;
use sift_filter::{BaseTypes, Context, Document, Verdict};
use sift_game::Game;
use sift_item::{Item, Language, parse};

const GAME: Game = Game::Poe1;
static BASES: LazyLock<BaseTypes> = LazyLock::new(|| BaseTypes::baseline(GAME).unwrap());

fn context() -> Context<'static> {
    Context::new(GAME).with_base_types(&BASES)
}

fn vaal_orb() -> Item {
    let text = "Item Class: Stackable Currency\nRarity: Currency\nVaal Orb\n";
    parse(text, GAME, Language::English).unwrap()
}

/// Line of the deciding rule for a stack; `Err` when it is undecided
fn decides(filter: &Document, context: &Context<'_>, size: u32) -> Result<Option<usize>, ()> {
    match filter
        .verdict(&vaal_orb(), &context.with_stack_size(size))
        .unwrap()
    {
        Verdict::Matched { block, .. } => Ok(Some(block.header().number())),
        Verdict::Unmatched => Ok(None),
        Verdict::Unknown { .. } => Err(()),
    }
}

fn sizes(filter: &str) -> Vec<u32> {
    let filter = Document::parse(filter, GAME);
    filter.stack_sizes(&vaal_orb(), &context())
}

#[test]
fn only_rules_that_can_decide_tell_stacks_apart() {
    for (filter, expected) in [
        ("Show\n\tClass \"Currency\"\n", &[1][..]),
        ("Show\n\tStackSize >= 5\n", &[1, 4, 5, 6]),
        (
            "Show\n\tStackSize >= 5\nHide\n\tStackSize < 2\n",
            &[1, 2, 3, 4, 5, 6],
        ),
        ("Show\n\tStackSize == 1\n", &[1, 2]),
        // Not about this item, or never reached
        ("Show\n\tStackSize >= 5\n\tClass \"Rings\"\n", &[1]),
        ("Show\n\tClass \"Currency\"\nShow\n\tStackSize >= 5\n", &[1]),
        // Reached, as the first rule only decorates
        ("Show\n\tContinue\nShow\n\tStackSize >= 5\n", &[1, 4, 5, 6]),
    ] {
        assert_eq!(sizes(filter), expected, "{filter}");
    }
}

#[test]
fn a_stack_size_replaces_the_one_of_the_item() {
    let filter = Document::parse("Show\n\tStackSize >= 5\n", GAME);
    let item =
        "Item Class: Stackable Currency\nRarity: Currency\nVaal Orb\n--------\nStack Size: 7/20\n";
    let item = parse(item, GAME, Language::English).unwrap();
    let matches = |context: &Context<'_>| {
        matches!(
            filter.verdict(&item, context).unwrap(),
            Verdict::Matched { .. }
        )
    };
    assert!(matches(&context()));
    assert!(!matches(&context().with_stack_size(4)));
}

#[test]
fn a_plain_item_has_nothing_of_gear() {
    let plain = context().with_plain_item();
    for (condition, matches) in [
        ("MemoryStrands >= 1", Some(false)),
        ("Replica True", Some(false)),
        ("BlightedMap True", Some(false)),
        // Could match without the property, or every item has it
        ("MemoryStrands >= 0", None),
        ("MemoryStrands < 5", None),
        ("Replica False", None),
        ("AreaLevel >= 80", None),
        ("DropLevel >= 1", None),
        ("StackSize >= 1", Some(true)),
    ] {
        let filter = Document::parse(format!("Show\n\t{condition}\n"), GAME);
        let decided = decides(&filter, &plain, 1).ok().map(|rule| rule.is_some());
        assert_eq!(decided, matches, "{condition}");
        if matches == Some(false) {
            assert_eq!(decides(&filter, &context(), 1), Err(()), "{condition}");
        }
    }
}

#[test]
fn a_base_type_tells_its_class() {
    assert_eq!(BASES.class("Vaal Orb"), Some("Stackable Currency"));
    assert_eq!(BASES.class("The Doctor"), Some("Divination Cards"));
    assert_eq!(BASES.class("Vaal"), None);
}

proptest! {
    /// Every size between two of them is treated like the lower one
    #[test]
    fn the_sizes_cover_every_stack(
        rules in prop::collection::vec(
            (prop::sample::select(vec!["<", "<=", "=", ">=", ">", "==", "!="]), 0_u32..12, any::<bool>()),
            0..5,
        ),
        size in 1_u32..20,
    ) {
        let text: String = rules
            .into_iter()
            .map(|(operator, number, goes_on)| {
                let goes_on = if goes_on { "\tContinue\n" } else { "" };
                format!("Show\n\tStackSize {operator} {number}\n{goes_on}")
            })
            .collect::<Vec<_>>()
            .concat();
        let filter = Document::parse(text, GAME);
        let sizes = filter.stack_sizes(&vaal_orb(), &context());
        let like = sizes.iter().rev().find(|&&listed| listed <= size).unwrap();
        prop_assert_eq!(
            decides(&filter, &context(), size),
            decides(&filter, &context(), *like)
        );
    }
}
