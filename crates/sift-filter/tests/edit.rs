//! What each edit does to a filter
#![cfg(test)]

use sift_filter::{
    AlertSound, Applied, BaseLineError, Beam, Block, BlockId, Color, CustomSound, Document, Edit,
    EditError, Editor, EffectColor, FontSize, LastBase, Property, Setting, Sound, SoundFile,
    SoundId, TierError, Visibility, Volume,
};
use sift_game::Game;

const POE1: &str = include_str!("fixtures/poe1/tiers.filter");
const POE2: &str = include_str!("fixtures/poe2/tiers.filter");

fn editor(text: &str, game: Game) -> Editor {
    Editor::new(Document::parse(text, game))
}

fn tagged<'d>(document: &'d Document, kind: &str, tier: &str) -> Block<'d> {
    document
        .blocks()
        .find(|block| {
            block
                .tier_tag()
                .is_some_and(|tag| (tag.kind, tag.tier) == (kind, tier))
        })
        .unwrap()
}

fn id(editor: &Editor, kind: &str, tier: &str) -> BlockId {
    tagged(editor.document(), kind, tier).id()
}

fn move_base(from: BlockId, to: BlockId, base: &str, last: LastBase) -> Edit {
    Edit::MoveBase {
        from,
        to,
        base: base.into(),
        last,
    }
}

fn changes(editor: &Editor) -> Vec<(Vec<&str>, Vec<&str>)> {
    let hunks = editor.diff().into_iter();
    hunks.map(|hunk| (hunk.removed, hunk.added)).collect()
}

#[test]
fn moving_a_base_type_changes_two_lines() {
    let mut poe1 = editor(POE1, Game::Poe1);
    let (from, to) = (id(&poe1, "currency", "t2"), id(&poe1, "currency", "t1"));
    let edit = move_base(from, to, "Chaos Orb", LastBase::Refuse);
    assert_eq!(poe1.apply(&edit), Ok(Applied::Changed));
    assert_eq!(
        changes(&poe1),
        [
            (
                vec!["\tBaseType == \"Divine Orb\"\n"],
                vec!["\tBaseType == \"Divine Orb\" \"Chaos Orb\"\n"]
            ),
            (
                vec![
                    "\tBaseType   ==  \"Exalted Orb\"   \"Chaos Orb\" \"Vaal Orb\"  # keep an eye on these\n"
                ],
                vec!["\tBaseType   ==  \"Exalted Orb\" \"Vaal Orb\"  # keep an eye on these\n"]
            ),
        ]
    );

    let mut poe2 = editor(POE2, Game::Poe2);
    let kind = "sockets->general";
    let edit = move_base(
        id(&poe2, kind, "b"),
        id(&poe2, kind, "a"),
        "Iron Rune",
        LastBase::Refuse,
    );
    assert_eq!(poe2.apply(&edit), Ok(Applied::Changed));
    let expected = POE2
        .replace(
            "\"Greater Iron Rune\"",
            "\"Greater Iron Rune\" \"Iron Rune\"",
        )
        .replace("\"Iron Rune\" \"Body Rune\"", "\"Body Rune\"");
    assert_eq!(poe2.document().text(), expected);
}

#[test]
fn siblings_are_tiers_that_list_names_the_same_way() {
    let document = Document::parse(POE1, Game::Poe1);
    let siblings = |kind, tier| -> Vec<&str> {
        let tiers = tagged(&document, kind, tier).tiers().unwrap();
        tiers.iter().map(|tier| tier.tag.tier).collect()
    };
    // The disabled, substring and class-only tiers cannot take the name
    assert_eq!(siblings("currency", "t2"), ["t1", "t2", "t4"]);
    assert_eq!(siblings("currency", "essence"), ["essence"]);
    // A `Continue` block does not decide, so it trades with no deciding block
    assert_eq!(siblings("gear", "t1"), ["t1"]);
    assert_eq!(siblings("gear", "t2"), ["t2"]);
}

