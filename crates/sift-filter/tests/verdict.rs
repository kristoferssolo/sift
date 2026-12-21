//! Verdicts for `sift-item` fixture items
#![cfg(test)]

use std::{fs, path::Path, sync::LazyLock};

use sift_filter::{
    BaseTypes, Condition, Context, Document, Keyword, Undecided, Verdict, Visibility,
};
use sift_game::Game;
use sift_item::{Item, Language, parse};

static POE1: LazyLock<Document> =
    LazyLock::new(|| Document::parse(include_str!("fixtures/poe1/showcase.filter"), Game::Poe1));
static POE2: LazyLock<Document> =
    LazyLock::new(|| Document::parse(include_str!("fixtures/poe2/showcase.filter"), Game::Poe2));
static BASES: LazyLock<[BaseTypes; 2]> = LazyLock::new(|| {
    [
        BaseTypes::baseline(Game::Poe1).unwrap(),
        BaseTypes::baseline(Game::Poe2).unwrap(),
    ]
});

fn item(game: Game, name: &str) -> Item {
    let dir = match game {
        Game::Poe1 => "poe1",
        Game::Poe2 => "poe2",
    };
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../sift-item/tests/fixtures")
        .join(dir)
        .join(name);
    parse(&fs::read_to_string(path).unwrap(), game, Language::English).unwrap()
}

/// Header comment and line span of the deciding block
fn matched<'d>(verdict: &Verdict<'d>) -> (Visibility, Option<&'d str>, usize, usize) {
    let Verdict::Matched { block, .. } = verdict else {
        panic!("expected a match, got {verdict:?}");
    };
    let span = block.span();
    (
        block.visibility(),
        block.header().comment(),
        span.first,
        span.last,
    )
}

/// Keywords of the conditions that stopped matching
fn undecided(verdict: &Verdict<'_>) -> Vec<Keyword> {
    let Verdict::Unknown {
        at: Undecided::Block { rules, .. },
        ..
    } = verdict
    else {
        panic!("expected an undecided block, got {verdict:?}");
    };
    rules.iter().map(sift_filter::Rule::keyword).collect()
}

fn poe1(name: &str) -> Verdict<'static> {
    POE1.verdict(&item(Game::Poe1, name), &Context::new(Game::Poe1))
        .unwrap()
}

#[test]
fn poe1_items_find_their_blocks() {
    let cases = [
        ("currency-chaos-orb.txt", "# $type->currency $tier->stack"),
        ("divination-card.txt", "# $type->divination"),
        (
            "mirrored-unique-amulet.txt",
            "# $type->exotic $tier->mirrored",
        ),
        (
            "rare-body-armour-advanced.txt",
            "# $type->exotic $tier->sixlink",
        ),
        (
            "influenced-fractured-boots-advanced.txt",
            "# $type->exotic $tier->influence",
        ),
        (
            "rare-ring-basic.txt",
            "# $type->rare $tier->corrupted-jewellery",
        ),
        ("unidentified-rare-helmet.txt", "# $type->rare $tier->unid"),
    ];
    for (name, comment) in cases {
        let verdict = poe1(name);
        let (visibility, found, first, last) = matched(&verdict);
        assert_eq!(
            (visibility, found),
            (Visibility::Show, Some(comment)),
            "{name}"
        );
        assert!(first < last, "{name}");
        assert_eq!(verdict.span().map(|s| s.first), Some(first));
    }
}

#[test]
fn chaos_orb_span_covers_header_to_last_action() {
    let verdict = poe1("currency-chaos-orb.txt");
    let (_, _, first, last) = matched(&verdict);
    assert_eq!(
        POE1.line(first).unwrap().text(),
        "Show # $type->currency $tier->stack"
    );
    assert_eq!(
        POE1.line(last).unwrap().text(),
        "\tDisableDropSoundIfAlertSound"
    );
}

