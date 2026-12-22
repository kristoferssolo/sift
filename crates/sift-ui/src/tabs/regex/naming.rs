//! The name to save a preset under

/// The preset list's entry for a selection no preset holds
pub(super) const UNSAVED: &str = "Unsaved";

/// Longest name, in characters
const LONGEST: usize = 32;

/// The open name field
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Naming {
    pub(super) typed: String,
}

impl Naming {
    pub(super) fn new(name: Option<&str>) -> Self {
        Self {
            typed: name.unwrap_or_default().to_owned(),
        }
    }

    pub(super) fn edit(&mut self, typed: &str) {
        self.typed = typed.chars().take(LONGEST).collect();
    }

    /// The name, unless it is empty or looks like no preset at all
    pub(super) fn name(&self) -> Option<&str> {
        let name = self.typed.trim();
        (!name.is_empty() && !name.eq_ignore_ascii_case(UNSAVED)).then_some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed_short_and_not_the_word_for_none() {
        for (typed, name) in [
            (" Safe maps ", Some("Safe maps")),
            ("  ", None),
            ("unsaved", None),
        ] {
            assert_eq!(Naming::new(Some(typed)).name(), name);
        }
        let mut naming = Naming::default();
        naming.edit(&"ä".repeat(40));
        assert_eq!(naming.typed.chars().count(), LONGEST);
    }
}
