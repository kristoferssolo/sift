//! Modifier groups, advanced copy headers and modifier lines

mod header;
mod roll;

pub use crate::modifier::{
    header::{Affix, ModHeader, TagSeparator, Tier},
    roll::Roll,
};
use crate::{Labels, modifier::roll::Piece};

/// Basic copy suffix on a modifier line, such as `(implicit)`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Annotation {
    Implicit,
    Enchant,
    Crafted,
    Fractured,
    Desecrated,
    /// `PoE2` rune or soul core
    Rune,
    /// `PoE2` `(added rune)`
    AddedRune,
    /// `PoE1` Scourge
    Scourge,
}

/// Where a modifier comes from; trade search groups follow it
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ModSource {
    Explicit,
    Implicit,
    Enchant,
    Crafted,
    Fractured,
    Desecrated,
    Rune,
    Scourge,
    /// `PoE2` `Corruption Enhancement` and `PoE1` corruption implicits
    Corruption,
    /// A header kind this parser does not recognise yet
    Unknown,
}

impl From<Annotation> for ModSource {
    fn from(annotation: Annotation) -> Self {
        match annotation {
            Annotation::Implicit => Self::Implicit,
            Annotation::Enchant => Self::Enchant,
            Annotation::Crafted => Self::Crafted,
            Annotation::Fractured => Self::Fractured,
            Annotation::Desecrated => Self::Desecrated,
            Annotation::Rune | Annotation::AddedRune => Self::Rune,
            Annotation::Scourge => Self::Scourge,
        }
    }
}

/// One modifier: an optional advanced copy header and its lines
///
/// Basic copies have no headers and cannot show which lines belong to one
/// hybrid modifier, so each basic line becomes its own modifier.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Modifier {
    header: Option<ModHeader>,
    lines: Vec<ModLine>,
}

impl Modifier {
    pub(crate) const fn new(header: Option<ModHeader>, lines: Vec<ModLine>) -> Self {
        Self { header, lines }
    }

    pub(crate) const fn lines_mut(&mut self) -> &mut Vec<ModLine> {
        &mut self.lines
    }

    #[must_use]
    pub const fn header(&self) -> Option<&ModHeader> {
        self.header.as_ref()
    }

    /// Stat and reminder lines, in clipboard order
    #[must_use]
    pub fn lines(&self) -> &[ModLine] {
        &self.lines
    }

    /// Source from the header, refined by a line suffix such as `(fractured)`
    #[must_use]
    pub fn source(&self) -> ModSource {
        let annotated = self
            .lines
            .iter()
            .find_map(ModLine::annotation)
            .map(ModSource::from);
        match (self.header.as_ref().map(ModHeader::source), annotated) {
            (Some(ModSource::Explicit) | None, Some(source)) | (Some(source), _) => source,
            (None, None) => ModSource::Explicit,
        }
    }

    /// Prefix or suffix, known only from an advanced copy header
    #[must_use]
    pub fn affix(&self) -> Option<Affix> {
        self.header.as_ref().and_then(ModHeader::affix)
    }
}

/// One line of a modifier, without its suffixes
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ModLine {
    text: String,
    unscalable: bool,
    annotation: Option<Annotation>,
}

impl ModLine {
    /// Strip the basic copy suffix, then the `Unscalable Value` marker
    pub(crate) fn parse(line: &str, labels: &Labels) -> Self {
        let (rest, annotation) = labels
            .annotations
            .iter()
            .find_map(|(suffix, annotation)| {
                line.strip_suffix(suffix)
                    .map(|rest| (rest, Some(*annotation)))
            })
            .unwrap_or((line, None));
        let (text, unscalable) = rest
            .strip_suffix(labels.unscalable)
            .map_or((rest, false), |text| (text, true));
        Self {
            text: text.to_owned(),
            unscalable,
            annotation,
        }
    }

    pub(crate) fn has_annotation(line: &str, labels: &Labels) -> bool {
        labels
            .annotations
            .iter()
            .any(|(suffix, _)| line.ends_with(suffix))
    }

    /// Line text with roll ranges, such as `Adds 5(1-5) to 82(62-89) Lightning Damage`
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Line text without roll ranges, as a basic copy prints it
    #[must_use]
    pub fn stat_text(&self) -> String {
        Piece::split(&self.text).fold(String::new(), |mut text, piece| {
            text.push_str(match piece {
                Piece::Text(text) => text,
                Piece::Roll { number, .. } => number,
            });
            text
        })
    }

    /// Numbers in the line, with roll ranges when an advanced copy shows them
    pub fn rolls(&self) -> impl Iterator<Item = Roll> + '_ {
        Piece::split(&self.text).filter_map(|piece| match piece {
            Piece::Text(_) => None,
            Piece::Roll { number, range } => Roll::parse(number, range),
        })
    }

    /// Whether the value is marked `Unscalable Value`
    #[must_use]
    pub const fn is_unscalable(&self) -> bool {
        self.unscalable
    }

    #[must_use]
    pub const fn annotation(&self) -> Option<Annotation> {
        self.annotation
    }

    /// Reminder text, such as `(Bleeding deals Physical Damage over time)`
    #[must_use]
    pub fn is_reminder(&self) -> bool {
        self.text.starts_with('(') && self.text.ends_with(')')
    }

    pub(crate) fn write(
        &self,
        out: &mut impl std::fmt::Write,
        labels: &Labels,
    ) -> std::fmt::Result {
        out.write_str(&self.text)?;
        if self.unscalable {
            out.write_str(labels.unscalable)?;
        }
        self.annotation
            .map_or(Ok(()), |a| out.write_str(labels.annotation_text(a)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::labels::Language;

    fn line(text: &str) -> ModLine {
        ModLine::parse(text, Language::English.labels())
    }

    #[test]
    fn suffixes_are_split_from_the_text() {
        let parsed = line("Adds 32(26-39) to 59(44-66) Physical Damage (fractured)");
        assert_eq!(parsed.annotation(), Some(Annotation::Fractured));
        assert_eq!(parsed.stat_text(), "Adds 32 to 59 Physical Damage");

        let parsed = line("Area has patches of Shocked Ground \u{2014} Unscalable Value");
        assert!(parsed.is_unscalable());
        assert_eq!(parsed.text(), "Area has patches of Shocked Ground");
        assert_eq!(
            line("Bow Attacks fire an additional Arrow (added rune)").annotation(),
            Some(Annotation::AddedRune)
        );
    }

    #[test]
    fn header_source_is_refined_by_line_suffix() {
        let labels = Language::English.labels();
        let header = ModHeader::parse("{ Prefix Modifier \"Flaring\" (Tier: 1) \u{2014} Damage }");
        let modifier = Modifier::new(
            header,
            vec![line("Adds 1 to 2 Physical Damage (fractured)")],
        );
        assert_eq!(modifier.source(), ModSource::Fractured);
        assert_eq!(modifier.affix(), Some(Affix::Prefix));
        let crafted = Modifier::new(
            None,
            vec![ModLine::parse("+10 to Strength (crafted)", labels)],
        );
        assert_eq!(crafted.source(), ModSource::Crafted);
        assert_eq!(
            Modifier::new(None, vec![line("+10 to Strength")]).source(),
            ModSource::Explicit
        );
    }
}
