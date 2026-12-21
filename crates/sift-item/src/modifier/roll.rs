//! Numbers and roll ranges inside modifier text: `41(39-42)%`, `+17(-40-+40)%`

/// A number in a modifier line, with its roll range from an advanced copy
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Roll {
    pub value: f64,
    /// Lower bound; for a single bound such as `85(75)` both bounds are equal
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Roll {
    pub(super) fn parse(number: &str, range: Option<&str>) -> Option<Self> {
        let value = number.parse().ok()?;
        let Some(range) = range else {
            return Some(Self {
                value,
                min: None,
                max: None,
            });
        };
        let (min, max) = split_range(range)?;
        let min = min.parse().ok()?;
        let max = max.map_or(Some(min), |max| max.parse().ok())?;
        Some(Self {
            value,
            min: Some(min),
            max: Some(max),
        })
    }
}

/// Text split into plain runs and numbers with an optional `(range)`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Piece<'a> {
    Text(&'a str),
    /// `range` is the text between the parentheses
    Roll {
        number: &'a str,
        range: Option<&'a str>,
    },
}

impl<'a> Piece<'a> {
    pub(super) fn split(text: &'a str) -> impl Iterator<Item = Self> + 'a {
        let mut rest = text;
        let mut pending: Option<Self> = None;
        std::iter::from_fn(move || {
            if let Some(piece) = pending.take() {
                return Some(piece);
            }
            if rest.is_empty() {
                return None;
            }
            let (before, number, after) = find_number(rest);
            let Some(number) = number else {
                rest = "";
                return Some(Self::Text(before));
            };
            let (range, after) = take_range(after);
            rest = after;
            let roll = Self::Roll { number, range };
            if before.is_empty() {
                Some(roll)
            } else {
                pending = Some(roll);
                Some(Self::Text(before))
            }
        })
    }
}

/// Split at the first number that starts a word: `(before, number, after)`
fn find_number(text: &str) -> (&str, Option<&str>, &str) {
    let mut previous = None;
    for (index, c) in text.char_indices() {
        let starts_word = previous.is_none_or(|p: char| !p.is_alphanumeric() && p != '.');
        if starts_word
            && (c.is_ascii_digit() || matches!(c, '+' | '-'))
            && let Some((before, from)) = text.split_at_checked(index)
            && let Some((number, after)) = take_number(from)
        {
            return (before, Some(number), after);
        }
        previous = Some(c);
    }
    (text, None, "")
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

#[cfg(test)]
mod tests {
    use super::*;

    fn rolls(text: &str) -> Vec<Roll> {
        Piece::split(text)
            .filter_map(|piece| match piece {
                Piece::Text(_) => None,
                Piece::Roll { number, range } => Roll::parse(number, range),
            })
            .collect()
    }

    fn roll(value: f64, min: f64, max: f64) -> Roll {
        Roll {
            value,
            min: Some(min),
            max: Some(max),
        }
    }

    #[test]
    fn advanced_ranges_are_read() {
        assert_eq!(
            rolls("Adds 5(1-5) to 82(62-89) Lightning Damage"),
            [roll(5.0, 1.0, 5.0), roll(82.0, 62.0, 89.0)]
        );
        assert_eq!(
            rolls("+17(-40-+40)% to Fire Resistance"),
            [roll(17.0, -40.0, 40.0)]
        );
        assert_eq!(
            rolls("Leeches 7.59(7-7.9)% of Damage"),
            [roll(7.59, 7.0, 7.9)]
        );
        assert_eq!(rolls("85(75)% increased Damage"), [roll(85.0, 75.0, 75.0)]);
    }

    #[test]
    fn plain_numbers_have_no_range() {
        let plain = Roll {
            value: 40.0,
            min: None,
            max: None,
        };
        assert_eq!(rolls("40% increased Mana Regeneration Rate"), [plain]);
        assert_eq!(rolls("Bladefall(Fireball-Divine Blast)"), []);
        assert_eq!(
            rolls("Grants Level 20 Summon Phantasm Skill (Tier 2)").len(),
            2
        );
        assert_eq!(rolls("Blight-ravaged x2 T4"), []);
    }

    #[test]
    fn pieces_cover_the_whole_text() {
        for text in [
            "Adds 5(1-5) to 82(62-89) Damage",
            "(3)",
            "+(",
            "1.",
            "-",
            "a1(2-)",
        ] {
            let joined: String = Piece::split(text)
                .map(|piece| match piece {
                    Piece::Text(text) => text.to_owned(),
                    Piece::Roll { number, range } => {
                        range.map_or_else(|| number.to_owned(), |r| format!("{number}({r})"))
                    }
                })
                .collect();
            assert_eq!(joined, text);
        }
    }
}
