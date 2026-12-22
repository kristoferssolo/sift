//! Mod text split into its roll and its stat

use crate::tabs::price::text::number;

/// One line of mod text
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ModLine {
    /// The emphasised roll, such as `+143`
    pub(super) value: Option<String>,
    /// The stat without its roll, such as `to Evasion Rating`
    pub(super) text: String,
}

impl ModLine {
    /// The lines of one stat's text
    pub(super) fn all(text: &str) -> Vec<Self> {
        text.lines().map(Self::new).collect()
    }

    /// `+143(124-151) to Evasion Rating` as `+143` and `to Evasion Rating`;
    /// a line that starts with no roll keeps its text
    fn new(line: &str) -> Self {
        let line = without_ranges(line);
        if let Some((value, rest)) = split_number(&line)
            && let Some(rest) = rest.strip_prefix(' ')
        {
            return Self {
                value: Some(value.to_owned()),
                text: rest.to_owned(),
            };
        }
        Self {
            value: None,
            text: line,
        }
    }
}

/// Replace a stat rolled by several modifiers, such as two lines of fire
/// resistance, by one line with its `sum`
///
/// Lines that differ in more than their leading roll all stay: they are one
/// stat of several lines, or say more than their sum.
pub(super) fn add_up(lines: &mut Vec<ModLine>, sum: f64) {
    let [first, rest @ ..] = lines.as_mut_slice() else {
        return;
    };
    let Some(value) = &first.value else {
        return;
    };
    let same = |line: &ModLine| line.value.is_some() && line.text == first.text;
    if !rest.is_empty() && rest.iter().all(same) {
        first.value = Some(resign(value, sum));
        lines.truncate(1);
    }
}

/// A leading number with its sign and percent sign, and the rest
fn split_number(text: &str) -> Option<(&str, &str)> {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let digits = unsigned
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(unsigned.len());
    if digits == 0 || !unsigned.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let sign = text.len().checked_sub(unsigned.len())?;
    let mut end = sign.checked_add(digits)?;
    if text.get(end..)?.starts_with('%') {
        end = end.checked_add(1)?;
    }
    text.split_at_checked(end)
}

/// `line` without the `(min-max)` roll ranges of an advanced copy
fn without_ranges(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('(') {
        let (before, after) = rest.split_at(open);
        out.push_str(before);
        let range = after
            .find(')')
            .and_then(|close| after.get(1..close).map(|inner| (inner, close)))
            .filter(|(inner, _)| is_range(inner) && before.ends_with(|c: char| c.is_ascii_digit()));
        if let Some((_, close)) = range {
            rest = after.get(close.saturating_add(1)..).unwrap_or_default();
        } else {
            out.push('(');
            rest = after.get(1..).unwrap_or_default();
        }
    }
    out.push_str(rest);
    out
}

/// `124-151` or `7-7.9`
fn is_range(text: &str) -> bool {
    text.split_once('-')
        .is_some_and(|(low, high)| is_decimal(low) && is_decimal(high))
}

fn is_decimal(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// `sum` written like `value`: with its leading `+` and trailing `%`
fn resign(value: &str, sum: f64) -> String {
    let plus = if value.starts_with('+') && sum >= 0.0 {
        "+"
    } else {
        ""
    };
    let percent = if value.ends_with('%') { "%" } else { "" };
    format!("{plus}{}{percent}", number(sum))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mod_lines_split_into_roll_and_stat() {
        let cases = [
            (
                "+143(124-151) to Evasion Rating",
                Some("+143"),
                "to Evasion Rating",
            ),
            (
                "+8(7-10)% to all Elemental Resistances",
                Some("+8%"),
                "to all Elemental Resistances",
            ),
            (
                "Adds 10(1-16) to 273(239-300) Lightning Damage",
                None,
                "Adds 10 to 273 Lightning Damage",
            ),
            (
                "Leeches 7.59(7-7.9)% of Physical Damage as Mana",
                None,
                "Leeches 7.59% of Physical Damage as Mana",
            ),
            ("Has Shaper Influence", None, "Has Shaper Influence"),
            ("Gain (a-b) nothing", None, "Gain (a-b) nothing"),
        ];
        for (line, value, text) in cases {
            let got = ModLine::new(line);
            assert_eq!(got.value.as_deref(), value, "{line}");
            assert_eq!(got.text, text, "{line}");
        }
    }

    #[test]
    fn summed_values_keep_the_first_lines_decoration() {
        assert_eq!(resign("+20%", 45.0), "+45%");
        assert_eq!(resign("12", 30.0), "30");
    }

    #[test]
    fn only_equal_lines_of_plain_rolls_add_up() {
        let summed = |lines: &[&str], sum| {
            let mut lines: Vec<_> = lines.iter().copied().map(ModLine::new).collect();
            add_up(&mut lines, sum);
            lines
                .into_iter()
                .map(|line| format!("{} {}", line.value.unwrap_or_default(), line.text))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            summed(
                &["+20% to Fire Resistance", "+25% to Fire Resistance"],
                45.0
            ),
            ["+45% to Fire Resistance"]
        );
        assert_eq!(
            summed(
                &["10% increased Attack Speed", "4% reduced Attack Speed"],
                6.0
            ),
            ["10% increased Attack Speed", "4% reduced Attack Speed"]
        );
        assert_eq!(
            summed(&["Adds 1 to 3 Fire Damage", "Adds 2 to 4 Fire Damage"], 5.0),
            [" Adds 1 to 3 Fire Damage", " Adds 2 to 4 Fire Damage"]
        );
    }
}
