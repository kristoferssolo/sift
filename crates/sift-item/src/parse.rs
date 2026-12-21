//! Section splitting, the name plate and the ordered section classifiers

use std::borrow::Cow;

use sift_game::Game;

use crate::{
    Labels,
    error::ParseError,
    flag::Flag,
    item::{Item, Rarity},
    labels::Language,
    modifier::{Annotation, ModHeader, ModLine, Modifier},
    property::{Property, Requirements},
    section::Section,
    sockets::Sockets,
};

/// Largest accepted input, and largest serialized item; real item texts stay
/// under a few KiB
pub const MAX_INPUT_BYTES: usize = 64 * 1024;

const SEPARATOR: &str = "--------";
const ZERO_WIDTH_SPACE: char = '\u{200B}';

/// Parse clipboard item text for one game and client language
///
/// Normalization removes U+200B (3.30 inserts it before gem keyword names),
/// trailing whitespace on each line, blank lines and empty sections. For any
/// input that parses, `item.to_string()` equals the normalized input, sections
/// joined by `--------` lines and ending in a newline.
///
/// # Errors
/// Returns [`ParseError`] when the text is empty, too long, or has no name
/// plate. Unrecognized sections never fail; they become [`Section::Text`].
pub fn parse(text: &str, game: Game, language: Language) -> Result<Item, ParseError> {
    // Serializing only drops text and adds a final newline, so this bound keeps
    // every serialized item parseable
    if text.len() > MAX_INPUT_BYTES || text.trim_end().len() >= MAX_INPUT_BYTES {
        return Err(ParseError::TooLong {
            len: text.len(),
            max: MAX_INPUT_BYTES,
        });
    }
    let labels = language.labels();
    let text = normalize(text);
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .collect();
    let mut sections = lines
        .split(|line| *line == SEPARATOR)
        .filter(|section| !section.is_empty());
    let first = sections.next().ok_or(ParseError::Empty)?;
    let plate = NamePlate::parse(first, &mut sections, labels)?;
    let mut sections: Vec<Section> = sections
        .map(|lines| classify(lines, game, labels))
        .collect();
    if matches!(
        plate.rarity,
        Some(Rarity::Magic | Rarity::Rare | Rarity::Unique)
    ) {
        promote_basic_explicits(&mut sections, labels);
    }
    Ok(Item {
        game,
        language,
        class: plate.class.map(str::to_owned),
        rarity: plate.rarity,
        unusable: plate.unusable,
        name: plate.name.to_owned(),
        base: plate.base.map(str::to_owned),
        sections,
    })
}

fn normalize(text: &str) -> Cow<'_, str> {
    if text.contains(ZERO_WIDTH_SPACE) {
        Cow::Owned(text.replace(ZERO_WIDTH_SPACE, ""))
    } else {
        Cow::Borrowed(text)
    }
}

struct NamePlate<'a> {
    class: Option<&'a str>,
    rarity: Option<Rarity>,
    unusable: bool,
    name: &'a str,
    base: Option<&'a str>,
}

impl<'a> NamePlate<'a> {
    /// Read the first section; the unusable warning moves the names into the next
    fn parse(
        first: &'a [&'a str],
        sections: &mut impl Iterator<Item = &'a [&'a str]>,
        labels: &Labels,
    ) -> Result<Self, ParseError> {
        let mut rest = first;
        let class = take_prefixed(&mut rest, labels.item_class);
        let rarity = take_prefixed(&mut rest, labels.rarity).map(|text| {
            labels
                .rarities
                .iter()
                .find_map(|(label, rarity)| (*label == text).then(|| rarity.clone()))
                .unwrap_or_else(|| Rarity::Other(text.to_owned()))
        });
        if class.is_none() && rarity.is_none() {
            return Err(ParseError::NotAnItem);
        }
        let unusable = rest == [labels.unusable];
        let names = if unusable {
            sections.next().ok_or(ParseError::MissingName)?
        } else {
            rest
        };
        let (name, base) = match names {
            [] => return Err(ParseError::MissingName),
            [name] => (*name, None),
            [name, base] => (*name, Some(*base)),
            _ => return Err(ParseError::NamePlate(names.len())),
        };
        Ok(Self {
            class,
            rarity,
            unusable,
            name,
            base,
        })
    }
}

