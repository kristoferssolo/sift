//! Recent price checks in temporary databases
#![cfg(test)]

use std::path::Path;

use sift_store::{CheckRecord, CheckSummary, History, PriceRecord, State};
use sqlx::{
    SqlitePool,
    migrate::Migrator,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use tempfile::tempdir;

/// 2026-12-21 16:20 UTC
const NOW: i64 = 1_797_870_000;

fn price(amount: f64) -> PriceRecord {
    PriceRecord {
        amount,
        currency: "chaos".to_owned(),
        estimated: false,
    }
}

fn check(item: &str, at: i64, amount: Option<f64>) -> CheckRecord {
    CheckRecord {
        game: "poe1".to_owned(),
        league: "Standard".to_owned(),
        at,
        name: item.to_owned(),
        base: Some("Two-Stone Ring".to_owned()),
        price: amount.map(price),
        item: format!("Rarity: Rare\n{item}\n"),
    }
}

async fn raw(dir: &Path) -> SqlitePool {
    let options = SqliteConnectOptions::new()
        .filename(dir.join("state.db"))
        .create_if_missing(true);
    SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap()
}

/// The rows of `game` that can be read
async fn listed(history: &History, game: &str) -> Vec<CheckSummary> {
    let rows = history.list(game).await.unwrap();
    rows.into_iter().filter_map(Result::ok).collect()
}

/// Names and amounts, newest first
async fn outline(history: &History) -> Vec<(String, Option<f64>)> {
    let rows = listed(history, "poe1").await.into_iter();
    rows.map(|row| (row.name, row.price.map(|price| price.amount)))
        .collect()
}

fn row(name: &str, amount: Option<f64>) -> (String, Option<f64>) {
    (name.to_owned(), amount)
}

#[tokio::test]
async fn checks_survive_a_restart_with_everything_in_them() {
    let dir = tempdir().unwrap();
    let state = State::open(dir.path()).await.unwrap();
    let ring = check("Rapture Loop", NOW, Some(5.5));
    let id = state.history().add(&ring, 9).await.unwrap();
    let other = CheckRecord {
        game: "poe2".to_owned(),
        base: None,
        ..check("Chaos Orb", NOW + 1, None)
    };
    state.history().add(&other, 9).await.unwrap();
    state.close().await.unwrap();

    let state = State::open(dir.path()).await.unwrap();
    let history = state.history();
    assert!(history.get(id).await.unwrap().unwrap() == ring);
    let [summary] = listed(&history, "poe1").await.try_into().unwrap();
    assert_eq!((summary.id, summary.at), (id, NOW));
    assert_eq!(summary.price, Some(price(5.5)));
    let offset = history.utc_offset(NOW).await.unwrap();
    assert_eq!(summary.utc_offset, offset);
    assert!(offset.abs() <= 14 * 3600 && offset % 900 == 0, "{offset}");
    let [other] = listed(&history, "poe2").await.try_into().unwrap();
    assert_eq!((other.base, other.price), (None, None));
}

#[tokio::test]
async fn a_database_of_the_first_version_gets_the_table_and_keeps_its_values() {
    let dir = tempdir().unwrap();
    let mut first: Migrator = sqlx::migrate!("./migrations/state");
    first.migrations = first.iter().take(1).cloned().collect();
    let pool = raw(dir.path()).await;
    first.run(&pool).await.unwrap();
    sqlx::query("INSERT INTO state (key, value) VALUES ('kept', '42')")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    let state = State::open(dir.path()).await.unwrap();
    assert_eq!(state.get::<u32>("kept").await.unwrap(), Some(42));
    let history = state.history();
    assert_eq!(outline(&history).await, []);
    let ring = check("Rapture Loop", NOW, None);
    history.add(&ring, 9).await.unwrap();
    assert_eq!(outline(&history).await, [row("Rapture Loop", None)]);
}

#[tokio::test]
async fn an_item_shows_once_but_an_unpriced_check_keeps_its_older_price() {
    let dir = tempdir().unwrap();
    let state = State::open(dir.path()).await.unwrap();
    let history = state.history();
    for (item, at, amount) in [("Ring", 0, Some(5.0)), ("Belt", 1, None), ("Belt", 2, None)] {
        history
            .add(&check(item, NOW + at, amount), 9)
            .await
            .unwrap();
    }
    let belts = [row("Belt", None), row("Ring", Some(5.0))];
    assert_eq!(outline(&history).await, belts);

    let again = history.add(&check("Ring", NOW + 3, None), 9).await.unwrap();
    let both = [row("Ring", None), row("Belt", None), row("Ring", Some(5.0))];
    assert_eq!(
        outline(&history).await,
        both,
        "the only price is an old one"
    );

    let found = history.set_price(again, &price(7.0), NOW + 4).await;
    assert!(found.unwrap());
    let once = [row("Ring", Some(7.0)), row("Belt", None)];
    assert_eq!(outline(&history).await, once);

    let hardcore = CheckRecord {
        league: "Hardcore".to_owned(),
        ..check("Ring", NOW + 5, Some(1.0))
    };
    history.add(&hardcore, 9).await.unwrap();
    assert_eq!(outline(&history).await.len(), 3, "another league");
    assert!(!history.set_price(99, &price(1.0), NOW).await.unwrap());
}

#[tokio::test]
async fn only_the_newest_checks_of_each_game_stay() {
    let dir = tempdir().unwrap();
    let state = State::open(dir.path()).await.unwrap();
    let history = state.history();
    let other = CheckRecord {
        game: "poe2".to_owned(),
        ..check("Other", NOW, None)
    };
    history.add(&other, 3).await.unwrap();
    for index in 0..5 {
        // The clock is set back before the last one
        let at = if index == 4 { NOW - 9999 } else { NOW + index };
        let name = format!("Item {index}");
        history.add(&check(&name, at, None), 3).await.unwrap();
    }
    let names = [
        row("Item 3", None),
        row("Item 2", None),
        row("Item 4", None),
    ];
    assert_eq!(outline(&history).await, names);
    assert_eq!(listed(&history, "poe2").await.len(), 1);
}

#[tokio::test]
async fn a_damaged_row_hides_no_other() {
    let dir = tempdir().unwrap();
    let state = State::open(dir.path()).await.unwrap();
    let history = state.history();
    let mut ids = Vec::new();
    for item in ["Good", "Name", "Time", "Price"] {
        ids.push(history.add(&check(item, NOW, Some(1.0)), 9).await.unwrap());
    }
    let pool = raw(dir.path()).await;
    for (id, change) in ids.iter().skip(1).zip([
        "name = x'ff00'",
        "checked_at = 'yesterday'",
        "price_amount = 'many'",
    ]) {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE price_checks SET {change} WHERE id = {id}"
        )))
        .execute(&pool)
        .await
        .unwrap();
    }
    pool.close().await;
    let rows = history.list("poe1").await.unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(outline(&history).await, [row("Good", Some(1.0))]);
}
