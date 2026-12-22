//! What the card shows, as plain values: mod rows, the listing count and
//! the listing rows, derived from a price check without any widget

use std::{fmt::Write as _, time::Duration};

use sift_core::price_check::{Failure, Prices, Results};
use sift_game::Game;
use sift_item::Rarity;
use sift_theme::Rarity as RarityToken;
use sift_trade::{Listing, StatFilter};
use sift_widgets::theme::TextClass;

/// Listing rows the card shows
pub(super) const LISTING_ROWS: usize = 4;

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

/// One stat filter of the card, with the edit buffers of its bounds
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ModRow {
    /// Usually one line; a stat such as a flask's double immunity has more
    pub(super) lines: Vec<ModLine>,
    /// The minimum bound as typed; starts from the query
    pub(super) min: String,
    /// The maximum bound as typed; starts from the query
    pub(super) max: String,
}

impl ModRow {
    pub(super) fn new(stat: &StatFilter) -> Self {
        let mut lines = ModLine::all(&stat.text);
        if let Some(sum) = stat.value {
            add_up(&mut lines, sum);
        }
        Self {
            lines,
            min: stat.range.min.map_or_else(String::new, number),
            max: stat.range.max.map_or_else(String::new, number),
        }
    }
}

/// One entry of the mod list
#[derive(Clone, Copy, Debug)]
pub(super) enum ModEntry<'a> {
    /// A stat the search can filter by
    Filter {
        /// Index into the query's stats
        index: usize,
        included: bool,
        row: &'a ModRow,
    },
    /// A mod the search ignores, because it matches no single trade stat
    Unsearchable(&'a [ModLine]),
}