#[test]
fn blocks_without_tiers_say_why() {
    let document = Document::parse(POE1, Game::Poe1);
    let error = |kind, tier| tagged(&document, kind, tier).tiers().unwrap_err();
    let base_line = TierError::BaseLine;
    assert_eq!(error("currency", "rest"), base_line(BaseLineError::Missing));
    assert_eq!(error("gear", "excluded"), base_line(BaseLineError::Negated));
    assert_eq!(error("gear", "both"), base_line(BaseLineError::Several));
    let untagged = document.blocks().find(|block| block.tier_tag().is_none());
    assert_eq!(
        untagged.unwrap().tiers().unwrap_err(),
        TierError::UntaggedBlock
    );

    let plain = Document::parse("Show # currency\n\tBaseType \"Orb\"\n", Game::Poe1);
    let block = plain.blocks().next().unwrap();
    assert_eq!(block.tiers().unwrap_err(), TierError::UntaggedFilter);
    // An open quote runs into the comment sign
    let open = Document::parse("Show # $type->a $tier->b\n\tBaseType \"Orb\n", Game::Poe1);
    let block = open.blocks().next().unwrap();
    assert_eq!(
        block.tiers().unwrap_err(),
        base_line(BaseLineError::Malformed)
    );
}

#[test]
fn refused_moves_change_nothing() {
    let mut editor = editor(POE1, Game::Poe1);
    let t1 = id(&editor, "currency", "t1");
    let t2 = id(&editor, "currency", "t2");
    let gear = id(&editor, "gear", "t2");
    let refuse = |from, to, base| move_base(from, to, base, LastBase::Refuse);
    let cases = [
        (refuse(t2, gear, "Chaos Orb"), EditError::NotSibling),
        (refuse(t2, t1, "Orb"), EditError::NotListed("Orb".into())),
        (refuse(t2, t2, "Orb"), EditError::NotListed("Orb".into())),
        (
            refuse(t1, t2, "Divine Orb"),
            EditError::LastBase("Divine Orb".into()),
        ),
        (
            Edit::AddBase {
                block: t1,
                base: "Two\"Names".into(),
            },
            EditError::InvalidName("Two\"Names".into()),
        ),
    ];
    for (edit, error) in cases {
        assert_eq!(editor.apply(&edit), Err(error));
    }
    let same = refuse(t2, t2, "Chaos Orb");
    assert_eq!(editor.apply(&same), Ok(Applied::Unchanged));
    assert_eq!(editor.document().text(), POE1);
    assert!(!editor.can_undo());
}

#[test]
fn the_last_base_type_can_comment_its_block_out() {
    let mut editor = editor(POE1, Game::Poe1);
    let (t1, t2) = (id(&editor, "currency", "t1"), id(&editor, "currency", "t2"));
    let blocks = editor.document().blocks().count();
    let edit = move_base(t1, t2, "Divine Orb", LastBase::CommentOut);
    assert_eq!(editor.apply(&edit), Ok(Applied::CommentedOut));

    let text = editor.document().text();
    assert!(text.contains("#Show # %D9 $type->currency $tier->t1 !currency_top\n#\tClass"));
    assert!(text.contains("#\tBaseType == \"Divine Orb\"\n"));
    assert!(text.contains("#\tMinimapIcon 0 Red Star\n\n# Everyday currency\nShow"));
    assert!(text.contains("\"Vaal Orb\" \"Divine Orb\"  # keep"));
    assert_eq!(editor.document().blocks().count(), blocks.saturating_sub(1));
    // Ids from before name nothing rather than a neighbour
    let stale = Edit::Unset {
        block: t2,
        property: Property::FontSize,
    };
    assert_eq!(editor.apply(&stale), Err(EditError::UnknownBlock));

    assert!(editor.undo());
    assert_eq!(editor.document().text(), POE1);
    assert!(editor.document().block(t2).is_some());
}

#[test]
fn block_ids_never_name_a_block_of_another_history() {
    let text = "Show\n\tBaseType \"A\"\nShow\n\tBaseType \"B\"\nShow\n\tBaseType \"C\"\n";
    let mut editor = editor(text, Game::Poe1);
    let ids = |editor: &Editor| -> Vec<BlockId> {
        editor.document().blocks().map(|block| block.id()).collect()
    };
    let comment_out = |block, base: &str| Edit::RemoveBase {
        block,
        base: base.into(),
        last: LastBase::CommentOut,
    };
    let original = ids(&editor);
    editor.apply(&comment_out(original[0], "A")).unwrap();
    let without_a = ids(&editor);
    editor.undo();
    editor.apply(&comment_out(original[2], "C")).unwrap();
    // Both histories have two blocks, but not the same two
    assert!(editor.document().block(without_a[0]).is_none());
    assert!(editor.document().block(original[0]).is_none());

    let without_c = ids(&editor);
    editor.undo();
    assert!(editor.document().block(original[0]).is_some());
    editor.redo();
    assert!(editor.document().block(without_c[0]).is_some());
}

