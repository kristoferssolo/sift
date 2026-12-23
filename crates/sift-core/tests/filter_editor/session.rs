//! What each edit does to the filter and to the rule that shows

use std::sync::Arc;

use sift_core::filter_editor::{FilterSession, Fit, Focus};
use sift_filter::{
    Applied, BaseLineError, Color, Document, Edit, EditError, FontSize, LastBase, Setting,
    TierError, Visibility,
};
use sift_game::Game;

use crate::{armour_text, data, filter, item, ring_text, rule};

/// A session on `text` about the body armour of `game`
fn session(game: Game, text: &str) -> FilterSession {
    let document = Arc::new(Document::parse(text, game));
    let mut session = FilterSession::new(data(game).filter(), document);
    session.check(item(game, &armour_text(game)));
    session
}

/// The lines of the filter that the edits changed
fn changed_lines(session: &FilterSession) -> Vec<String> {
    let before: Vec<&str> = session.saved().text().lines().collect();
    let after = session.document().text().lines();
    after
        .filter(|line| !before.contains(line))
        .map(|line| line.trim().to_owned())
        .collect()
}

fn tier(session: &FilterSession, name: &str) -> sift_filter::BlockId {
    let rule = rule(&session.focus());
    let tiers = rule.tiers.clone().unwrap();
    tiers.iter().find(|tier| tier.name == name).unwrap().block
}

fn move_to(session: &FilterSession, name: &str, last: LastBase) -> Edit {
    let rule = rule(&session.focus());
    Edit::MoveBase {
        from: rule.id,
        to: tier(session, name),
        base: rule.listed.clone().unwrap(),
        last,
    }
}

#[test]
fn the_editor_opens_on_the_rule_that_decides() {
    for (game, base, level) in [
        (Game::Poe1, "Vaal Regalia", "82"),
        (Game::Poe2, "Soldier Cuirass", "75"),
    ] {
        let session = session(game, &filter(game));
        let rule = rule(&session.focus());
        assert_eq!(rule.fit, Fit::Decides);
        assert_eq!(rule.visibility, Visibility::Show);
        assert_eq!(rule.choices, [Visibility::Show, Visibility::Hide]);
        assert_eq!(rule.listed.as_deref(), Some(base));
        let conditions: Vec<_> = rule
            .conditions
            .iter()
            .map(|line| (line.keyword.as_str(), line.values.join(" ")))
            .collect();
        assert_eq!(
            conditions,
            [
                ("Class", "Body Armours".to_owned()),
                ("Rarity", "Rare".to_owned()),
                ("ItemLevel", level.to_owned()),
            ]
        );
        let own: Vec<_> = rule.bases.iter().filter(|base| base.own).collect();
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].name, base);
        assert!(rule.bases.iter().all(|base| base.on));
        let tiers = rule.tiers.clone().unwrap();
        let names: Vec<_> = tiers.iter().map(|tier| tier.name.as_str()).collect();
        assert_eq!(names, ["t1", "t2", "t3"]);
        assert_eq!(tiers[1].block, rule.id);
        assert!(!session.is_modified());
    }
}

#[test]
fn a_new_tier_takes_the_base_type_and_shows() {
    for game in [Game::Poe1, Game::Poe2] {
        let mut session = session(game, &filter(game));
        let before = rule(&session.focus());
        let base = before.listed.clone().unwrap();
        let edit = move_to(&session, "t3", LastBase::Refuse);
        assert_eq!(session.apply(&edit, None), Ok(Applied::Changed));
        let after = rule(&session.focus());
        assert_eq!(after.fit, Fit::Decides, "the item follows its base type");
        assert_ne!(after.id, before.id);
        assert_ne!(after.style, before.style, "the preview shows the new tier");
        assert_eq!(after.bases.last().map(|b| &b.name), Some(&base));
        assert_eq!(changed_lines(&session).len(), 2, "one list each");

        session.undo();
        assert_eq!(rule(&session.focus()), before);
        assert!(!session.is_modified());
        session.redo();
        assert_eq!(rule(&session.focus()), after);
    }
}

#[test]
fn a_base_type_can_go_and_come_back() {
    let mut session = session(Game::Poe1, &filter(Game::Poe1));
    let block = rule(&session.focus()).id;
    let base = "Vaal Regalia".to_owned();
    let remove = Edit::RemoveBase {
        block,
        base: base.clone(),
        last: LastBase::Refuse,
    };
    session.apply(&remove, None).unwrap();
    let without = rule(&session.focus());
    assert_eq!(without.id, block, "the edited rule stays");
    assert_eq!(without.fit, Fit::Misses);
    assert_eq!(without.listed, None, "nothing left to move");
    let gone = &without.bases[0];
    assert!(!gone.on && gone.own, "{gone:?} waits to be put back");

    session.apply(&Edit::AddBase { block, base }, None).unwrap();
    let back = rule(&session.focus());
    assert_eq!(back.fit, Fit::Decides);
    assert!(back.bases[0].on, "in its old place among the chips");
}

