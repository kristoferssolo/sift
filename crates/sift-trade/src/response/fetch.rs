//! `GET .../fetch/{ids}` responses
//!
//! The shapes follow the fetch responses Exiled Exchange 2 and Awakened
//! `PoE` Trade read. Listings fail one at a time: an entry of another shape
//! lands in [`FetchResult::invalid`] and the rest still parse, because GGG
//! changes item JSON between leagues.

use serde::Deserialize;
use serde_json::Value;
use sift_item::Rarity;
use thiserror::Error;

use crate::{
    error::ResponseError,
    response::{ListingId, check, time::ListedAt},
};

/// One fetch's listings, in the order the request named them
#[derive(Debug, Default)]
pub struct FetchResult {
    pub listings: Vec<Listing>,
    /// Entries the API returned as `null` or marked gone: sold or delisted
    /// since the search
    pub gone: usize,
    pub invalid: Vec<ListingError>,
}

/// A listing entry that could not be read
#[derive(Debug, Error)]
pub enum ListingError {
    #[error("listing entry has an unexpected shape")]
    Shape(#[from] serde_json::Error),
    #[error("listing id {0:?} is not alphanumeric")]
    Id(String),
    #[error("listing {id} has an unreadable time {text:?}")]
    Time { id: String, text: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Listing {
    pub id: ListingId,
    /// Missing for unpriced listings
    pub price: Option<Price>,
    pub seller: Seller,
    pub listed: ListedAt,
    /// Bought at once from the seller's merchant tab, without a whisper
    pub instant_buyout: bool,
    pub item: ItemSummary,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Price {
    pub amount: f64,
    /// Trade currency id, such as `chaos`, `divine` or `exalted`
    pub currency: String,
    pub kind: PriceKind,
}

/// The note prefix of a price
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub enum PriceKind {
    /// `~b/o`
    Buyout,
    /// `~price`
    Asking,
    Other(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Seller {
    /// Account name with its discriminator, such as `name#1234`
    pub account: String,
    /// Last character the account played, when the API names it
    pub character: Option<String>,
    pub presence: Presence,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Presence {
    Online,
    Afk,
    Offline,
}

/// What a listing's item is, enough to show it in a result row
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ItemSummary {
    /// Unique or rare name; `None` for items without one
    pub name: Option<String>,
    /// Full type line, with magic affixes
    pub type_line: String,
    pub base_type: Option<String>,
    pub rarity: Option<Rarity>,
    pub item_level: Option<u32>,
    pub identified: bool,
    pub corrupted: bool,
    pub stack_size: Option<u32>,
    /// Icon URL on GGG's CDN
    pub icon: Option<String>,
    pub note: Option<String>,
}

#[derive(Deserialize)]
struct RawFetch {
    result: Vec<Option<Value>>,
}

#[derive(Deserialize)]
struct RawEntry {
    id: String,
    listing: RawListing,
    item: RawItem,
    #[serde(default)]
    gone: bool,
}

#[derive(Deserialize)]
struct RawListing {
    indexed: String,
    price: Option<RawPrice>,
    account: RawAccount,
    fee: Option<Value>,
}

#[derive(Deserialize)]
struct RawPrice {
    #[serde(rename = "type", default)]
    kind: String,
    amount: f64,
    currency: String,
}

#[derive(Deserialize)]
struct RawAccount {
    name: String,
    #[serde(rename = "lastCharacterName")]
    last_character: Option<String>,
    online: Option<RawOnline>,
}

#[derive(Deserialize)]
struct RawOnline {
    status: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawItem {
    #[serde(default)]
    name: String,
    #[serde(default)]
    type_line: String,
    base_type: Option<String>,
    rarity: Option<String>,
    frame_type: Option<u32>,
    ilvl: Option<u32>,
    #[serde(default)]
    identified: bool,
    #[serde(default)]
    corrupted: bool,
    stack_size: Option<u32>,
    icon: Option<String>,
    note: Option<String>,
}

impl FetchResult {
    /// Parse a fetch response
    ///
    /// # Errors
    ///
    /// Returns a [`ResponseError`] for an error response or a body without
    /// a `result` list; single listings that fail go to
    /// [`FetchResult::invalid`] instead.
    pub fn parse(status: u16, body: &[u8]) -> Result<Self, ResponseError> {
        check(status, body)?;
        let raw: RawFetch = serde_json::from_slice(body)?;
        let mut result = Self::default();
        for entry in raw.result {
            let Some(entry) = entry else {
                result.gone = result.gone.saturating_add(1);
                continue;
            };
            match serde_json::from_value::<RawEntry>(entry)
                .map_err(ListingError::from)
                .and_then(Listing::from_raw)
            {
                Ok(None) => result.gone = result.gone.saturating_add(1),
                Ok(Some(listing)) => result.listings.push(listing),
                Err(error) => result.invalid.push(error),
            }
        }
        Ok(result)
    }
}

impl Listing {
    fn from_raw(raw: RawEntry) -> Result<Option<Self>, ListingError> {
        if raw.gone {
            return Ok(None);
        }
        let id = ListingId::new(&raw.id).map_err(|_| ListingError::Id(raw.id.clone()))?;
        let listing = raw.listing;
        let listed = ListedAt::parse(&listing.indexed).ok_or_else(|| ListingError::Time {
            id: raw.id.clone(),
            text: listing.indexed.clone(),
        })?;
        let presence = match listing.account.online {
            None => Presence::Offline,
            Some(RawOnline {
                status: Some(status),
            }) if status == "afk" => Presence::Afk,
            Some(_) => Presence::Online,
        };
        Ok(Some(Self {
            id,
            price: listing.price.map(|price| Price {
                amount: price.amount,
                currency: price.currency,
                kind: match price.kind.as_str() {
                    "~b/o" => PriceKind::Buyout,
                    "~price" => PriceKind::Asking,
                    _ => PriceKind::Other(price.kind),
                },
            }),
            seller: Seller {
                account: listing.account.name,
                character: listing.account.last_character,
                presence,
            },
            listed,
            instant_buyout: listing.fee.is_some_and(|fee| !fee.is_null()),
            item: ItemSummary::from(raw.item),
        }))
    }
}

impl From<RawItem> for ItemSummary {
    fn from(raw: RawItem) -> Self {
        let rarity = match (raw.rarity, raw.frame_type) {
            (Some(rarity), _) => Some(named_rarity(rarity)),
            (None, Some(frame)) => frame_rarity(frame),
            (None, None) => None,
        };
        Self {
            name: Some(raw.name).filter(|name| !name.is_empty()),
            type_line: raw.type_line,
            base_type: raw.base_type,
            rarity,
            item_level: raw.ilvl,
            identified: raw.identified,
            corrupted: raw.corrupted,
            stack_size: raw.stack_size,
            icon: raw.icon,
            note: raw.note,
        }
    }
}

/// `PoE2` items name their rarity
fn named_rarity(rarity: String) -> Rarity {
    match rarity.as_str() {
        "Normal" => Rarity::Normal,
        "Magic" => Rarity::Magic,
        "Rare" => Rarity::Rare,
        "Unique" => Rarity::Unique,
        _ => Rarity::Other(rarity),
    }
}

/// `PoE1` items give a frame type only
const fn frame_rarity(frame: u32) -> Option<Rarity> {
    Some(match frame {
        0 => Rarity::Normal,
        1 | 12 => Rarity::Magic,
        2 | 13 => Rarity::Rare,
        3 | 9 | 14 => Rarity::Unique,
        4 => Rarity::Gem,
        5 => Rarity::Currency,
        6 => Rarity::DivinationCard,
        7 => Rarity::Quest,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRY: &str = r#"{"id":"a1","listing":{"indexed":"2026-12-20T10:00:00Z",
        "price":{"type":"~price","amount":1.5,"currency":"divine"},
        "account":{"name":"seller#0001","lastCharacterName":"Someone","online":{"status":"afk"}}},
        "item":{"name":"","typeLine":"Chaos Orb","baseType":"Chaos Orb","frameType":5,"stackSize":3,"identified":true}}"#;

    #[test]
    fn listings_become_typed_values() {
        let body = format!(r#"{{"result":[{ENTRY},null]}}"#);
        let result = FetchResult::parse(200, body.as_bytes()).unwrap();
        assert_eq!(result.gone, 1);
        assert!(result.invalid.is_empty());
        let listing = &result.listings[0];
        assert_eq!(
            listing.price,
            Some(Price {
                amount: 1.5,
                currency: "divine".into(),
                kind: PriceKind::Asking
            })
        );
        assert_eq!(listing.seller.presence, Presence::Afk);
        assert_eq!(listing.seller.character.as_deref(), Some("Someone"));
        assert_eq!(listing.item.rarity, Some(Rarity::Currency));
        assert_eq!(listing.item.name, None);
        assert!(!listing.instant_buyout);
    }

    #[test]
    fn a_bad_listing_does_not_sink_the_rest() {
        let bad_time = ENTRY.replace("2026-12-20T10:00:00Z", "yesterday");
        let bad_shape = r#"{"id":"c3","listing":{}}"#;
        let body = format!(r#"{{"result":[{bad_time},{bad_shape},{ENTRY}]}}"#);
        let result = FetchResult::parse(200, body.as_bytes()).unwrap();
        assert_eq!(result.listings.len(), 1);
        assert!(matches!(result.invalid[0], ListingError::Time { .. }));
        assert!(matches!(result.invalid[1], ListingError::Shape(_)));
        assert!(matches!(
            FetchResult::parse(200, b"[]"),
            Err(ResponseError::Json(_))
        ));
    }
}
