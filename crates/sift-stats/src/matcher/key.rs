//! Canonical keys: each number in a line, and each placeholder in a stat
//! description template, becomes `#`
//!
//! Lines and templates go through the same scanner, so a key built from a
//! clipboard line equals the key of the template that rendered it. A number
//! counts only at the start of a word, and a `+` or `-` directly before it
//! folds into the `#`, so `+12`, `-12` and `12` share a key. Text is
//! lowercased, because patches change capitalization without changing the
//! stat.

use sift_item::Roll;

/// One `#` of a template key
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Slot {
    /// A number written into the template text, such as the `1` of
    /// `Adds 1 to Maximum Life per {0} Intelligence`
    Literal(f64),
    /// Placeholder `{index}`; `negative` when the template prints a literal
    /// `-` before it, so the displayed number is the negated value
    Stat { index: usize, negative: bool },
}

/// Build the key of a clipboard line and collect its numbers in order
///
/// Advanced copy ranges such as `41(39-42)` become one `#` whose roll keeps
/// the range. `key` and `rolls` are cleared first so callers can reuse them.
pub(super) fn line(text: &str, key: &mut String, rolls: &mut Vec<Roll>) {
    key.clear();
    rolls.clear();
    let mut rest = text;
    let mut after_token = false;
    while let Some((before, number, after)) = next_number(rest, false, after_token) {
        after_token = true;
        push_folded(key, before);
        key.push('#');
        if let Token::Number { value, range } = number {
            rolls.push(roll(value, range));
        }
        rest = after;
    }
    push_folded(key, rest);
}

/// Build the key of a description template with its slots
///
/// A malformed placeholder such as `{x}` stays text. `None` only if a
/// literal number fails to parse.
///
/// `PoE2` markup such as `[Physical]` or `[Trap|Traps]` renders as its last
/// alternative, as the client prints it.
pub(super) fn template(text: &str) -> Option<(String, Vec<Slot>)> {
    let plain = strip_markup(text);
    let mut key = String::with_capacity(plain.len());
    let mut slots = Vec::new();
    let mut rest = plain.as_str();
    let mut after_token = false;
    while let Some((before, token, after)) = next_number(rest, true, after_token) {
        after_token = true;
        push_folded(&mut key, before);
        key.push('#');
        slots.push(match token {
            Token::Number { value, .. } => Slot::Literal(value.parse().ok()?),
            Token::Placeholder { index, negative } => Slot::Stat { index, negative },
        });
        rest = after;
    }
    push_folded(&mut key, rest);
    Some((key, slots))
}

