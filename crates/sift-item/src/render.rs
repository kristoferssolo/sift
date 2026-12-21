//! Canonical serializer: the inverse of [`crate::parse()`]

use std::fmt::{self, Write};

use crate::{
    Labels,
    flag::Flag,
    item::Item,
    property::{Property, Requirements},
    section::Section,
};

const SEPARATOR: &str = "--------";

impl fmt::Display for Item {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let labels = self.labels();
        if let Some(class) = &self.class {
            writeln!(f, "{}{class}", labels.item_class)?;
        }
        if let Some(rarity) = &self.rarity {
            writeln!(f, "{}{}", labels.rarity, labels.rarity_text(rarity))?;
        }
        if self.unusable {
            writeln!(f, "{}\n{SEPARATOR}", labels.unusable)?;
        }
        writeln!(f, "{}", self.name)?;
        if let Some(base) = &self.base {
            writeln!(f, "{base}")?;
        }
        for section in &self.sections {
            writeln!(f, "{SEPARATOR}")?;
            write_section(f, section, labels)?;
        }
        Ok(())
    }
}

/// Write one section, each line ending in a newline
fn write_section(f: &mut impl Write, section: &Section, labels: &Labels) -> fmt::Result {
    match section {
        Section::Properties(properties) => properties
            .iter()
            .try_for_each(|property| write_property(f, property)),
        Section::Requirements(Requirements::Block(properties)) => {
            writeln!(f, "{}", labels.requirements)?;
            properties
                .iter()
                .try_for_each(|property| write_property(f, property))
        }
        Section::Requirements(Requirements::Inline(lines)) => lines
            .iter()
            .try_for_each(|line| writeln!(f, "{}{line}", labels.requires)),
        Section::Sockets(sockets) => writeln!(f, "{}{sockets}", labels.sockets),
        Section::Modifiers(modifiers) => modifiers.iter().try_for_each(|modifier| {
            if let Some(header) = modifier.header() {
                writeln!(f, "{header}")?;
            }
            modifier.lines().iter().try_for_each(|line| {
                line.write(f, labels)?;
                f.write_char('\n')
            })
        }),
        Section::Flags(flags) => flags
            .iter()
            .try_for_each(|flag| write_flag(f, *flag, labels)),
        Section::Note(note) => writeln!(f, "{}{note}", labels.note),
        Section::Text(lines) => lines.iter().try_for_each(|line| writeln!(f, "{line}")),
    }
}

fn write_property(f: &mut impl Write, property: &Property) -> fmt::Result {
    match property.name() {
        Some(name) => writeln!(f, "{name}: {}", property.value()),
        None => writeln!(f, "{}", property.value()),
    }
}

fn write_flag(f: &mut impl Write, flag: Flag, labels: &Labels) -> fmt::Result {
    if let Flag::UnidentifiedTier(tier) = flag {
        let (open, close) = labels.unidentified_tier;
        return writeln!(f, "{open}{tier}{close}");
    }
    // Every other flag has a label; the labels unit test checks the table
    writeln!(f, "{}", labels.flag_text(flag).unwrap_or_default())
}
