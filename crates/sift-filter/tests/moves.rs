//! Moving several base types as one edit
#![cfg(test)]

use sift_filter::{Applied, BaseMove, BlockId, Document, Edit, EditError, Editor, LastBase};
use sift_game::Game;

const FILTER: &str = concat!(
    "# Mine\r\n",
    "Show # $type->currency $tier->t1\r\n",
    "  BaseType == \"Mirror of Kalandra\" \"Divine Orb\" # top\r\n",
    "\r\n",
    "Show # $type->currency $tier->t2\r\n",
    "\tBaseType  ==  \"Exalted Orb\"  \"Chaos Orb\" \"Vaal Orb\"\r\n",
    "\tWhatever 1 2\r\n",
    "Show # $type->currency $tier->t3\r\n",
    "\tBaseType == \"Orb of Chance\"\r\n",
    "\tSetFontSize 30",
);

fn editor() -> Editor {
    Editor::new(Document::parse(FILTER, Game::Poe1))
}

fn tier(editor: &Editor, name: &str) -> BlockId {
    let mut blocks = editor.document().blocks();
    blocks
        .find(|block| block.tier_tag().is_some_and(|tag| tag.tier == name))
        .unwrap()
        .id()
}

fn moves(editor: &Editor, moves: &[(&str, &str, &str)], last: LastBase) -> Edit {
    let moves = moves.iter().map(|(base, from, to)| BaseMove {
        from: tier(editor, from),
        to: tier(editor, to),
        base: (*base).to_owned(),
    });
    Edit::MoveBases {
        moves: moves.collect(),
        last,
    }
}

#[test]
fn every_move_lands_in_one_undo_step() {
    let mut editor = editor();
    let edit = moves(
        &editor,
        &[
            ("Exalted Orb", "t2", "t1"),
            ("Vaal Orb", "t2", "t3"),
            ("Divine Orb", "t1", "t2"),
            ("Orb of Chance", "t3", "t1"),
        ],
        LastBase::Refuse,
    );
    assert_eq!(editor.apply(&edit), Ok(Applied::Changed));
    let expected = FILTER
        .replace(
            "\"Mirror of Kalandra\" \"Divine Orb\"",
            "\"Mirror of Kalandra\" \"Exalted Orb\" \"Orb of Chance\"",
        )
        .replace(
            "\"Exalted Orb\"  \"Chaos Orb\" \"Vaal Orb\"",
            "\"Chaos Orb\" \"Divine Orb\"",
        )
        .replace("== \"Orb of Chance\"", "== \"Vaal Orb\"");
    assert_eq!(editor.document().text(), expected);

    assert!(editor.undo());
    assert_eq!(editor.document().text(), FILTER);
    assert!(!editor.can_undo());
}

#[test]
fn one_bad_move_refuses_them_all() {
    let mut editor = editor();
    let refused = [
        (
            [("Chaos Orb", "t2", "t1"), ("Regal Orb", "t2", "t1")],
            EditError::NotListed("Regal Orb".into()),
        ),
        (
            [("Chaos Orb", "t2", "t1"), ("Chaos Orb", "t2", "t3")],
            EditError::NotListed("Chaos Orb".into()),
        ),
        (
            [("Chaos Orb", "t2", "t1"), ("Orb of Chance", "t3", "t1")],
            EditError::LastBase("Orb of Chance".into()),
        ),
        (
            [("Chaos Orb", "t2", "t1"), ("Vaal Orb", "t2", "t2")],
            EditError::NotSibling,
        ),
    ];
    for (list, error) in refused {
        let edit = moves(&editor, &list, LastBase::Refuse);
        assert_eq!(editor.apply(&edit), Err(error));
        assert_eq!(editor.document().text(), FILTER);
        assert!(!editor.can_undo());
    }
}

#[test]
fn a_tier_without_names_is_commented_out_and_undone() {
    let mut editor = editor();
    let edit = moves(
        &editor,
        &[("Orb of Chance", "t3", "t2"), ("Chaos Orb", "t2", "t1")],
        LastBase::CommentOut,
    );
    assert_eq!(editor.apply(&edit), Ok(Applied::CommentedOut));
    let expected = FILTER
        .replace("\"Divine Orb\"", "\"Divine Orb\" \"Chaos Orb\"")
        .replace(
            "\"Exalted Orb\"  \"Chaos Orb\" \"Vaal Orb\"",
            "\"Exalted Orb\" \"Vaal Orb\" \"Orb of Chance\"",
        )
        .replace(
            "Show # $type->currency $tier->t3",
            "#Show # $type->currency $tier->t3",
        )
        .replace(
            "\tBaseType == \"Orb of Chance\"",
            "#\tBaseType == \"Orb of Chance\"",
        )
        .replace("\tSetFontSize 30", "#\tSetFontSize 30");
    assert_eq!(editor.document().text(), expected);
    assert_eq!(
        editor.apply(&edit),
        Err(EditError::UnknownBlock),
        "the list is out of date"
    );
    assert!(editor.undo());
    assert_eq!(editor.document().text(), FILTER);
}