/// Append `text` lowercased
fn push_folded(key: &mut String, text: &str) {
    if text.is_ascii() {
        key.extend(text.bytes().map(|b| char::from(b.to_ascii_lowercase())));
    } else {
        key.extend(text.chars().flat_map(char::to_lowercase));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token<'a> {
    /// Signed number text and the inside of a following `(range)`
    Number {
        value: &'a str,
        range: Option<&'a str>,
    },
    Placeholder {
        index: usize,
        negative: bool,
    },
}

/// Split at the first number that starts a word: `(before, token, after)`
///
/// `after_token` says `text` directly follows a number, so it does not
/// start a word: the `-2` of `1-2` is text and a number, not `-2`.
fn next_number(text: &str, template: bool, after_token: bool) -> Option<(&str, Token<'_>, &str)> {
    let mut previous = after_token.then_some('0');
    for (index, c) in text.char_indices() {
        let starts_word = previous.is_none_or(|p| {
            !(p.is_alphanumeric() || p == '.' || (template && matches!(p, '}' | '{')))
        });
        previous = Some(c);
        if !starts_word || !(c.is_ascii_digit() || matches!(c, '+' | '-' | '{')) {
            continue;
        }
        let (before, from) = text.split_at_checked(index)?;
        if let Some((token, after)) = take_token(from, template) {
            return Some((before, token, after));
        }
    }
    None
}

/// Take a signed number with an optional range, or a signed placeholder
fn take_token(text: &str, template: bool) -> Option<(Token<'_>, &str)> {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if template && let Some(inner) = unsigned.strip_prefix('{') {
        let (digits, after) = inner.split_once('}')?;
        let index = digits.parse().ok()?;
        let negative = text.starts_with('-');
        return Some((Token::Placeholder { index, negative }, after));
    }
    let (value, after) = take_number(text)?;
    let (range, after) = take_range(after);
    Some((Token::Number { value, range }, after))
}

/// Take `[+-]digits[.digits]` from the start of `text`
fn take_number(text: &str) -> Option<(&str, &str)> {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let after_digits = unsigned.trim_start_matches(|c: char| c.is_ascii_digit());
    if after_digits.len() == unsigned.len() {
        return None;
    }
    let after = after_digits
        .strip_prefix('.')
        .filter(|fraction| fraction.starts_with(|c: char| c.is_ascii_digit()))
        .map_or(after_digits, |fraction| {
            fraction.trim_start_matches(|c: char| c.is_ascii_digit())
        });
    let length = text.len().checked_sub(after.len())?;
    text.split_at_checked(length)
}

/// Take `(min-max)` or `(value)` directly after a number
fn take_range(text: &str) -> (Option<&str>, &str) {
    text.strip_prefix('(')
        .and_then(|inner| inner.split_once(')'))
        .filter(|(range, _)| split_range(range).is_some())
        .map_or((None, text), |(range, after)| (Some(range), after))
}

/// `min-max` or a single bound, each a signed number
fn split_range(range: &str) -> Option<(&str, Option<&str>)> {
    let (min, rest) = take_number(range)?;
    if rest.is_empty() {
        return Some((min, None));
    }
    let (max, rest) = take_number(rest.strip_prefix('-')?)?;
    rest.is_empty().then_some((min, Some(max)))
}

fn roll(value: &str, range: Option<&str>) -> Roll {
    let parse = |text: &str| text.parse::<f64>().ok();
    let (min, max) = range
        .and_then(split_range)
        .map_or((None, None), |(min, max)| {
            let min = parse(min);
            (min, max.map_or(min, parse))
        });
    Roll {
        value: parse(value).unwrap_or_default(),
        min,
        max,
    }
}

/// Replace `[A|B]` with `B` and `[A]` with `A`
fn strip_markup(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('[') {
        let Some((inner, after)) = after.split_once(']') else {
            break;
        };
        plain.push_str(before);
        plain.push_str(inner.rsplit_once('|').map_or(inner, |(_, shown)| shown));
        rest = after;
    }
    plain.push_str(rest);
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line_key(text: &str) -> (String, Vec<Roll>) {
        let (mut key, mut rolls) = (String::new(), Vec::new());
        line(text, &mut key, &mut rolls);
        (key, rolls)
    }

    fn plain(value: f64) -> Roll {
        Roll {
            value,
            min: None,
            max: None,
        }
    }

    #[test]
    fn signs_and_numbers_fold_into_one_placeholder() {
        assert_eq!(
            line_key("+12 to maximum Life"),
            ("# to maximum life".into(), vec![plain(12.0)])
        );
        assert_eq!(
            line_key("-7% to Chaos Resistance"),
            ("#% to chaos resistance".into(), vec![plain(-7.0)])
        );
        assert_eq!(
            line_key("Leeches 0.5% of Physical Attack Damage as Life").1,
            [plain(0.5)]
        );
    }

    #[test]
    fn advanced_ranges_stay_on_the_roll() {
        let (key, rolls) = line_key("Adds 10(1-16) to 273(239-300) Lightning Damage");
        assert_eq!(key, "adds # to # lightning damage");
        assert_eq!(
            rolls,
            [
                Roll {
                    value: 10.0,
                    min: Some(1.0),
                    max: Some(16.0)
                },
                Roll {
                    value: 273.0,
                    min: Some(239.0),
                    max: Some(300.0)
                }
            ]
        );
        let (key, rolls) = line_key("+17(-40-+40)% to Fire Resistance");
        assert_eq!(key, "#% to fire resistance");
        assert_eq!(rolls.first().and_then(|r| r.min), Some(-40.0));
    }

    #[test]
    fn numbers_inside_words_stay_text() {
        assert_eq!(line_key("Tier x2 T4").0, "tier x2 t4");
        assert_eq!(line_key("Adds 1-2").0, "adds #-#");
    }

    #[test]
    fn templates_match_rendered_lines() {
        let cases = [
            ("{0} to maximum Life", "+40 to maximum Life"),
            (
                "+{0} to Maximum Life per Red Socket",
                "+5 to Maximum Life per Red Socket",
            ),
            (
                "Adds {0} to {1} Fire Damage",
                "Adds 3(2-4) to 7 Fire Damage",
            ),
            (
                "{0}% increased [Physical] Damage",
                "80% increased Physical Damage",
            ),
            (
                "{0}% chance to Ignite [Trap|Traps]",
                "5% chance to Ignite Traps",
            ),
            ("Adds {0}-{1} Damage", "Adds 1-2 Damage"),
        ];
        for (text, rendered) in cases {
            assert_eq!(template(text).map(|t| t.0), Some(line_key(rendered).0));
        }
    }

    #[test]
    fn template_slots_record_literals_and_signs() {
        assert_eq!(
            template("Adds 1 to Maximum Life per {0} Intelligence"),
            Some((
                "adds # to maximum life per # intelligence".into(),
                vec![
                    Slot::Literal(1.0),
                    Slot::Stat {
                        index: 0,
                        negative: false
                    }
                ]
            ))
        );
        assert_eq!(
            template("-{0} Physical Damage taken from Hits").map(|t| t.1),
            Some(vec![Slot::Stat {
                index: 0,
                negative: true
            }])
        );
        assert_eq!(template("Broken {x}"), Some(("broken {x}".into(), vec![])));
    }
}