#[test]
fn conditions_the_clipboard_cannot_answer_stay_unknown() {
    assert_eq!(
        undecided(&poe1("support-gem.txt")),
        [Keyword::Condition(Condition::TransfiguredGem)]
    );
    assert_eq!(
        undecided(&poe1("rare-map-corrupted.txt")),
        [Keyword::Condition(Condition::BlightedMap)]
    );
    assert_eq!(
        undecided(&poe1("normal-superior-base.txt")),
        [
            Keyword::Condition(Condition::ArchnemesisMod),
            Keyword::Condition(Condition::HasCruciblePassiveTree),
            Keyword::Condition(Condition::ZanaMemory),
        ]
    );
    let verdict = poe1("support-gem.txt");
    assert_eq!(verdict.visibility(), None);
}

#[test]
fn area_level_decides_when_the_context_knows_it() {
    let flask = item(Game::Poe1, "magic-life-flask-advanced.txt");
    let unknown = POE1.verdict(&flask, &Context::new(Game::Poe1)).unwrap();
    assert_eq!(
        undecided(&unknown),
        [Keyword::Condition(Condition::AreaLevel)]
    );
    let context = Context::new(Game::Poe1).with_area_level(40);
    let verdict = POE1.verdict(&flask, &context).unwrap();
    assert_eq!(matched(&verdict).1, Some("# $type->leveling $tier->area"));
}

#[test]
fn poe2_items_find_their_blocks() {
    let context = Context::new(Game::Poe2).with_base_types(&BASES[1]);
    let cases = [
        (
            "ee2-rare-map.txt",
            Some("# %H5 $type->waystones $tier->t15"),
        ),
        (
            "currency-exalted-orb.txt",
            Some("# $type->currency $tier->exalted"),
        ),
        ("rune-socketable.txt", Some("# $type->runes")),
        (
            "ee2-unidentified-tier.txt",
            Some("# $type->jewellery $tier->unid"),
        ),
    ];
    for (name, comment) in cases {
        let verdict = POE2.verdict(&item(Game::Poe2, name), &context).unwrap();
        assert_eq!(matched(&verdict).1, comment, "{name}");
    }
}

#[test]
fn minimal_blocks_and_imports() {
    let context = Context::new(Game::Poe2);
    let rare = item(Game::Poe2, "ee2-wand-rare-item.txt");
    let verdict = POE2.verdict(&rare, &context).unwrap();
    assert_eq!(verdict.visibility(), Some(Visibility::Minimal));
    // A normal item falls through every block to the import
    let normal = item(Game::Poe2, "ee2-normal-shield.txt");
    let verdict = POE2.verdict(&normal, &context).unwrap();
    let Verdict::Unknown {
        at: Undecided::Import(import),
        ..
    } = verdict
    else {
        panic!("expected the import, got {verdict:?}");
    };
    assert_eq!(import.path(), Some("poe2-shared.filter"));
}

#[test]
fn base_types_resolve_magic_names_with_game_data() {
    let filter = Document::parse("Show\n\tBaseType == \"Temple Maul\"\nHide\n", Game::Poe2);
    let mace = item(Game::Poe2, "ee2-magic-item.txt");
    let without = filter.verdict(&mace, &Context::new(Game::Poe2)).unwrap();
    assert_eq!(
        undecided(&without),
        [Keyword::Condition(Condition::BaseType)]
    );
    let context = Context::new(Game::Poe2).with_base_types(&BASES[1]);
    let with = filter.verdict(&mace, &context).unwrap();
    assert_eq!(with.visibility(), Some(Visibility::Show));

    let superior = item(Game::Poe2, "ee2-normal-item.txt");
    let filter = Document::parse("Show\n\tBaseType == \"Divine Crown\"\n", Game::Poe2);
    assert_eq!(
        filter.verdict(&superior, &context).unwrap().visibility(),
        Some(Visibility::Show)
    );
    let gem = item(Game::Poe2, "ee2-uncut-skill-gem.txt");
    let filter = Document::parse("Show\n\tBaseType == \"Uncut Skill Gem\"\n", Game::Poe2);
    assert_eq!(
        filter.verdict(&gem, &context).unwrap().visibility(),
        Some(Visibility::Show)
    );
    let unknown = filter.verdict(&gem, &Context::new(Game::Poe2)).unwrap();
    assert_eq!(
        undecided(&unknown),
        [Keyword::Condition(Condition::BaseType)]
    );
}

