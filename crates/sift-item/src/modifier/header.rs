//! Advanced copy headers: `{ Prefix Modifier "Shocking" (Tier: 4) — Damage, Lightning }`

use std::fmt;

use crate::{canonical_u32, modifier::ModSource};

/// Text between `{ ` and ` }` of an advanced copy modifier header
///
/// Kinds stay as printed (`Fractured Prefix Modifier`, `Corruption
/// Enhancement`), because every league adds qualifiers; [`ModHeader::source`]
/// and [`ModHeader::affix`] classify the known ones.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ModHeader {
    kind: String,
    name: Option<String>,
    tier: Option<Tier>,
    tags: Option<(TagSeparator, Vec<String>)>,
}

/// `(Tier: 4)`, `(Rank: 2)` or a named rank such as `(Greater)`
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Tier {
    Tier(u32),
    Rank(u32),
    Named(String),
}

/// Separator before the tag list
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TagSeparator {
    /// ` — `, U+2014 as the client prints it
    EmDash,
    /// ` -- `, as some tools and older captures print it
    DoubleDash,
}

/// Prefix or suffix slot of an explicit modifier
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Affix {
    Prefix,
    Suffix,
}

const EM_DASH: &str = " \u{2014} ";
const DOUBLE_DASH: &str = " -- ";

impl ModHeader {
    /// Whether a line has the `{ ... }` shape of a header
    pub(crate) fn is_header(line: &str) -> bool {
        line.starts_with("{ ") && line.ends_with(" }")
    }

    pub(crate) fn parse(line: &str) -> Option<Self> {
        let inner = line.strip_prefix("{ ")?.strip_suffix(" }")?;
        let (head, tags) = match inner.split_once(EM_DASH) {
            Some((head, tags)) => (head, Some((TagSeparator::EmDash, tags))),
            None => inner
                .split_once(DOUBLE_DASH)
                .map_or((inner, None), |(head, tags)| {
                    (head, Some((TagSeparator::DoubleDash, tags)))
                }),
        };
        let (kind, name, tier) = match head.split_once(" \"") {
            Some((kind, rest)) => {
                let (name, rest) = rest.split_once('"')?;
                let tier = match rest {
                    "" => None,
                    _ => Some(rest.strip_prefix(" (")?.strip_suffix(')')?),
                };
                (kind, Some(name), tier)
            }
            None => match head.strip_suffix(')').and_then(|h| h.rsplit_once(" (")) {
                Some((kind, tier)) => (kind, None, Some(tier)),
                None => (head, None, None),
            },
        };
        Some(Self {
            kind: kind.to_owned(),
            name: name.map(str::to_owned),
            tier: tier.map(Tier::parse),
            tags: tags.map(|(separator, tags)| {
                (separator, tags.split(", ").map(str::to_owned).collect())
            }),
        })
    }

    /// Kind words, such as `Desecrated Suffix Modifier` or `Enhancement`
    #[must_use]
    pub fn kind(&self) -> &str {
        &self.kind
    }

    /// Affix name in quotes, such as `Shocking`
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    #[must_use]
    pub const fn tier(&self) -> Option<&Tier> {
        self.tier.as_ref()
    }

    /// Tags after the separator, such as `Damage`, `Elemental`
    #[must_use]
    pub fn tags(&self) -> &[String] {
        self.tags.as_ref().map_or(&[], |(_, tags)| tags.as_slice())
    }

    /// Source named by the kind words
    #[must_use]
    pub fn source(&self) -> ModSource {
        let kind = self.kind.as_str();
        let word = |prefix: &str| kind.starts_with(prefix);
        match kind {
            "Enhancement" => ModSource::Enchant,
            _ if kind.starts_with("Corruption ") => ModSource::Corruption,
            _ if word("Fractured ") => ModSource::Fractured,
            _ if word("Desecrated ") => ModSource::Desecrated,
            _ if word("Master Crafted ") || word("Crafted ") => ModSource::Crafted,
            _ if kind.ends_with("Implicit Modifier") => ModSource::Implicit,
            _ if kind.ends_with("Prefix Modifier")
                || kind.ends_with("Suffix Modifier")
                || kind.ends_with("Unique Modifier") =>
            {
                ModSource::Explicit
            }
            _ => ModSource::Unknown,
        }
    }