#[test]
fn a_changed_line_ending_is_in_the_diff() {
    let mut editor = editor("Show", Game::Poe1);
    let block = editor.document().blocks().next().unwrap().id();
    let setting = Setting::FontSize(FontSize::new(40).unwrap());
    editor.apply(&Edit::Set { block, setting }).unwrap();
    let property = Property::FontSize;
    editor.apply(&Edit::Unset { block, property }).unwrap();
    assert!(editor.is_modified());
    assert_eq!(changes(&editor), [(vec!["Show"], vec!["Show\n"])]);
}

#[test]
fn base_types_can_be_added_and_removed_in_place() {
    let mut editor = editor(POE1, Game::Poe1);
    let block = id(&editor, "currency", "t2");
    let remove = |base: &str| Edit::RemoveBase {
        block,
        base: base.into(),
        last: LastBase::Refuse,
    };
    editor.apply(&remove("Exalted Orb")).unwrap();
    editor.apply(&remove("Vaal Orb")).unwrap();
    assert!(
        editor
            .document()
            .text()
            .contains("\tBaseType   ==  \"Chaos Orb\"  # keep")
    );
    let add = Edit::AddBase {
        block,
        base: "Regal Orb".into(),
    };
    assert_eq!(editor.apply(&add), Ok(Applied::Changed));
    assert_eq!(editor.apply(&add), Ok(Applied::Unchanged));
    assert!(
        editor
            .document()
            .text()
            .contains("\"Chaos Orb\" \"Regal Orb\"  # keep")
    );

    let mut twice = self::editor(
        "Show\n\tBaseType \"A\" \"B\" \"A\" \"A\" \"C\"\n",
        Game::Poe1,
    );
    let block = twice.document().blocks().next().unwrap().id();
    let edit = Edit::RemoveBase {
        block,
        base: "A".into(),
        last: LastBase::Refuse,
    };
    twice.apply(&edit).unwrap();
    assert_eq!(twice.document().text(), "Show\n\tBaseType \"B\" \"C\"\n");
}

#[test]
fn visibility_replaces_only_the_keyword() {
    let mut editor = editor(POE2, Game::Poe2);
    let block = id(&editor, "waystones", "t15");
    let to = |to| Edit::Visibility { block, to };
    assert_eq!(editor.apply(&to(Visibility::Show)), Ok(Applied::Unchanged));
    assert_eq!(editor.apply(&to(Visibility::Hide)), Ok(Applied::Changed));
    let expected = POE2.replace("Show # %H5 $type->waystones", "Hide # %H5 $type->waystones");
    assert_eq!(editor.document().text(), expected);
    // The only hidden block may turn to `Minimal`, and then no other may hide
    assert_eq!(editor.apply(&to(Visibility::Minimal)), Ok(Applied::Changed));
    let other = Edit::Visibility {
        block: id(&editor, "bases", "two"),
        to: Visibility::Hide,
    };
    assert_eq!(editor.apply(&other), Err(EditError::HideInRuthless));

    let mut normal = self::editor(POE1, Game::Poe1);
    let edit = Edit::Visibility {
        block: id(&normal, "currency", "t4"),
        to: Visibility::Minimal,
    };
    assert_eq!(normal.apply(&edit), Err(EditError::MinimalOutsideRuthless));
}

fn alert(id: u8, volume: Option<u16>) -> Setting {
    Setting::Sound(Some(Sound::Alert(AlertSound {
        id: SoundId::new(id).unwrap(),
        volume: volume.map(|volume| Volume::new(volume).unwrap()),
        positional: false,
    })))
}

fn custom(optional: bool) -> Setting {
    Setting::Sound(Some(Sound::Custom(CustomSound {
        file: SoundFile::new("sounds/drop.mp3").unwrap(),
        volume: None,
        optional,
    })))
}

/// Text of a one-block filter after one edit
fn edited(text: &str, edit: impl FnOnce(BlockId) -> Edit) -> String {
    let mut editor = editor(text, Game::Poe1);
    let block = editor.document().blocks().next().unwrap().id();
    editor.apply(&edit(block)).unwrap();
    editor.document().text().to_owned()
}

