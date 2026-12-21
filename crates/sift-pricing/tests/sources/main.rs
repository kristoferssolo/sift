//! Parsing of every pricing source against recorded and documented
//! responses, currency conversion and league resolution
#![cfg(test)]

mod exchange;
mod leagues;
mod ninja;
mod properties;

use std::fmt::Write;

use sift_pricing::PriceBook;

/// Read a fixture from `tests/fixtures`
fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// A stable, readable summary of a book for snapshots
fn summary(book: &PriceBook) -> String {
    let mut out = format!(
        "game: {:?}\nleague: {}\nbase: {}\n\nrates:\n",
        book.game(),
        book.league().0,
        book.base()
    );
    let mut rates: Vec<_> = book.rates().iter().collect();
    rates.sort_by(|a, b| a.0.cmp(b.0));
    for (currency, value) in rates {
        writeln!(out, "  {currency}: {value}").unwrap();
    }
    out.push_str("\nlines:\n");
    for line in book.lines() {
        writeln!(
            out,
            "  [{}] {}{} = {} (change {:?}, volume {:?})",
            line.category,
            line.name,
            line.variant
                .as_deref()
                .map_or_default(|variant| format!(" <{variant}>")),
            line.value,
            line.change,
            line.volume,
        )
        .unwrap();
    }
    out
}
