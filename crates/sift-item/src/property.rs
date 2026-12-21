use crate::{Labels, canonical_u32};

/// One line of a properties section: `Name: value` or a bare line
///
/// The value stays as printed, including annotations such as `(augmented)`;
/// typed accessors on [`crate::Item`] read the values they need.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Property {
    name: Option<String>,
    value: String,
}

impl Property {
    /// Split `Name: value` when the name looks like a label
    pub(crate) fn parse(line: &str) -> Self {
        match line.split_once(": ") {
            Some((name, value)) if is_label(name) => Self {
                name: Some(name.to_owned()),
                value: value.to_owned(),
            },
            _ => Self {
                name: None,
                value: line.to_owned(),
            },
        }
    }

    /// Whether the line has the `Name: value` shape of a property
    pub(crate) fn is_property(line: &str) -> bool {
        line.split_once(": ")
            .is_some_and(|(name, _)| is_label(name))
    }

    /// Label before `: `, if the line has one
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Text after `: `, or the whole bare line
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }

    /// Leading whole number of a value such as `80` or `20 (Max)`
    pub(crate) fn leading_u32(value: &str) -> Option<u32> {
        let digits = value
            .split_once(|c: char| !c.is_ascii_digit())
            .map_or(value, |(digits, _)| digits);
        canonical_u32(digits)
    }
}

/// Longest property label in words; `Cost & Reservation Multiplier` has four
///
/// Longer `Text: value` lines are modifiers, such as the cluster jewel line
/// `Added Small Passive Skills also grant: +2 to Strength`.
const MAX_LABEL_WORDS: usize = 4;

/// A label is a few capitalised words: letters, spaces, hyphens, apostrophes
/// and `&`
fn is_label(name: &str) -> bool {
    name.split(' ').count() <= MAX_LABEL_WORDS
        && name.starts_with(|c: char| c.is_ascii_uppercase())
        && name
            .chars()
            .all(|c| c.is_alphabetic() || matches!(c, ' ' | '-' | '\'' | '&'))
}

/// The requirements section
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Requirements {
    /// `PoE1`: a `Requirements:` line followed by `Level: 68`, `Str: 120` lines
    Block(Vec<Property>),
    /// `PoE2`: one or more `Requires: Level 78, 89 Str` lines, without the label
    Inline(Vec<String>),
}

/// A requirement the typed accessor reads
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Requirement {
    Level,
    Strength,
    Dexterity,
    Intelligence,
}

impl Requirements {
    pub(crate) fn parse(lines: &[&str], labels: &Labels) -> Option<Self> {
        if let Some((first, rest)) = lines.split_first()
            && *first == labels.requirements
        {
            return rest
                .iter()
                .all(|line| Property::is_property(line))
                .then(|| Self::Block(rest.iter().map(|line| Property::parse(line)).collect()));
        }
        lines
            .iter()
            .map(|line| line.strip_prefix(labels.requires).map(str::to_owned))
            .collect::<Option<Vec<_>>>()
            .map(Self::Inline)
    }

    pub(crate) fn value(&self, kind: Requirement, labels: &Labels) -> Option<u32> {
        let names: &[&str] = match kind {
            Requirement::Level => std::slice::from_ref(&labels.level),
            Requirement::Strength => &labels.strength,
            Requirement::Dexterity => &labels.dexterity,
            Requirement::Intelligence => &labels.intelligence,
        };
        match self {
            Self::Block(lines) => lines
                .iter()
                .find(|p| p.name().is_some_and(|name| names.contains(&name)))
                .and_then(|p| Property::leading_u32(p.value())),
            Self::Inline(lines) => lines
                .iter()
                .flat_map(|line| line.split(", "))
                .find_map(|entry| inline_entry(entry, kind, names)),
        }
    }
}

/// Read `Level 78`, `89 Str` or `163 (unmet) Dex`
fn inline_entry(entry: &str, kind: Requirement, names: &[&str]) -> Option<u32> {
    match kind {
        Requirement::Level => names
            .iter()
            .find_map(|name| entry.strip_prefix(name)?.strip_prefix(' '))
            .and_then(Property::leading_u32),
        Requirement::Strength | Requirement::Dexterity | Requirement::Intelligence => {
            let (value, name) = entry.rsplit_once(' ')?;
            names
                .contains(&name)
                .then(|| Property::leading_u32(value))
                .flatten()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_labels_are_modifier_text() {
        assert!(Property::is_property("Cost & Reservation Multiplier: 100%"));
        assert!(Property::is_property("Attacks per Second: 1.20"));
        assert!(!Property::is_property(
            "Added Small Passive Skills also grant: +2 to Strength"
        ));
        assert!(!Property::is_property("+5 to Strength: x"));
    }
}
