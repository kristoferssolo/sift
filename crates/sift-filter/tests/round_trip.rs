//! Parse then serialize gives the input back byte for byte
#![cfg(test)]

use proptest::{prelude::*, sample::select};
use sift_filter::{Document, LineEnding, LineKind, Statement, Visibility};
use sift_game::Game;

const FIXTURES: [(Game, &str, &[u8]); 4] = [
    (
        Game::Poe1,
        "poe1/showcase",
        include_bytes!("fixtures/poe1/showcase.filter"),
    ),
    (
        Game::Poe1,
        "poe1/crlf-bom",
        include_bytes!("fixtures/poe1/crlf-bom.filter"),
    ),
    (
        Game::Poe2,
        "poe2/showcase",
        include_bytes!("fixtures/poe2/showcase.filter"),
    ),
    (
        Game::Poe2,
        "poe2/mixed-endings",
        include_bytes!("fixtures/poe2/mixed-endings.filter"),
    ),
];

#[test]
fn fixtures_round_trip_byte_for_byte() {
    for (game, name, bytes) in FIXTURES {
        let document = Document::from_bytes(bytes.to_vec(), game).unwrap();
        assert_eq!(document.to_string().as_bytes(), bytes, "{name}");
    }
}

#[test]
fn well_formed_fixtures_have_no_diagnostics() {
    for (game, name, bytes) in FIXTURES.iter().take(3) {
        let document = Document::from_bytes(bytes.to_vec(), *game).unwrap();
        assert_eq!(document.diagnostics(), [], "{name}");
    }
}

#[test]
fn bom_and_crlf_are_kept_per_line() {
    let (game, _, bytes) = FIXTURES[1];
    let document = Document::from_bytes(bytes.to_vec(), game).unwrap();
    assert!(document.has_bom());
    assert!(
        document
            .lines()
            .all(|line| line.ending() == LineEnding::CrLf)
    );
    assert_eq!(
        document.line(1).unwrap().text(),
        "# Sift PoE1 CRLF filter with a byte order mark"
    );
    let visibilities: Vec<_> = document.blocks().map(|b| b.visibility()).collect();
    assert_eq!(
        visibilities,
        [Visibility::Show, Visibility::Show, Visibility::Hide]
    );
}

#[test]
fn structure_of_the_poe2_showcase() {
    let (game, _, bytes) = FIXTURES[2];
    let document = Document::from_bytes(bytes.to_vec(), game).unwrap();
    let statements: Vec<_> = document.statements().collect();
    assert_eq!(statements.len(), 13);
    let Statement::Import(import) = statements[11] else {
        panic!("expected the import");
    };
    assert_eq!(import.path(), Some("poe2-shared.filter"));
    assert!(!import.is_optional());
    let minimal = document
        .blocks()
        .find(|b| b.visibility() == Visibility::Minimal)
        .unwrap();
    assert_eq!(
        minimal.header().comment(),
        Some("# $type->rares $tier->rest")
    );
    let span = minimal.span();
    assert_eq!(document.line(span.last).unwrap().text(), "\tSetFontSize 30");
    assert_eq!(minimal.lines().count(), 4);
}

#[test]
fn mixed_endings_keep_every_line() {
    let (game, _, bytes) = FIXTURES[3];
    let document = Document::from_bytes(bytes.to_vec(), game).unwrap();
    let endings: Vec<_> = document.lines().map(|line| line.ending()).collect();
    assert_eq!(endings.first(), Some(&LineEnding::CrLf));
    assert_eq!(endings.get(1), Some(&LineEnding::Lf));
    assert_eq!(endings.last(), Some(&LineEnding::None));
    // A lone CR ends a line
    let cr = document.line(19).unwrap();
    assert_eq!(
        (cr.text(), cr.ending(), cr.kind()),
        (" ", LineEnding::Cr, LineKind::Blank)
    );
    assert_eq!(document.blocks().count(), 5);
}

#[test]
fn lone_carriage_returns_separate_lines() {
    let text = "Hide\rClass \"Currency\"\rShow # x\r\tRarity Rare\r";
    let document = Document::parse(text, Game::Poe1);
    assert_eq!(document.to_string(), text);
    assert_eq!(document.diagnostics(), []);
    let spans: Vec<_> = document
        .blocks()
        .map(|b| {
            (
                b.visibility(),
                b.span().first,
                b.span().last,
                b.rules().count(),
            )
        })
        .collect();
    assert_eq!(
        spans,
        [(Visibility::Hide, 1, 2, 1), (Visibility::Show, 3, 4, 1)]
    );
}

/// Fragments that stress the lexer and the line classifier
fn fragment() -> impl Strategy<Value = String> {
    prop_oneof![
        select(vec![
            "Show",
            "Hide",
            "Minimal",
            "show",
            "Import",
            "Optional",
            "Continue",
            "BaseType",
            "Class",
            "ItemLevel",
            "Sockets",
            "Rarity",
            "SetFontSize",
            "HasExplicitMod",
            "Unknown",
            "\"",
            "\"Orb\"",
            "#",
            "# c",
            "=",
            "==",
            "!",
            "!=",
            "<",
            "<=",
            ">",
            ">=",
            "=<",
            " ",
            "  ",
            "\t",
            "\r",
            "\n",
            "\r\n",
            "\u{FEFF}",
            "5GGG",
            "True",
            "-1",
            "255",
            "Rare",
            "é",
            "日本",
        ])
        .prop_map(str::to_owned),
        any::<String>(),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn parse_then_serialize_is_identity(parts in prop::collection::vec(fragment(), 0..40)) {
        let text = parts.concat();
        for game in [Game::Poe1, Game::Poe2] {
            let document = Document::parse(text.clone(), game);
            prop_assert_eq!(document.to_string(), text.as_str());
        }
    }

    #[test]
    fn arbitrary_bytes_never_panic(bytes in prop::collection::vec(any::<u8>(), 0..256)) {
        if let Ok(document) = Document::from_bytes(bytes.clone(), Game::Poe1) {
            prop_assert_eq!(document.to_string().into_bytes(), bytes);
        }
    }
}