/// Replace a stat rolled by several modifiers, such as two lines of fire
/// resistance, by one line with its `sum`
///
/// Lines that differ in more than their leading roll all stay: they are one
/// stat of several lines, or say more than their sum.
fn add_up(lines: &mut Vec<ModLine>, sum: f64) {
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

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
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

/// A bound or amount: whole numbers without decimals, others with at most
/// two
pub(super) fn number(value: f64) -> String {
    let mut text = format!("{value:.2}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text == "-0" { "0".to_owned() } else { text }
}

/// The game selector's label
pub(super) const fn game_label(game: Game) -> &'static str {
    match game {
        Game::Poe1 => "PoE 1",
        Game::Poe2 => "PoE 2",
    }
}

/// The colour of an item name; rarities without a token use body text
pub(super) const fn rarity_class(rarity: Option<&Rarity>) -> TextClass {
    TextClass::Rarity(match rarity {
        Some(Rarity::Normal) => RarityToken::Normal,
        Some(Rarity::Magic) => RarityToken::Magic,
        Some(Rarity::Rare) => RarityToken::Rare,
        Some(Rarity::Unique) => RarityToken::Unique,
        Some(Rarity::Gem) => RarityToken::Gem,
        Some(Rarity::Currency) => RarityToken::Currency,
        Some(Rarity::DivinationCard | Rarity::Quest | Rarity::Other(_)) | None => {
            return TextClass::Body;
        }
    })
}

/// The listing count, or that the search is running; a failed check has none
pub(super) fn count(prices: &Prices) -> Option<String> {
    match prices {
        Prices::Loading => Some("Searching…".to_owned()),
        Prices::Listed(results) => Some(total(results)),
        Prices::Failed(_) => None,
    }
}

fn total(results: &Results) -> String {
    let plus = if results.inexact { "+" } else { "" };
    let noun = if results.total == 1 && !results.inexact {
        "listing"
    } else {
        "listings"
    };
    format!("{}{plus} {noun}", results.total)
}

/// What stands in the listings' place when there are none to come
pub(super) fn notice(prices: &Prices) -> Option<(String, TextClass)> {
    match prices {
        Prices::Failed(failure) => Some((failure_text(*failure), TextClass::Warning)),
        Prices::Listed(results) if results.total == 0 => {
            Some(("No matches".to_owned(), TextClass::Dim))
        }
        Prices::Listed(_) | Prices::Loading => None,
    }
}

fn failure_text(failure: Failure) -> String {
    match failure {
        Failure::RateLimited { retry_in } => format!("Rate limited, retry in {}", wait(retry_in)),
        Failure::Challenged => "Open the trade site in a browser".to_owned(),
        Failure::Busy => "Trade busy, try again".to_owned(),
        Failure::Unreachable => "Trade site unreachable".to_owned(),
        Failure::Rejected => "Search refused".to_owned(),
    }
}

/// A wait rounded up to whole seconds, or minutes from two minutes on
fn wait(duration: Duration) -> String {
    let seconds = duration
        .as_secs()
        .saturating_add(u64::from(duration.subsec_nanos() > 0))
        .max(1);
    if seconds < 120 {
        format!("{seconds} s")
    } else {
        format!("{} min", seconds.div_ceil(60))
    }
}

/// One listing row: price, item level and age
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ListingRow {
    pub(super) price: String,
    pub(super) level: String,
    pub(super) age: String,
}

/// The priced listings the card shows, cheapest first
pub(super) fn listing_rows(results: &Results) -> Vec<ListingRow> {
    results
        .listings
        .iter()
        .filter_map(|listing| listing_row(listing, results.checked_at))
        .take(LISTING_ROWS)
        .collect()
}

fn listing_row(listing: &Listing, checked_at: u64) -> Option<ListingRow> {
    let price = listing.price.as_ref()?;
    Some(ListingRow {
        price: format!("{} {}", number(price.amount), currency(&price.currency)),
        level: listing
            .item
            .item_level
            .map_or_else(String::new, |level| format!("iLvl {level}")),
        age: age(checked_at.saturating_sub(listing.listed.unix_seconds())),
    })
}

/// A trade currency id such as `exalted` as a name: `Exalted`
fn currency(id: &str) -> String {
    capitalized(&id.replace('-', " "))
}

/// How long ago a listing was indexed, in whole minutes, hours or days
fn age(seconds: u64) -> String {
    let minutes = (seconds / 60).max(1);
    let hours = seconds / 3600;
    let days = seconds / 86_400;
    let mut text = String::new();
    // Writing to a String cannot fail
    let _ = match (days, hours) {
        (0, 0) => write!(text, "{minutes} min ago"),
        (0, _) => write!(text, "{hours} hr ago"),
        (1, _) => write!(text, "1 day ago"),
        _ => write!(text, "{days} days ago"),
    };
    text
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
    fn numbers_drop_needless_decimals() {
        assert_eq!(number(128.0), "128");
        assert_eq!(number(6.83), "6.83");
        assert_eq!(number(0.5), "0.5");
        assert_eq!(number(-0.001), "0");
        assert_eq!(number(2.999), "3");
    }

    #[test]
    fn summed_values_keep_the_first_lines_decoration() {
        assert_eq!(resign("+20%", 45.0), "+45%");
        assert_eq!(resign("12", 30.0), "30");
    }

    #[test]
    fn ages_round_down_to_the_largest_unit() {
        assert_eq!(age(0), "1 min ago");
        assert_eq!(age(6 * 60 + 59), "6 min ago");
        assert_eq!(age(3600), "1 hr ago");
        assert_eq!(age(3 * 3600 + 1), "3 hr ago");
        assert_eq!(age(86_400), "1 day ago");
        assert_eq!(age(5 * 86_400), "5 days ago");
    }

    #[test]
    fn waits_round_up() {
        assert_eq!(wait(Duration::from_millis(1)), "1 s");
        assert_eq!(wait(Duration::from_secs(60)), "60 s");
        assert_eq!(wait(Duration::from_millis(59_001)), "60 s");
        assert_eq!(wait(Duration::from_secs(150)), "3 min");
    }

    #[test]
    fn currencies_read_as_names() {
        assert_eq!(currency("exalted"), "Exalted");
        assert_eq!(currency("chaos"), "Chaos");
        assert_eq!(currency("architects-orb"), "Architects orb");
    }

    #[test]
    fn listing_counts_name_their_number() {
        let results = |total, inexact| Results {
            total,
            inexact,
            listings: Vec::new(),
            checked_at: 0,
        };
        assert_eq!(total(&results(0, false)), "0 listings");
        assert_eq!(total(&results(1, false)), "1 listing");
        assert_eq!(total(&results(18, false)), "18 listings");
        assert_eq!(total(&results(10_000, true)), "10000+ listings");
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
