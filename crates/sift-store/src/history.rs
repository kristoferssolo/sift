//! Recent price checks in `state.db`
//!
//! The item text can hold a note the player wrote, so the types that carry it
//! have no `Debug` output.
use crate::{Error, State};
use sqlx::{Row, SqliteConnection, SqlitePool, sqlite::SqliteRow};

/// The price checks of both games, newest first
#[derive(Clone)]
pub struct History(SqlitePool);

/// A price as it was shown
#[derive(Clone, Debug, PartialEq)]
pub struct PriceRecord {
    pub amount: f64,
    pub currency: String,
    /// What the item usually sells for, rather than what a listing asks
    pub estimated: bool,
}

/// One price check with everything that reopens it
#[derive(Clone, PartialEq)]
pub struct CheckRecord {
    pub game: String,
    pub league: String,
    /// When the price was shown, or when the check ran if none was, in Unix
    /// seconds
    pub at: i64,
    pub name: String,
    pub base: Option<String>,
    pub price: Option<PriceRecord>,
    /// The item as the game copied it
    pub item: String,
}

/// One price check as a list shows it
#[derive(Clone, Debug, PartialEq)]
pub struct CheckSummary {
    pub id: i64,
    pub league: String,
    pub at: i64,
    /// Seconds to add to `at` for the local wall clock at that time
    pub utc_offset: i64,
    pub name: String,
    pub base: Option<String>,
    pub price: Option<PriceRecord>,
}

impl State {
    /// The recent price checks, which share this pool
    #[must_use]
    pub fn history(&self) -> History {
        History(self.pool().clone())
    }
}

impl History {
    /// Store `check` and return its id
    ///
    /// Older checks of the same item text in the same league go: all of them
    /// if `check` has a price, otherwise only those without one, so that a
    /// check that found nothing never costs an earlier price. Of the game's
    /// checks the newest `keep` stay.
    ///
    /// # Errors
    /// Returns database errors; nothing changes then.
    pub async fn add(&self, check: &CheckRecord, keep: u32) -> Result<i64, Error> {
        let mut tx = self.0.begin().await?;
        let price = check.price.as_ref();
        let id = sqlx::query(
            "INSERT INTO price_checks (game, league, checked_at, name, base,
                                       price_amount, price_currency, price_estimated, item)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&check.game)
        .bind(&check.league)
        .bind(check.at)
        .bind(&check.name)
        .bind(&check.base)
        .bind(price.map(|price| price.amount))
        .bind(price.map(|price| &price.currency))
        .bind(price.map(|price| price.estimated))
        .bind(&check.item)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
        drop_repeats(&mut tx, id).await?;
        // By id, so that a clock set back does not delete the newest check
        sqlx::query(
            "DELETE FROM price_checks
             WHERE game = ?1 AND id <= (SELECT id FROM price_checks WHERE game = ?1
                                        ORDER BY id DESC LIMIT 1 OFFSET ?2)",
        )
        .bind(&check.game)
        .bind(keep)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(id)
    }

    /// Replace the price of a check with one shown `at` this time; returns
    /// whether the check is still there
    ///
    /// Older checks of the same item go, as in [`Self::add`].
    ///
    /// # Errors
    /// Returns database errors; nothing changes then.
    pub async fn set_price(&self, id: i64, price: &PriceRecord, at: i64) -> Result<bool, Error> {
        let mut tx = self.0.begin().await?;
        let updated = sqlx::query(
            "UPDATE price_checks
             SET checked_at = ?, price_amount = ?, price_currency = ?, price_estimated = ?
             WHERE id = ?",
        )
        .bind(at)
        .bind(price.amount)
        .bind(&price.currency)
        .bind(price.estimated)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        drop_repeats(&mut tx, id).await?;
        tx.commit().await?;
        Ok(updated.rows_affected() > 0)
    }

    /// The checks of `game`, newest first
    ///
    /// A row that does not decode is an error of its own, so a damaged one
    /// hides no other.
    ///
    /// # Errors
    /// Returns database errors.
    pub async fn list(&self, game: &str) -> Result<Vec<Result<CheckSummary, Error>>, Error> {
        let rows = sqlx::query(
            "SELECT id, league, checked_at, name, base,
                    price_amount, price_currency, price_estimated,
                    CAST(strftime('%s', checked_at, 'unixepoch', 'localtime') AS INTEGER)
                        - checked_at AS utc_offset
             FROM price_checks WHERE game = ?
             ORDER BY checked_at DESC, id DESC",
        )
        .bind(game)
        .fetch_all(&self.0)
        .await?;
        Ok(rows.iter().map(summary).collect())
    }

    /// One check with its item text; `None` once it is deleted
    ///
    /// # Errors
    /// Returns decoding or database errors.
    pub async fn get(&self, id: i64) -> Result<Option<CheckRecord>, Error> {
        let row = sqlx::query("SELECT * FROM price_checks WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.0)
            .await?;
        row.as_ref().map(record).transpose()
    }

    /// Seconds to add to the Unix time `at` for the local wall clock then
    ///
    /// SQLite asks the operating system for the time zone.
    ///
    /// # Errors
    /// Returns database errors, also for times it has no date for.
    pub async fn utc_offset(&self, at: i64) -> Result<i64, Error> {
        Ok(sqlx::query_scalar(
            "SELECT CAST(strftime('%s', ?1, 'unixepoch', 'localtime') AS INTEGER) - ?1",
        )
        .bind(at)
        .fetch_one(&self.0)
        .await?)
    }
}

/// Delete the other checks of the item of `id` that it makes needless
async fn drop_repeats(connection: &mut SqliteConnection, id: i64) -> Result<(), Error> {
    sqlx::query(
        "DELETE FROM price_checks
         WHERE id IN (
             SELECT old.id FROM price_checks AS old
             JOIN price_checks AS new ON new.id = ?
             WHERE old.id <> new.id AND old.game = new.game AND old.league = new.league
               AND old.item = new.item
               AND (new.price_amount IS NOT NULL OR old.price_amount IS NULL)
         )",
    )
    .bind(id)
    .execute(connection)
    .await?;
    Ok(())
}

fn summary(row: &SqliteRow) -> Result<CheckSummary, Error> {
    Ok(CheckSummary {
        id: row.try_get("id")?,
        league: row.try_get("league")?,
        at: row.try_get("checked_at")?,
        utc_offset: row.try_get("utc_offset")?,
        name: row.try_get("name")?,
        base: row.try_get("base")?,
        price: price(row)?,
    })
}

fn record(row: &SqliteRow) -> Result<CheckRecord, Error> {
    Ok(CheckRecord {
        game: row.try_get("game")?,
        league: row.try_get("league")?,
        at: row.try_get("checked_at")?,
        name: row.try_get("name")?,
        base: row.try_get("base")?,
        price: price(row)?,
        item: row.try_get("item")?,
    })
}

/// The price of a row; one that misses a part is no price
fn price(row: &SqliteRow) -> Result<Option<PriceRecord>, Error> {
    let amount: Option<f64> = row.try_get("price_amount")?;
    let currency: Option<String> = row.try_get("price_currency")?;
    let estimated: Option<bool> = row.try_get("price_estimated")?;
    Ok(amount
        .zip(currency)
        .zip(estimated)
        .map(|((amount, currency), estimated)| PriceRecord {
            amount,
            currency,
            estimated,
        }))
}