#[test]
fn the_item_rule_is_one_step_away_from_an_edited_one() {
    let mut session = session(Game::Poe1, &filter(Game::Poe1));
    let block = rule(&session.focus()).id;
    let remove = Edit::RemoveBase {
        block,
        base: "Vaal Regalia".to_owned(),
        last: LastBase::Refuse,
    };
    session.apply(&remove, None).unwrap();
    session.show_item_rule();
    let decides = rule(&session.focus());
    assert_eq!(decides.fit, Fit::Decides);
    assert_ne!(decides.id, block, "the catch-all rule at the end");
    assert_eq!(
        decides.tiers,
        Err(TierError::UntaggedBlock),
        "other rules have tags"
    );
}

#[test]
fn the_last_base_type_moves_only_when_the_rule_may_go() {
    let mut session = session(Game::Poe1, &filter(Game::Poe1));
    let up = move_to(&session, "t1", LastBase::Refuse);
    session.apply(&up, None).unwrap();
    // The first tier now lists two; leave only the item's
    let first = rule(&session.focus()).id;
    let other = Edit::RemoveBase {
        block: first,
        base: "Sacrificial Garb".to_owned(),
        last: LastBase::Refuse,
    };
    session.apply(&other, None).unwrap();

    let refused = move_to(&session, "t3", LastBase::Refuse);
    let text = session.document().text().to_owned();
    assert_eq!(
        session.apply(&refused, None),
        Err(EditError::LastBase("Vaal Regalia".to_owned()))
    );
    assert_eq!(session.document().text(), text);

    let accepted = move_to(&session, "t3", LastBase::CommentOut);
    assert_eq!(session.apply(&accepted, None), Ok(Applied::CommentedOut));
    let third = rule(&session.focus());
    assert_eq!(third.fit, Fit::Decides);
    assert_eq!(third.bases.last().unwrap().name, "Vaal Regalia");
    let names: Vec<_> = third.tiers.iter().flatten().map(|t| &t.name).collect();
    assert_eq!(names, ["t2", "t3"], "the first tier is switched off");

    session.undo();
    assert_eq!(rule(&session.focus()).id, first, "its old id works again");
    session.redo();
    assert_eq!(rule(&session.focus()), third);
}

#[test]
fn visibility_and_style_edits_change_only_their_line() {
    let mut session = session(Game::Poe2, &filter(Game::Poe2));
    let block = rule(&session.focus()).id;
    let hide = Edit::Visibility {
        block,
        to: Visibility::Hide,
    };
    session.apply(&hide, None).unwrap();
    assert_eq!(rule(&session.focus()).visibility, Visibility::Hide);
    assert_eq!(
        changed_lines(&session),
        ["Hide # $type->rares->armour $tier->t2"]
    );
    session.undo();

    let color = Color::rgb(1, 2, 3).with_alpha(255);
    let setting = Setting::BorderColor(color);
    session.apply(&Edit::Set { block, setting }, None).unwrap();
    assert_eq!(rule(&session.focus()).style.border, Some(color));
    assert_eq!(changed_lines(&session), ["SetBorderColor 1 2 3 255"]);
}

#[test]
fn a_drag_is_one_undo_step() {
    let mut session = session(Game::Poe1, &filter(Game::Poe1));
    let block = rule(&session.focus()).id;
    let size = |size| Edit::Set {
        block,
        setting: Setting::FontSize(FontSize::new(size).unwrap()),
    };
    for value in [35, 38, 41] {
        session.apply(&size(value), Some(1)).unwrap();
    }
    session.apply(&size(20), Some(2)).unwrap();
    let shown = |session: &FilterSession| rule(&session.focus()).style.font_size.unwrap().get();
    assert_eq!(shown(&session), 20);
    session.undo();
    assert_eq!(shown(&session), 41, "the drag before");
    session.undo();
    assert_eq!(shown(&session), 34, "the saved size");
    assert!(!session.can_undo() && !session.is_modified());

    // Back where it started leaves nothing to undo or save
    session.apply(&size(30), Some(3)).unwrap();
    session.apply(&size(34), Some(3)).unwrap();
    assert!(!session.can_undo() && !session.is_modified());
    session.apply(&size(33), Some(3)).unwrap();
    assert!(session.can_undo() && !session.can_redo());
    assert_eq!(shown(&session), 33);
}

