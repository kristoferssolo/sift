//! Snapshot and round-trip tests over the fixture corpus

use std::fmt::Write;

use sift_item::{
    Item, Language, ModHeader, ModLine, Modifier, Requirement, Requirements, Section, parse,
};

use crate::{canonical, fixtures};

#[test]
fn corpus_snapshots() {
    for fixture in fixtures() {
        let item = parse(&fixture.text, fixture.game, Language::English)
            .unwrap_or_else(|error| panic!("{}: {error}", fixture.name));
        insta::assert_snapshot!(fixture.name.as_str(), summary(&item));
    }
}

#[test]
fn corpus_round_trips() {
    for fixture in fixtures() {
        let item = parse(&fixture.text, fixture.game, Language::English).unwrap();
        let text = item.to_string();
        assert_eq!(text, canonical(&fixture.text), "{}", fixture.name);
        assert_eq!(
            parse(&text, fixture.game, Language::English).as_ref(),
            Ok(&item),
            "{}",
            fixture.name
        );
    }
}

#[test]
fn corpus_has_no_unparsed_modifier_headers() {
    for fixture in fixtures() {
        let item = parse(&fixture.text, fixture.game, Language::English).unwrap();
        for section in item.sections() {
            if let Section::Text(lines) = section {
                assert!(
                    !lines.iter().any(|line| line.starts_with("{ ")),
                    "{}: header left in a text section",
                    fixture.name
                );
            }
        }
    }
}

/// A compact view of the model: typed accessors, then each section's kind
fn summary(item: &Item) -> String {
    let mut out = String::new();
    let none = || "-".to_owned();
    let show = |value: Option<u32>| value.map_or_else(none, |v| v.to_string());
    let _ = writeln!(
        out,
        "game: {:?} | class: {} | rarity: {} | copy: {:?}{}",
        item.game(),
        item.class().unwrap_or("-"),
        item.rarity().map_or_else(none, |r| format!("{r:?}")),
        item.copy_mode(),
        if item.is_unusable() {
            " | unusable"
        } else {
            ""
        },
    );
    let _ = writeln!(out, "name: {}", item.name());
    let _ = writeln!(out, "base: {}", item.base().unwrap_or("-"));
    let _ = writeln!(
        out,
        "item level: {} | quality: {} | gem level: {} | map tier: {} | stack: {}",
        show(item.item_level()),
        show(item.quality()),
        show(item.gem_level()),
        show(item.map_tier()),
        item.stack_size()
            .map_or_else(none, |s| format!("{}/{}", s.current, s.max)),
    );
    let _ = writeln!(
        out,
        "requires: level {} | str {} | dex {} | int {}",
        show(item.requirement(Requirement::Level)),
        show(item.requirement(Requirement::Strength)),
        show(item.requirement(Requirement::Dexterity)),
        show(item.requirement(Requirement::Intelligence)),
    );
    let _ = writeln!(
        out,
        "sockets: {} | flags: {:?} | corrupted: {} | mirrored: {} | unidentified: {} | note: {}",
        item.sockets().map_or_else(none, |s| format!(
            "{s} ({} sockets, {} linked)",
            s.count(),
            s.max_links()
        )),
        item.flags().collect::<Vec<_>>(),
        item.is_corrupted(),
        item.is_mirrored(),
        item.is_unidentified(),
        item.note().unwrap_or("-"),
    );
    for section in item.sections() {
        section_summary(&mut out, section);
    }
    out
}

fn section_summary(out: &mut String, section: &Section) {
    let _ = match section {
        Section::Properties(properties) => {
            let _ = writeln!(out, "properties:");
            for property in properties {
                let _ = match property.name() {
                    Some(name) => writeln!(out, "  {name} = {}", property.value()),
                    None => writeln!(out, "  | {}", property.value()),
                };
            }
            Ok(())
        }
        Section::Requirements(Requirements::Block(lines)) => {
            writeln!(out, "requirements block: {} lines", lines.len())
        }
        Section::Requirements(Requirements::Inline(lines)) => {
            writeln!(out, "requirements inline: {lines:?}")
        }
        Section::Sockets(sockets) => writeln!(out, "sockets: {sockets}"),
        Section::Modifiers(modifiers) => {
            let _ = writeln!(out, "modifiers:");
            for modifier in modifiers {
                modifier_summary(out, modifier);
            }
            Ok(())
        }
        Section::Flags(flags) => writeln!(out, "flags: {flags:?}"),
        Section::Note(note) => writeln!(out, "note: {note}"),
        Section::Text(lines) => writeln!(out, "text: {} lines", lines.len()),
        _ => writeln!(out, "unexpected section kind"),
    };
}

fn modifier_summary(out: &mut String, modifier: &Modifier) {
    let header = modifier.header().map_or_else(String::new, header_summary);
    let _ = writeln!(
        out,
        "  {:?}{}{header}",
        modifier.source(),
        modifier
            .affix()
            .map_or_else(String::new, |a| format!(" {a:?}")),
    );
    for line in modifier.lines() {
        line_summary(out, line);
    }
}

fn header_summary(header: &ModHeader) -> String {
    format!(
        " [{}{}{}{}]",
        header.kind(),
        header
            .name()
            .map_or_else(String::new, |n| format!(" {n:?}")),
        header
            .tier()
            .map_or_else(String::new, |t| format!(" {t:?}")),
        if header.tags().is_empty() {
            String::new()
        } else {
            format!(" {:?}", header.tags())
        },
    )
}

fn line_summary(out: &mut String, line: &ModLine) {
    let rolls: Vec<String> = line
        .rolls()
        .map(|roll| match (roll.min, roll.max) {
            (Some(min), Some(max)) => format!("{}[{min}..{max}]", roll.value),
            _ => roll.value.to_string(),
        })
        .collect();
    let _ = writeln!(
        out,
        "    {}{}{}{} | rolls {rolls:?}",
        line.stat_text(),
        line.annotation()
            .map_or_else(String::new, |a| format!(" <{a:?}>")),
        if line.is_unscalable() {
            " <unscalable>"
        } else {
            ""
        },
        if line.is_reminder() {
            " <reminder>"
        } else {
            ""
        },
    );
}