#[test]
fn settings_rewrite_the_line_in_place_or_add_one() {
    let cases = [
        // Case, spacing and the comment stay
        (
            "Show\n  setfontsize   40  # big\n",
            Setting::FontSize(FontSize::new(32).unwrap()),
            "Show\n  setfontsize   32  # big\n",
        ),
        // `Continue` stays last, and the new line copies its neighbours
        (
            "Show\r\n  Rarity Rare\r\n  Continue\r\n\r\n",
            Setting::TextColor(Color::rgb(1, 2, 3)),
            "Show\r\n  Rarity Rare\r\n  SetTextColor 1 2 3\r\n  Continue\r\n\r\n",
        ),
        // A last line without an ending keeps the file without one
        (
            "Show\r\n Rarity Rare",
            Setting::Beam(Some(Beam {
                color: EffectColor::Cyan,
                temporary: true,
            })),
            "Show\r\n Rarity Rare\r\n PlayEffect Cyan Temp",
        ),
        (
            "Show",
            Setting::BorderColor(Color::rgb(0, 0, 0).with_alpha(9)),
            "Show\n\tSetBorderColor 0 0 0 9",
        ),
        // Repeated and malformed lines become one valid line
        (
            "Show\n SetFontSize 40\n SetFontSize = 41\n SetFontSize\n",
            Setting::FontSize(FontSize::new(18).unwrap()),
            "Show\n SetFontSize 18\n",
        ),
        (
            "Show\n MinimapIcon 0 Red Star\n",
            Setting::MinimapIcon(None),
            "Show\n MinimapIcon -1\n",
        ),
        (
            "Show\n PlayEffect Red\n",
            Setting::Beam(None),
            "Show\n PlayEffect None\n",
        ),
        // One sound replaces another, whatever its kind
        (
            "Show\n CustomAlertSound \"a.mp3\" 50 # mine\n PlayAlertSound 1 300\n",
            alert(3, Some(120)),
            "Show\n # mine\n PlayAlertSound 3 120\n",
        ),
        (
            "Show\n PlayAlertSound 1 300\n",
            custom(false),
            "Show\n CustomAlertSound \"sounds/drop.mp3\"\n",
        ),
        // but an optional file keeps its fallback
        (
            "Show\n PlayAlertSound 1 300\n",
            custom(true),
            "Show\n PlayAlertSound 1 300\n CustomAlertSoundOptional \"sounds/drop.mp3\"\n",
        ),
        (
            "Show\n PlayAlertSound 1 300\n",
            Setting::Sound(None),
            "Show\n PlayAlertSound None\n",
        ),
    ];
    for (before, setting, after) in cases {
        let set = |block| Edit::Set {
            block,
            setting: setting.clone(),
        };
        assert_eq!(edited(before, set), after);
        assert_eq!(edited(after, set), after, "a second time changes nothing");
    }
}

#[test]
fn unset_deletes_lines_but_keeps_comments() {
    let text = "Show # x\n\tSetFontSize 42 # big\n\tPlayAlertSound 1\n\tCustomAlertSound \"a\"\n";
    let unset = |property| move |block| Edit::Unset { block, property };
    assert_eq!(
        edited(text, unset(Property::FontSize)),
        "Show # x\n\t# big\n\tPlayAlertSound 1\n\tCustomAlertSound \"a\"\n"
    );
    assert_eq!(
        edited(text, unset(Property::Sound)),
        "Show # x\n\tSetFontSize 42 # big\n"
    );
    assert_eq!(edited(text, unset(Property::Beam)), text);
}

#[test]
fn undo_redo_and_saving_track_the_saved_filter() {
    let mut editor = editor(POE1, Game::Poe1);
    let block = id(&editor, "currency", "t1");
    let size = |size| Edit::Set {
        block,
        setting: Setting::FontSize(FontSize::new(size).unwrap()),
    };
    editor.apply(&size(20)).unwrap();
    editor.apply(&size(45)).unwrap();
    // Two edits that cancel out are not a change
    assert!(!editor.is_modified());
    assert_eq!(editor.diff(), []);

    assert!(editor.undo());
    assert!(editor.is_modified());
    editor.mark_saved();
    assert!(!editor.is_modified());
    assert!(editor.undo());
    let hunks = editor.diff();
    assert_eq!(hunks.len(), 1);
    assert_eq!((hunks[0].saved_line, hunks[0].edited_line), (9, 9));
    assert_eq!(hunks[0].removed, ["\tSetFontSize 20\n"]);
    assert_eq!(hunks[0].added, ["\tSetFontSize 45\n"]);
    assert!(!editor.undo());

    assert!(editor.redo());
    assert!(!editor.is_modified());
    editor.apply(&size(30)).unwrap();
    assert!(!editor.can_redo());
    assert!(!editor.redo());
}
