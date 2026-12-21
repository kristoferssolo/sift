//! Matching single lines and raw clipboard text

use sift_item::{ModSource, Roll};

use crate::{
    Context,
    matcher::{StatIndex, StatMatch, Unmatched, key},
};

/// Basic copy suffixes and the source each one names
const ANNOTATIONS: [(&str, ModSource); 8] = [
    (" (implicit)", ModSource::Implicit),
    (" (enchant)", ModSource::Enchant),
    (" (crafted)", ModSource::Crafted),
    (" (fractured)", ModSource::Fractured),
    (" (desecrated)", ModSource::Desecrated),
    (" (rune)", ModSource::Rune),
    (" (added rune)", ModSource::Rune),
    (" (scourge)", ModSource::Scourge),
];

impl StatIndex {
    /// Match one stat line without a suffix, as [`sift_item::ModLine::text`]
    /// returns it; advanced copy ranges such as `41(39-42)` are allowed
    ///
    /// # Errors
    /// Returns why the line has no single trade stat.
    pub fn match_line(
        &self,
        line: &str,
        context: &Context<'_>,
    ) -> Result<StatMatch<'_>, Unmatched<'_>> {
        let (mut key, mut numbers) = (String::with_capacity(line.len()), Vec::new());
        key::line(line, &mut key, &mut numbers);
        self.resolve(&key, &numbers, context)
    }

    /// Match raw clipboard text of one stat, which may span several lines
    /// and end in an English basic copy suffix such as ` (crafted)`
    ///
    /// The suffix overrides the source of `context`.
    ///
    /// # Errors
    /// Returns why the text has no single trade stat.
    pub fn match_text(
        &self,
        text: &str,
        context: &Context<'_>,
    ) -> Result<StatMatch<'_>, Unmatched<'_>> {
        let mut context = *context;
        let (mut key, mut numbers, mut line_key, mut line_numbers) =
            (String::new(), Vec::new(), String::new(), Vec::<Roll>::new());
        for (i, line) in text.lines().enumerate() {
            let suffix = ANNOTATIONS
                .iter()
                .find_map(|(suffix, source)| Some((line.strip_suffix(suffix)?, *source)));
            let line = match suffix {
                Some((rest, source)) => {
                    context.source = source;
                    rest
                }
                None => line,
            };
            key::line(line, &mut line_key, &mut line_numbers);
            if i > 0 {
                key.push('\n');
            }
            key.push_str(&line_key);
            numbers.append(&mut line_numbers);
        }
        self.resolve(&key, &numbers, &context)
    }
}