#[test]
fn edits_outlive_the_item_and_undo_leads_back_to_them() {
    let mut session = session(Game::Poe1, &filter(Game::Poe1));
    let armour = rule(&session.focus()).id;
    let hide = Edit::Visibility {
        block: armour,
        to: Visibility::Hide,
    };
    session.apply(&hide, None).unwrap();

    session.check(item(Game::Poe1, &ring_text()));
    let ring = rule(&session.focus());
    assert_ne!(ring.id, armour);
    assert_eq!(ring.visibility, Visibility::Hide);
    assert_eq!(ring.tiers, Err(TierError::UntaggedBlock));
    assert!(session.is_modified());

    session.undo();
    let undone = rule(&session.focus());
    assert_eq!((undone.id, undone.fit.clone()), (armour, Fit::Misses));
    session.show_item_rule();
    assert_eq!(rule(&session.focus()).id, ring.id);
}

#[test]
fn a_filter_without_tags_allows_every_other_edit() {
    let text = "Show\n  Class \"Body Armours\"\n  BaseType \"Regalia\" \"Plate\"\n\nHide\n";
    let mut session = session(Game::Poe1, text);
    let shown = rule(&session.focus());
    assert_eq!(shown.tiers, Err(TierError::UntaggedFilter));
    assert_eq!(shown.listed.as_deref(), Some("Regalia"), "part of its name");
    let block = shown.id;
    let red = Setting::TextColor(Color::rgb(255, 0, 0));
    for edit in [
        Edit::Set {
            block,
            setting: red,
        },
        Edit::Visibility {
            block,
            to: Visibility::Hide,
        },
        Edit::RemoveBase {
            block,
            base: "Plate".to_owned(),
            last: LastBase::Refuse,
        },
    ] {
        assert_eq!(session.apply(&edit, None), Ok(Applied::Changed));
    }
    assert_eq!(
        session.document().text(),
        "Hide\n  Class \"Body Armours\"\n  BaseType \"Regalia\"\n  SetTextColor 255 0 0\n\nHide\n"
    );
}

#[test]
fn a_ruthless_filter_offers_minimal_in_place_of_hide() {
    let text = "Minimal\n  Class \"Body Armours\"\n\nShow\n";
    let mut session = session(Game::Poe2, text);
    let shown = rule(&session.focus());
    assert_eq!(shown.choices, [Visibility::Show, Visibility::Minimal]);
    assert_eq!(
        shown.tiers,
        Err(TierError::UntaggedFilter),
        "no tags, whatever else it lacks"
    );
    let show = Edit::Visibility {
        block: shown.id,
        to: Visibility::Show,
    };
    session.apply(&show, None).unwrap();
    let choices = &rule(&session.focus()).choices;
    assert_eq!(
        *choices,
        [Visibility::Show, Visibility::Minimal],
        "and back again"
    );
    session.mark_saved();
    let saved = rule(&session.focus());
    assert_eq!(saved.visibility, Visibility::Show);
    assert_eq!(
        saved.choices,
        [Visibility::Show, Visibility::Minimal],
        "also once the last `Minimal` is gone from the file"
    );
}

#[test]
fn items_no_rule_decides_about_have_their_own_state() {
    let focus = |text| session(Game::Poe1, text).focus();
    assert_eq!(focus("Hide\n  Rarity Unique\n"), Focus::Unmatched);
    assert_eq!(
        focus("Import \"other.filter\"\nShow\n"),
        Focus::Import {
            line: 1,
            file: Some("other.filter".to_owned()),
        }
    );
    let unsure = rule(&focus("Show\n  Class \"Body\"\n  Foulborn True\n\nHide\n"));
    assert_eq!(unsure.fit, Fit::Undecided(vec!["Foulborn".to_owned()]));
    let tagged = "Show # $type->a $tier->b\n  Class \"Body\"\n";
    assert_eq!(
        rule(&focus(tagged)).tiers,
        Err(TierError::BaseLine(BaseLineError::Missing))
    );

    let document = Arc::new(Document::parse("Show\n", Game::Poe1));
    let idle = FilterSession::new(data(Game::Poe1).filter(), document);
    assert_eq!(idle.focus(), Focus::NoItem);
}

#[test]
fn a_continue_rule_still_colours_the_preview() {
    let text = "Show\n  Rarity Rare\n  SetBorderColor 1 2 3\n  Continue\n\nShow\n  Class \"Body\"\n  SetFontSize 40\n";
    let session = session(Game::Poe1, text);
    let shown = rule(&session.focus());
    assert_eq!(shown.style.font_size, FontSize::new(40).ok());
    let border = Color::rgb(1, 2, 3).with_alpha(255);
    assert_eq!(shown.style.border, Some(border));
}
