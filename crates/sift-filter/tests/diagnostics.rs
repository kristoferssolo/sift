//! Malformed input is reported with positions and kept verbatim
#![cfg(test)]

use sift_filter::{Diagnostic, DiagnosticKind, Document, EncodingError, LineKind, Severity};
use sift_game::Game;

fn positions(document: &Document) -> Vec<(usize, usize, Severity, DiagnosticKind)> {
    document
        .diagnostics()
        .iter()
        .map(|d| (d.line, d.column, d.severity, d.kind.clone()))
        .collect()
}

fn diagnose(text: &str, game: Game) -> Vec<(usize, usize, Severity, DiagnosticKind)> {
    let document = Document::parse(text, game);
    assert_eq!(document.to_string(), text, "round trip");
    positions(&document)
}

#[test]
fn mixed_endings_fixture_reports_each_problem_in_place() {
    let bytes = include_bytes!("fixtures/poe2/mixed-endings.filter");
    let document = Document::from_bytes(bytes.to_vec(), Game::Poe2).unwrap();
    assert_eq!(
        positions(&document),
        [
            (
                12,
                2,
                Severity::Warning,
                DiagnosticKind::UnknownKeyword("FutureCondition".into())
            ),
            (16, 11, Severity::Error, DiagnosticKind::UnterminatedQuote),
            (
                17,
                8,
                Severity::Error,
                DiagnosticKind::UnknownOperator("=<".into())
            ),
            (
                18,
                14,
                Severity::Error,
                DiagnosticKind::InvalidValue {
                    keyword: "SetFontSize".into(),
                    value: "huge".into()
                }
            ),
        ]
    );
    // The malformed block is still a block with all its lines
    let block = document.blocks().nth(2).unwrap();
    assert_eq!((block.span().first, block.span().last), (15, 18));
    assert_eq!(block.rules().filter(|r| !r.is_valid()).count(), 3);
}

#[test]
fn lines_outside_blocks_and_after_headers() {
    assert_eq!(
        diagnose("SetFontSize 40\nShow extra # ok\n", Game::Poe1),
        [
            (1, 1, Severity::Error, DiagnosticKind::OutsideBlock),
            (
                2,
                6,
                Severity::Error,
                DiagnosticKind::TrailingText("Show".into())
            ),
        ]
    );
    let document = Document::parse("SetFontSize 40\n", Game::Poe1);
    assert_eq!(document.line(1).unwrap().kind(), LineKind::Orphan);
}

#[test]
fn imports_need_a_quoted_name() {
    assert_eq!(
        diagnose(
            "Import shared.filter\nImport \"a.filter\" Maybe\n",
            Game::Poe1
        ),
        [
            (1, 8, Severity::Error, DiagnosticKind::InvalidImport),
            (2, 8, Severity::Error, DiagnosticKind::InvalidImport),
        ]
    );
}

#[test]
fn values_operators_and_arity() {
    let text = "Show\n  ItemLevel\n  BaseType < \"Ring\"\n  Quality > 1 2\n  Continue now\n  SetTextColor 1 2 3 4 5\n";
    assert_eq!(
        diagnose(text, Game::Poe1),
        [
            (
                2,
                3,
                Severity::Error,
                DiagnosticKind::MissingValue("ItemLevel".into())
            ),
            (
                3,
                3,
                Severity::Error,
                DiagnosticKind::OperatorNotAllowed {
                    keyword: "BaseType".into(),
                    operator: "<".into()
                }
            ),
            (
                4,
                3,
                Severity::Error,
                DiagnosticKind::Arity {
                    keyword: "Quality".into(),
                    min: 1,
                    max: 1,
                    found: 2
                }
            ),
            (
                5,
                3,
                Severity::Error,
                DiagnosticKind::Arity {
                    keyword: "Continue".into(),
                    min: 0,
                    max: 0,
                    found: 1
                }
            ),
            (
                6,
                3,
                Severity::Error,
                DiagnosticKind::Arity {
                    keyword: "SetTextColor".into(),
                    min: 3,
                    max: 4,
                    found: 5
                }
            ),
        ]
    );
}

#[test]
fn keywords_of_the_other_game_are_warnings() {
    assert_eq!(
        diagnose("Show\n\tWaystoneTier >= 15\n", Game::Poe1),
        [(
            2,
            2,
            Severity::Warning,
            DiagnosticKind::UnknownKeyword("WaystoneTier".into())
        )]
    );
    assert_eq!(diagnose("Show\n\tWaystoneTier >= 15\n", Game::Poe2), []);
}

#[test]
fn columns_count_characters_and_skip_the_bom() {
    let text = "\u{FEFF}Show\n\tBaseType \"Étoile\" \"open\n";
    assert_eq!(
        diagnose(text, Game::Poe1),
        [(2, 20, Severity::Error, DiagnosticKind::UnterminatedQuote)]
    );
    let text = "\u{FEFF}Bogus\n";
    assert_eq!(
        diagnose(text, Game::Poe1),
        [(1, 1, Severity::Error, DiagnosticKind::OutsideBlock)]
    );
}

#[test]
fn invalid_utf8_reports_its_position() {
    let mut bytes = b"\xEF\xBB\xBFShow\r\tBaseType \"".to_vec();
    bytes.extend_from_slice(b"\xFF\"\n");
    assert_eq!(
        Document::from_bytes(bytes, Game::Poe1).unwrap_err(),
        EncodingError::InvalidUtf8 {
            line: 2,
            column: 12
        }
    );
}

#[test]
fn diagnostics_print_line_and_column() {
    let diagnostic = Diagnostic {
        line: 3,
        column: 7,
        severity: Severity::Error,
        kind: DiagnosticKind::UnterminatedQuote,
    };
    assert_eq!(
        diagnostic.to_string(),
        "3:7: error: quoted string has no closing quote"
    );
}