    #[must_use]
    pub fn affix(&self) -> Option<Affix> {
        match self.kind.as_str() {
            kind if kind.ends_with("Prefix Modifier") => Some(Affix::Prefix),
            kind if kind.ends_with("Suffix Modifier") => Some(Affix::Suffix),
            _ => None,
        }
    }
}

impl Tier {
    fn parse(text: &str) -> Self {
        let number = |label: &str| text.strip_prefix(label).and_then(canonical_u32);
        number("Tier: ").map_or_else(
            || number("Rank: ").map_or_else(|| Self::Named(text.to_owned()), Self::Rank),
            Self::Tier,
        )
    }
}

impl fmt::Display for Tier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tier(tier) => write!(f, "Tier: {tier}"),
            Self::Rank(rank) => write!(f, "Rank: {rank}"),
            Self::Named(name) => f.write_str(name),
        }
    }
}

impl fmt::Display for ModHeader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{{ {}", self.kind)?;
        if let Some(name) = &self.name {
            write!(f, " \"{name}\"")?;
        }
        if let Some(tier) = &self.tier {
            write!(f, " ({tier})")?;
        }
        if let Some((separator, tags)) = &self.tags {
            f.write_str(match separator {
                TagSeparator::EmDash => EM_DASH,
                TagSeparator::DoubleDash => DOUBLE_DASH,
            })?;
            for (i, tag) in tags.iter().enumerate() {
                if i > 0 {
                    f.write_str(", ")?;
                }
                f.write_str(tag)?;
            }
        }
        f.write_str(" }")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(line: &str) -> ModHeader {
        let header = ModHeader::parse(line).unwrap();
        assert_eq!(header.to_string(), line);
        header
    }

    #[test]
    fn full_header_parts_are_read() {
        let parsed = header(
            "{ Fractured Prefix Modifier \"Electrocuting\" (Tier: 2) \u{2014} Damage, Elemental }",
        );
        assert_eq!(parsed.kind(), "Fractured Prefix Modifier");
        assert_eq!(parsed.name(), Some("Electrocuting"));
        assert_eq!(parsed.tier(), Some(&Tier::Tier(2)));
        assert_eq!(parsed.tags(), ["Damage", "Elemental"]);
        assert_eq!(parsed.source(), ModSource::Fractured);
        assert_eq!(parsed.affix(), Some(Affix::Prefix));
    }

    #[test]
    fn partial_headers_are_read() {
        assert_eq!(
            header("{ Implicit Modifier }").source(),
            ModSource::Implicit
        );
        assert_eq!(
            header("{ Corruption Enhancement }").source(),
            ModSource::Corruption
        );
        assert_eq!(header("{ Enhancement }").source(), ModSource::Enchant);
        let eldritch = header("{ Searing Exarch Implicit Modifier (Greater) \u{2014} Life }");
        assert_eq!(eldritch.tier(), Some(&Tier::Named("Greater".to_owned())));
        assert_eq!(eldritch.source(), ModSource::Implicit);
        let crafted = header("{ Master Crafted Suffix Modifier \"of Craft\" (Rank: 2) -- Mana }");
        assert_eq!(crafted.tier(), Some(&Tier::Rank(2)));
        assert_eq!(crafted.source(), ModSource::Crafted);
        assert_eq!(
            header("{ Suffix Modifier \"of the Essence\" \u{2014} Speed }").tier(),
            None
        );
        assert_eq!(header("{ Mutated Modifier }").source(), ModSource::Unknown);
    }

    #[test]
    fn non_canonical_numbers_stay_named() {
        let parsed = header("{ Prefix Modifier \"Icy\" (Tier: 08) }");
        assert_eq!(parsed.tier(), Some(&Tier::Named("Tier: 08".to_owned())));
    }

    #[test]
    fn malformed_headers_are_rejected() {
        for line in [
            "{ }",
            "{ Prefix Modifier \"open }",
            "{ Prefix Modifier \"a\" b }",
        ] {
            assert_eq!(ModHeader::parse(line), None, "{line:?}");
        }
    }
}
