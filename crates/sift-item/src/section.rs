use crate::{
    flag::Flag,
    modifier::Modifier,
    property::{Property, Requirements},
    sockets::Sockets,
};

/// One `--------` delimited section after the name plate
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Section {
    /// Stat block lines such as `Quality: +20% (augmented)`, `Item Level: 80`,
    /// `Stack Size: 3/10` or a bare weapon type line
    Properties(Vec<Property>),
    Requirements(Requirements),
    Sockets(Sockets),
    /// Advanced copy groups, basic copy lines with suffixes such as
    /// `(implicit)`, or the explicit block of a basic copy
    Modifiers(Vec<Modifier>),
    /// State lines such as `Corrupted`, `Mirrored` or `Shaper Item`
    Flags(Vec<Flag>),
    /// `Note:` text without the label
    Note(String),
    /// Flavour, description and help text, and any section no parser
    /// recognises, kept verbatim
    Text(Vec<String>),
}
