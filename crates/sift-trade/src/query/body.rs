//! The JSON body of a trade search
//!
//! Filter groups and keys follow the trade sites' `data/filters` lists: the
//! `PoE2` list from the R7 snapshot (2026-12-21) and the `PoE1` request
//! shape Awakened `PoE` Trade sends. Keys differ between the games, such as
//! `ilvl` under `misc_filters` on `PoE1` and under `type_filters` on `PoE2`.

use std::str::FromStr;

use serde_json::{Map, Number, Value, json};
use sift_game::Game;

use crate::{
    error::QueryError,
    query::{ItemFilter, Range, StatFilter, TradeQuery},
};

/// What a filter sends: an option or a range
enum Sent {
    Option(&'static str),
    Range(Range),
}

impl ItemFilter {
    /// Name for error messages
    const fn label(self) -> &'static str {
        match self {
            Self::Category(_) => "category",
            Self::Rarity(_) => "rarity",
            Self::ItemLevel(_) => "item level",
            Self::Quality(_) => "quality",
            Self::GemLevel(_) => "gem level",
            Self::MapTier(_) => "map tier",
            Self::Links(_) => "links",
            Self::Sockets(_) => "sockets",
            Self::Corrupted(_) => "corrupted",
            Self::TwiceCorrupted(_) => "twice corrupted",
            Self::Mirrored(_) => "mirrored",
            Self::Identified(_) => "identified",
            Self::Fractured(_) => "fractured",
            Self::Sanctified(_) => "sanctified",
        }
    }

    /// Filter group, key and value on `game`'s trade site
    fn place(self, game: Game) -> Result<(&'static str, &'static str, Sent), QueryError> {
        const TYPE: &str = "type_filters";
        const MISC: &str = "misc_filters";
        let flag = |on: bool| Sent::Option(if on { "true" } else { "false" });
        let poe2 = game == Game::Poe2;
        // Item level and quality moved to the type filters on PoE2
        let typed = if poe2 { TYPE } else { MISC };
        Ok(match self {
            Self::Category(id) => (TYPE, "category", Sent::Option(id)),
            Self::Rarity(rarity) => (TYPE, "rarity", Sent::Option(rarity.id())),
            Self::ItemLevel(range) => (typed, "ilvl", Sent::Range(range)),
            Self::Quality(range) => (typed, "quality", Sent::Range(range)),
            Self::GemLevel(range) => (MISC, "gem_level", Sent::Range(range)),
            Self::MapTier(range) => ("map_filters", "map_tier", Sent::Range(range)),
            Self::Links(range) if !poe2 => ("socket_filters", "links", Sent::Range(range)),
            Self::Sockets(range) if poe2 => {
                ("equipment_filters", "rune_sockets", Sent::Range(range))
            }
            Self::Sockets(range) => ("socket_filters", "sockets", Sent::Range(range)),
            Self::Corrupted(on) => (MISC, "corrupted", flag(on)),
            Self::TwiceCorrupted(on) => (MISC, "twice_corrupted", flag(on)),
            Self::Mirrored(on) => (MISC, "mirrored", flag(on)),
            Self::Identified(on) => (MISC, "identified", flag(on)),
            Self::Fractured(on) => (MISC, "fractured_item", flag(on)),
            Self::Sanctified(on) if poe2 => (MISC, "sanctified", flag(on)),
            Self::Links(_) | Self::Sanctified(_) => {
                return Err(QueryError::Unsupported {
                    filter: self.label(),
                    game,
                });
            }
        })
    }
}

impl TradeQuery {
    /// Check every enabled and disabled part against what the API accepts
    ///
    /// # Errors
    ///
    /// Returns the first [`QueryError`] found.
    pub fn validate(&self) -> Result<(), QueryError> {
        for filter in &self.filters {
            let filter = filter.value;
            if let (_, _, Sent::Range(range)) = filter.place(self.game)? {
                check_range(filter.label(), range)?;
            }
        }
        self.stats
            .iter()
            .try_for_each(|stat| check_range(&stat.trade_id, stat.range))
    }

    /// The JSON body of `POST .../search/{league}`
    ///
    /// Disabled stat filters are sent with `"disabled": true`, as the trade
    /// site does; other disabled parts are left out. Keys are sorted, so
    /// equal queries render identical bodies.
    ///
    /// # Errors
    ///
    /// Returns a [`QueryError`] when [`Self::validate`] fails.
    pub fn to_body(&self) -> Result<String, QueryError> {
        self.validate()?;
        let mut query = Map::new();
        query.insert("status".into(), json!({ "option": self.status.id() }));
        if let Some(name) = self.name.as_ref().filter(|name| name.enabled) {
            query.insert("name".into(), Value::String(name.value.clone()));
        }
        if let Some(base) = self.base_type.as_ref().filter(|base| base.enabled) {
            query.insert("type".into(), Value::String(base.value.clone()));
        }
        let stats: Vec<Value> = self.stats.iter().map(stat_json).collect();
        query.insert("stats".into(), json!([{ "type": "and", "filters": stats }]));
        query.insert("filters".into(), Value::Object(self.filter_groups()?));
        Ok(json!({ "query": query, "sort": { "price": "asc" } }).to_string())
    }