#[test]
fn continue_lets_later_blocks_override() {
    let filter = Document::parse(
        "Hide\n\tClass \"Currency\"\n\tContinue\n\nShow\n\tStackSize >= 10\n\nShow\n\tRarity Rare\n",
        Game::Poe1,
    );
    let context = Context::new(Game::Poe1);
    let chaos = item(Game::Poe1, "currency-chaos-orb.txt");
    let Verdict::Matched { block, continued } = filter.verdict(&chaos, &context).unwrap() else {
        panic!("expected a match");
    };
    // No later block matches a stack of 7, so the continued Hide decides
    assert_eq!(block.visibility(), Visibility::Hide);
    assert!(continued.is_empty());

    let filter = Document::parse(
        "Hide\n\tClass \"Currency\"\n\tContinue\n\nShow\n\tStackSize >= 5\n",
        Game::Poe1,
    );
    let Verdict::Matched { block, continued } = filter.verdict(&chaos, &context).unwrap() else {
        panic!("expected a match");
    };
    assert_eq!(block.visibility(), Visibility::Show);
    assert_eq!(block.span().first, 5);
    assert_eq!(continued.len(), 1);
    assert_eq!(continued[0].span().first, 1);
}

#[test]
fn malformed_headers_and_unnamed_explicit_mods_stay_unknown() {
    let chaos = item(Game::Poe1, "currency-chaos-orb.txt");
    let context = Context::new(Game::Poe1);
    let filter = Document::parse("Hide unexpected\nShow\n", Game::Poe1);
    assert_eq!(undecided(&filter.verdict(&chaos, &context).unwrap()), []);

    let jewel = item(Game::Poe1, "unique-jewel-advanced.txt");
    let filter = Document::parse("Show\n\tHasExplicitMod \"Anything\"\nHide\n", Game::Poe1);
    assert_eq!(
        undecided(&filter.verdict(&jewel, &context).unwrap()),
        [Keyword::Condition(Condition::HasExplicitMod)]
    );
}

#[test]
fn unmatched_items_show_and_games_must_agree() {
    let filter = Document::parse("Hide\n\tRarity Unique\n", Game::Poe1);
    let chaos = item(Game::Poe1, "currency-chaos-orb.txt");
    let verdict = filter.verdict(&chaos, &Context::new(Game::Poe1)).unwrap();
    assert!(matches!(verdict, Verdict::Unmatched));
    assert_eq!(verdict.visibility(), Some(Visibility::Show));
    assert!(filter.verdict(&chaos, &Context::new(Game::Poe2)).is_err());
}

#[test]
fn operators_and_value_forms() {
    let boots = item(Game::Poe1, "influenced-fractured-boots-advanced.txt");
    let context = Context::new(Game::Poe1);
    let cases: [(&str, bool); 22] = [
        ("Class \"Boot\"", true),
        ("Class == \"Boot\"", false),
        ("Class == \"Boots\"", true),
        ("Class ! \"Gloves\"", true),
        ("Class != \"Boots\"", false),
        ("BaseType \"Two-Toned\"", true),
        ("Rarity > Magic", true),
        ("Rarity Normal Magic", false),
        ("ItemLevel 85 86", true),
        ("ItemLevel != 86", false),
        ("ItemLevel > 86", false),
        ("Sockets 4", true),
        ("Sockets >= 4BB", true),
        ("Sockets >= 4BBB", false),
        ("SocketGroup RGB", true),
        ("LinkedSockets >= 4", true),
        ("HasInfluence None", false),
        ("HasInfluence Crusader", true),
        (
            "HasExplicitMod >=2 \"Cheetah\" \"of the Lightning\" \"of Haast\"",
            true,
        ),
        ("HasExplicitMod == \"Cheetah\"", false),
        ("FracturedItem True", true),
        ("HasImplicitMod True", true),
    ];
    for (rule, expected) in cases {
        // A trailing Hide tells a false block apart from the default Show
        let filter = Document::parse(format!("Show\n\t{rule}\nHide\n"), Game::Poe1);
        assert_eq!(filter.diagnostics(), [], "{rule}");
        let verdict = filter.verdict(&boots, &context).unwrap();
        let expected = if expected {
            Visibility::Show
        } else {
            Visibility::Hide
        };
        assert_eq!(verdict.visibility(), Some(expected), "{rule}");
    }
}
