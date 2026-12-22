//! Patterns for "at least this much"

/// Largest minimum the patterns support
pub(super) const MAX: u16 = 999;

/// Alternatives that match a whole number from its first digit on exactly
/// when it is at least `min`
///
/// Holds for numbers of up to three digits without leading zeros. Each
/// alternative matches the start of a number, never past its end.
pub(super) fn at_least(min: u16) -> Vec<String> {
    let digits: Vec<u8> = min
        .to_string()
        .bytes()
        .map(|digit| digit.saturating_sub(b'0'))
        .collect();
    let length = digits.len();
    let Some(last) = digits.iter().rposition(|digit| *digit != 0) else {
        return vec![any(1)];
    };
    if min == 1 {
        // Every larger number starts with one of these too
        return vec!["[1-9]".into()];
    }
    let mut out: Vec<String> = digits
        .iter()
        .take(last.saturating_add(1))
        .enumerate()
        .filter_map(|(at, digit)| {
            // Share the first digits, then exceed this one; the last
            // significant digit may also be equal
            let low = digit.saturating_add(u8::from(at != last));
            let class = if at == 0 && low == 1 {
                any(1)
            } else {
                from(low)?
            };
            let shared: String = digits.iter().take(at).map(u8::to_string).collect();
            let rest = length.saturating_sub(at.saturating_add(1));
            Some(format!("{shared}{}", with_rest(&class, rest)))
        })
        .collect();
    if length < 3 && out.first().is_none_or(|first| *first != any(length)) {
        // Any number with more digits is larger
        out.push(any(length.saturating_add(1)));
    }
    out
}

/// `class` followed by `rest` arbitrary digits
fn with_rest(class: &str, rest: usize) -> String {
    if class == any(1) {
        any(rest.saturating_add(1))
    } else {
        format!("{class}{}", any(rest))
    }
}

/// Class of the digits from `low` to 9
fn from(low: u8) -> Option<String> {
    match low {
        0 => Some(any(1)),
        1..=7 => Some(format!("[{low}-9]")),
        8 => Some("[89]".into()),
        9 => Some("9".into()),
        _ => None,
    }
}

/// Pattern of `count` arbitrary digits
fn any(count: usize) -> String {
    if count > 2 {
        format!("\\d{{{count}}}")
    } else {
        "\\d".repeat(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_stay_short() {
        for (min, expected) in [
            (0, r"\d"),
            (1, r"[1-9]"),
            (9, r"9|\d\d"),
            (10, r"\d\d"),
            (80, r"[89]\d|\d{3}"),
            (85, r"9\d|8[5-9]|\d{3}"),
            (99, r"99|\d{3}"),
            (100, r"\d{3}"),
            (120, r"[2-9]\d\d|1[2-9]\d"),
            (999, r"999"),
        ] {
            assert_eq!(at_least(min).join("|"), expected, "{min}");
        }
    }
}
