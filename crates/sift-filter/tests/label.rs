//! Label previews before and after edits
#![cfg(test)]

use sift_filter::{
    AlertSound, Applied, Block, Color, Context, Document, Edit, Editor, EffectColor, FontSize,
    IconShape, IconSize, MinimapIcon, Setting, Sound, SoundId, Visibility,
};
use sift_game::Game;
use sift_item::{Item, Language, parse};

const POE1: &str = include_str!("fixtures/poe1/tiers.filter");

/// The block that decides a rare Gold Ring
fn tier_two(document: &Document) -> Block<'_> {
    document
        .blocks()
        .find(|block| {
            block
                .tier_tag()
                .is_some_and(|tag| (tag.kind, tag.tier) == ("gear", "t2"))
        })
        .unwrap()
}

fn item(text: &str) -> Item {
    parse(text, Game::Poe1, Language::English).unwrap()
}

#[test]
fn labels_layer_continue_blocks_under_the_deciding_block() {
    let mut editor = Editor::new(Document::parse(POE1, Game::Poe1));
    let ring =
        item("Item Class: Rings\nRarity: Rare\nDoom Turn\nGold Ring\n--------\nItem Level: 80\n");
    let context = Context::new(Game::Poe1);
    assert_eq!(context.base_type(&ring), Some("Gold Ring"));
    let label = |editor: &Editor| {
        let verdict = editor.document().verdict(&ring, &context).unwrap();
        verdict.label().unwrap()
    };

    let before = label(&editor);
    assert_eq!(before.visibility, Visibility::Show);
    assert_eq!(before.font_size, FontSize::new(34).ok());
    assert_eq!(
        before.border,
        Some(Color::rgb(255, 255, 119).with_alpha(255))
    );
    assert_eq!((before.text, before.background), (None, None));
    assert_eq!(
        before.minimap_icon,
        Some(MinimapIcon {
            size: IconSize::Small,
            color: EffectColor::Yellow,
            shape: IconShape::Diamond,
        })
    );
    assert!(before.custom_sound.is_some());

    let block = tier_two(editor.document()).id();
    let edits = [
        Setting::BackgroundColor(Color::rgb(9, 8, 7)),
        Setting::MinimapIcon(None),
        Setting::Sound(None),
    ];
    for setting in edits {
        editor.apply(&Edit::Set { block, setting }).unwrap();
    }
    let after = label(&editor);
    assert_eq!(after.background, Some(Color::rgb(9, 8, 7).with_alpha(240)));
    assert_eq!(after.border, before.border);
    assert_eq!((after.minimap_icon, after.custom_sound), (None, None));

    // The block alone does not show what the decorator adds
    let own = tier_two(editor.document()).label();
    assert_eq!(own.border, None);
}

#[test]
fn unmatched_and_unknown_items_have_no_edited_label() {
    let context = Context::new(Game::Poe1);
    let orb = item("Item Class: Stackable Currency\nRarity: Currency\nChaos Orb\n");
    let empty = Document::parse("", Game::Poe1);
    let label = empty.verdict(&orb, &context).unwrap().label().unwrap();
    assert_eq!(
        (label.visibility, label.font_size),
        (Visibility::Show, None)
    );
    let undecided = Document::parse("Show\n\tDropLevel > 3\n", Game::Poe1);
    assert_eq!(undecided.verdict(&orb, &context).unwrap().label(), None);
}

#[test]
fn an_alert_sound_mutes_an_inherited_custom_sound() {
    let decorator = "Show\n\tCustomAlertSound \"a.mp3\"\n\tContinue\n";
    let block = "Show\n\tPlayAlertSound 1\n";
    let muted = "\tCustomAlertSound \"None\"\n";
    let alert = Setting::Sound(Some(Sound::Alert(AlertSound {
        id: SoundId::new(3).unwrap(),
        volume: None,
        positional: false,
    })));
    let orb = item("Item Class: Stackable Currency\nRarity: Currency\nChaos Orb\n");
    let context = Context::new(Game::Poe1);
    for (setting, line) in [
        (alert.clone(), "\tPlayAlertSound 3\n"),
        (Setting::Sound(None), "\tPlayAlertSound None\n"),
    ] {
        let text = format!("{decorator}{block}");
        let mut editor = Editor::new(Document::parse(text, Game::Poe1));
        let block = editor.document().blocks().last().unwrap().id();
        let edit = Edit::Set { block, setting };
        editor.apply(&edit).unwrap();
        let expected = format!("{decorator}Show\n{line}{muted}");
        assert_eq!(editor.document().text(), expected);
        let verdict = editor.document().verdict(&orb, &context).unwrap();
        assert_eq!(verdict.label().unwrap().custom_sound, None);
        assert_eq!(editor.apply(&edit), Ok(Applied::Unchanged));
    }

    // An import may hold such a decorator
    let text = format!("Import \"more.filter\"\n{block}");
    let mut editor = Editor::new(Document::parse(text, Game::Poe1));
    let block = editor.document().blocks().next().unwrap().id();
    let setting = alert;
    editor.apply(&Edit::Set { block, setting }).unwrap();
    assert!(editor.document().text().ends_with(muted));
}
