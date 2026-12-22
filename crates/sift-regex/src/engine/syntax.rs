//! The search box syntax
//!
//! Terms are separated by spaces and an item must match each of them. Quotes
//! keep spaces inside a term. A term is a case-insensitive regular
//! expression, tried on each line of the item, and a leading `!` inverts it
//! as a whole.

/// Term that matches any of the alternatives, or none of them when negated
///
/// Alternatives are regex source without quotes.
pub(super) fn term(negated: bool, alternatives: &[&str]) -> String {
    let body = alternatives.join("|");
    let sign = if negated { "!" } else { "" };
    if body.contains(' ') {
        format!("\"{sign}{body}\"")
    } else {
        format!("{sign}{body}")
    }
}

/// Regex source that matches `text` literally
pub(super) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (at, c) in text.chars().enumerate() {
        // A `!` at the start of a term would invert it
        if r"\.^$|?*+()[]{}".contains(c) || (at == 0 && c == '!') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_only_guard_spaces() {
        assert_eq!(term(false, &["one", "two"]), "one|two");
        assert_eq!(term(true, &["one", "two"]), "!one|two");
        assert_eq!(term(true, &["one two", "three"]), "\"!one two|three\"");
    }

    #[test]
    fn metacharacters_are_literal() {
        assert_eq!(escape("+5% (max)"), r"\+5% \(max\)");
        assert_eq!(escape("!wow!"), r"\!wow!");
    }
}