fn take_prefixed<'a>(lines: &mut &'a [&'a str], prefix: &str) -> Option<&'a str> {
    let (first, rest) = lines.split_first()?;
    let value = first.strip_prefix(prefix)?;
    *lines = rest;
    Some(value)
}

/// Try each classifier in order; the first that accepts the section wins
fn classify(lines: &[&str], game: Game, labels: &Labels) -> Section {
    flags(lines, game, labels)
        .or_else(|| note(lines, labels))
        .or_else(|| Requirements::parse(lines, labels).map(Section::Requirements))
        .or_else(|| sockets(lines, labels))
        .or_else(|| advanced_modifiers(lines, labels))
        .or_else(|| annotated_modifiers(lines, labels))
        .or_else(|| properties(lines))
        .unwrap_or_else(|| Section::Text(lines.iter().map(|line| (*line).to_owned()).collect()))
}

fn flags(lines: &[&str], game: Game, labels: &Labels) -> Option<Section> {
    lines
        .iter()
        .map(|line| Flag::parse(line, game, labels))
        .collect::<Option<_>>()
        .map(Section::Flags)
}

fn note(lines: &[&str], labels: &Labels) -> Option<Section> {
    match lines {
        [line] => line
            .strip_prefix(labels.note)
            .map(|note| Section::Note(note.to_owned())),
        _ => None,
    }
}

fn sockets(lines: &[&str], labels: &Labels) -> Option<Section> {
    match lines {
        [line] => line
            .strip_prefix(labels.sockets)
            .and_then(Sockets::parse)
            .map(Section::Sockets),
        _ => None,
    }
}

/// A section that starts with a `{ ... }` header; every header must parse
fn advanced_modifiers(lines: &[&str], labels: &Labels) -> Option<Section> {
    let (first, rest) = lines.split_first()?;
    if !ModHeader::is_header(first) {
        return None;
    }
    let mut modifiers = vec![Modifier::new(Some(ModHeader::parse(first)?), Vec::new())];
    for line in rest {
        if ModHeader::is_header(line) {
            modifiers.push(Modifier::new(Some(ModHeader::parse(line)?), Vec::new()));
        } else {
            modifiers
                .last_mut()?
                .lines_mut()
                .push(ModLine::parse(line, labels));
        }
    }
    Some(Section::Modifiers(modifiers))
}

/// A basic copy section where at least one line carries a suffix such as `(implicit)`
fn annotated_modifiers(lines: &[&str], labels: &Labels) -> Option<Section> {
    lines
        .iter()
        .any(|line| ModLine::has_annotation(line, labels))
        .then(|| basic_modifiers(lines, labels))
}

fn basic_modifiers(lines: &[impl AsRef<str>], labels: &Labels) -> Section {
    Section::Modifiers(
        lines
            .iter()
            .map(|line| Modifier::new(None, vec![ModLine::parse(line.as_ref(), labels)]))
            .collect(),
    )
}

fn properties(lines: &[&str]) -> Option<Section> {
    lines
        .iter()
        .any(|line| Property::is_property(line))
        .then(|| Section::Properties(lines.iter().map(|line| Property::parse(line)).collect()))
}

/// Mark the explicit block of a basic copy, which has no suffix to recognise it by
///
/// Applies to identified magic, rare and unique items without advanced
/// headers or explicit lines found so far: the first text section after the
/// item level section holds the explicit modifiers.
fn promote_basic_explicits(sections: &mut [Section], labels: &Labels) {
    let mut has_item_level = false;
    let mut target = None;
    for (index, section) in sections.iter().enumerate() {
        match section {
            Section::Modifiers(modifiers)
                if modifiers.iter().any(|m| {
                    m.header().is_some() || m.lines().iter().any(|l| is_explicit(l.annotation()))
                }) =>
            {
                return;
            }
            Section::Flags(flags)
                if flags
                    .iter()
                    .any(|f| matches!(f, Flag::Unidentified | Flag::UnidentifiedTier(_))) =>
            {
                return;
            }
            Section::Properties(properties)
                if properties
                    .iter()
                    .any(|p| p.name() == Some(labels.item_level)) =>
            {
                has_item_level = true;
            }
            Section::Text(_) if has_item_level && target.is_none() => target = Some(index),
            _ => {}
        }
    }
    if let Some(section) = target.and_then(|index| sections.get_mut(index))
        && let Section::Text(lines) = section
    {
        *section = basic_modifiers(lines, labels);
    }
}

/// Basic copy lines without a suffix, or with an explicit-only suffix
const fn is_explicit(annotation: Option<Annotation>) -> bool {
    matches!(
        annotation,
        None | Some(Annotation::Crafted | Annotation::Fractured | Annotation::Desecrated)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_poe2(text: &str) -> Result<Item, ParseError> {
        parse(text, Game::Poe2, Language::English)
    }

    #[test]
    fn name_plate_errors_are_typed() {
        assert_eq!(parse_poe2(""), Err(ParseError::Empty));
        assert_eq!(parse_poe2("\n--------\n \n"), Err(ParseError::Empty));
        assert_eq!(parse_poe2("hello\nworld"), Err(ParseError::NotAnItem));
        assert_eq!(parse_poe2("Rarity: Rare"), Err(ParseError::MissingName));
        assert_eq!(
            parse_poe2("Rarity: Rare\na\nb\nc"),
            Err(ParseError::NamePlate(3))
        );
        let long = "a".repeat(MAX_INPUT_BYTES + 1);
        assert!(matches!(parse_poe2(&long), Err(ParseError::TooLong { .. })));
    }

    #[test]
    fn largest_accepted_input_serializes_within_the_limit() {
        let plate = "Rarity: Normal\n";
        let fill = |len: usize| format!("{plate}{}", "a".repeat(len - plate.len()));
        assert!(matches!(
            parse_poe2(&fill(MAX_INPUT_BYTES)),
            Err(ParseError::TooLong { .. })
        ));
        let item = parse_poe2(&fill(MAX_INPUT_BYTES - 1)).unwrap();
        let text = item.to_string();
        assert_eq!(text.len(), MAX_INPUT_BYTES);
        assert_eq!(parse_poe2(&text), Ok(item));
    }

    #[test]
    fn unusable_warning_moves_names_to_the_next_section() {
        let text = "Item Class: Bows\nRarity: Rare\nYou cannot use this item. Its stats will be ignored\n--------\nMiracle Siege\nObliterator Bow\n--------\nItem Level: 81\n";
        let item = parse_poe2(text).unwrap();
        assert!(item.is_unusable());
        assert_eq!(item.base(), Some("Obliterator Bow"));
        assert_eq!(item.to_string(), text);
    }

    #[test]
    fn basic_copy_explicits_follow_the_item_level() {
        let text = "Item Class: Rings\nRarity: Rare\nRapture Loop\nTwo-Stone Ring\n--------\nItem Level: 84\n--------\n+14% to Fire and Cold Resistances (implicit)\n--------\n+42 to maximum Life\n+38% to Lightning Resistance\n--------\nCorrupted\n";
        let item = parse(text, Game::Poe1, Language::English).unwrap();
        let explicit: Vec<_> = item
            .modifiers()
            .filter(|m| m.source() == crate::ModSource::Explicit)
            .map(|m| m.lines()[0].text())
            .collect();
        assert_eq!(
            explicit,
            ["+42 to maximum Life", "+38% to Lightning Resistance"]
        );
        assert_eq!(item.copy_mode(), crate::CopyMode::Basic);
        assert!(item.is_corrupted());
    }
}