    fn filter_groups(&self) -> Result<Map<String, Value>, QueryError> {
        let mut groups = Map::new();
        for filter in self.filters.iter().filter(|filter| filter.enabled) {
            let (group, key, sent) = filter.value.place(self.game)?;
            let value = match sent {
                Sent::Option(option) => json!({ "option": option }),
                Sent::Range(range) => range_json(range),
            };
            let entry = groups
                .entry(group)
                .or_insert_with(|| json!({ "filters": {} }));
            if let Some(filters) = entry.get_mut("filters").and_then(Value::as_object_mut) {
                filters.insert(key.into(), value);
            }
        }
        Ok(groups)
    }
}

fn check_range(what: &str, range: Range) -> Result<(), QueryError> {
    let bounds = [range.min, range.max];
    if bounds.iter().flatten().any(|bound| !bound.is_finite()) {
        return Err(QueryError::NonFinite {
            what: what.to_owned(),
        });
    }
    match (range.min, range.max) {
        (Some(min), Some(max)) if min > max => Err(QueryError::InvertedRange {
            what: what.to_owned(),
            min,
            max,
        }),
        _ => Ok(()),
    }
}

fn stat_json(stat: &StatFilter) -> Value {
    let mut filter = Map::new();
    filter.insert("id".into(), Value::String(stat.trade_id.clone()));
    if !stat.range.is_open() {
        filter.insert("value".into(), range_json(stat.range));
    }
    filter.insert("disabled".into(), Value::Bool(!stat.enabled));
    Value::Object(filter)
}

fn range_json(range: Range) -> Value {
    let mut bounds = Map::new();
    for (key, bound) in [("min", range.min), ("max", range.max)] {
        if let Some(number) = bound.and_then(number) {
            bounds.insert(key.into(), Value::Number(number));
        }
    }
    Value::Object(bounds)
}

/// A JSON number that prints whole values without a fraction, as the trade
/// site writes them
fn number(value: f64) -> Option<Number> {
    Number::from_str(&value.to_string()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::{RarityFilter, Toggle};

    #[test]
    fn numbers_print_like_the_trade_site() {
        assert_eq!(number(37.0).map(|n| n.to_string()), Some("37".into()));
        assert_eq!(number(6.83).map(|n| n.to_string()), Some("6.83".into()));
        assert_eq!(number(-14.0).map(|n| n.to_string()), Some("-14".into()));
        assert_eq!(number(f64::NAN), None);
    }

    #[test]
    fn filters_land_in_each_games_groups() {
        let mut query = TradeQuery::new(Game::Poe2);
        query.filters = vec![
            Toggle::on(ItemFilter::ItemLevel(Range::at_least(80.0))),
            Toggle::on(ItemFilter::Rarity(RarityFilter::NonUnique)),
            Toggle::off(ItemFilter::Corrupted(false)),
        ];
        let body = query.to_body().unwrap();
        assert!(body.contains(
            r#""type_filters":{"filters":{"ilvl":{"min":80},"rarity":{"option":"nonunique"}}}"#
        ));
        assert!(!body.contains("corrupted"));
        query.game = Game::Poe1;
        assert!(
            query
                .to_body()
                .unwrap()
                .contains(r#""misc_filters":{"filters":{"ilvl""#)
        );
    }

    #[test]
    fn invalid_parts_are_rejected_before_sending() {
        let mut query = TradeQuery::new(Game::Poe2);
        query.filters = vec![Toggle::off(ItemFilter::Links(Range::at_least(6.0)))];
        assert!(matches!(
            query.to_body(),
            Err(QueryError::Unsupported {
                filter: "links",
                ..
            })
        ));
        query.filters = vec![Toggle::on(ItemFilter::ItemLevel(Range {
            min: Some(5.0),
            max: Some(1.0),
        }))];
        assert!(matches!(
            query.to_body(),
            Err(QueryError::InvertedRange { .. })
        ));
        query.filters = vec![Toggle::on(ItemFilter::GemLevel(Range::at_least(
            f64::INFINITY,
        )))];
        assert!(matches!(query.to_body(), Err(QueryError::NonFinite { .. })));
    }
}
