//! Text replacements that can be undone

use crate::syntax::Span;

/// Replaces `removed` at byte offset `at` with `inserted`
///
/// It keeps the removed text, so a step inverts without the old document.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Splice {
    at: usize,
    removed: String,
    inserted: String,
}

/// Replacements of one edit, in text order and without overlaps
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Step(Vec<Splice>);

impl Step {
    pub(super) const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Queue a replacement of `span` in the text the step applies to
    pub(super) fn replace(&mut self, text: &str, span: Span, inserted: impl Into<String>) {
        self.0.push(Splice {
            at: span.start,
            removed: text.get(span.start..span.end).unwrap_or_default().into(),
            inserted: inserted.into(),
        });
        // Stable, so insertions at one offset keep their order
        self.0.sort_by_key(|splice| splice.at);
    }

    pub(super) fn insert(&mut self, at: usize, inserted: impl Into<String>) {
        let span = Span { start: at, end: at };
        self.replace("", span, inserted);
    }

    pub(super) fn apply(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut cursor = 0_usize;
        for splice in &self.0 {
            out.push_str(text.get(cursor..splice.at).unwrap_or_default());
            out.push_str(&splice.inserted);
            cursor = splice.at.saturating_add(splice.removed.len());
        }
        out.push_str(text.get(cursor..).unwrap_or_default());
        out
    }

    /// The step that turns the result of [`Step::apply`] back into its input
    pub(super) fn inverse(&self) -> Self {
        let (mut inserted, mut removed) = (0_usize, 0_usize);
        let splices = self.0.iter().map(|splice| {
            let at = splice.at.saturating_add(inserted).saturating_sub(removed);
            inserted = inserted.saturating_add(splice.inserted.len());
            removed = removed.saturating_add(splice.removed.len());
            Splice {
                at,
                removed: splice.inserted.clone(),
                inserted: splice.removed.clone(),
            }
        });
        Self(splices.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_restores_the_text() {
        let text = "one two three";
        let mut step = Step::default();
        step.replace(text, Span { start: 8, end: 13 }, "3");
        step.insert(3, "!");
        step.insert(3, "?");
        step.replace(text, Span { start: 0, end: 1 }, "zer");
        let edited = step.apply(text);
        assert_eq!(edited, "zerne!? two 3");
        assert_eq!(step.inverse().apply(&edited), text);
        assert_eq!(step.inverse().inverse().apply(text), edited);
    }
}
