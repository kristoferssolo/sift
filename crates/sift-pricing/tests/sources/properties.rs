//! No input makes a parser panic
use proptest::prelude::*;
use sift_game::{Game, LeagueId};
use sift_pricing::{
    CHAOS_ORB, CurrencyName, Digest, ExchangeCategory, Feed, ItemNames, NinjaFeed, parse_leagues,
};

/// JSON-like text that reaches deeper into the parsers than random bytes
fn json_like() -> impl Strategy<Value = String> {
    let leaf = prop_oneof![
        Just("null".to_owned()),
        any::<f64>().prop_map(|value| value.to_string()),
        any::<i64>().prop_map(|value| value.to_string()),
        "[a-z ]{0,8}".prop_map(|text| format!("{text:?}")),
    ];
    leaf.prop_recursive(4, 32, 6, |inner| {
        let key = prop_oneof![
            Just("currencyOverviews"),
            Just("itemOverviews"),
            Just("type"),
            Just("lines"),
            Just("name"),
            Just("chaos"),
            Just("graph"),
            Just("core"),
            Just("items"),
            Just("id"),
            Just("rates"),
            Just("primary"),
            Just("primaryValue"),
            Just("markets"),
            Just("next_change_id"),
            Just("market_pair"),
            Just("volume_traded"),
            Just("result"),
            Just("realm"),
        ];
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4)
                .prop_map(|items| format!("[{}]", items.join(","))),
            prop::collection::vec((key, inner), 0..5).prop_map(|fields| {
                let fields: Vec<String> = fields
                    .iter()
                    .map(|(key, value)| format!("{key:?}:{value}"))
                    .collect();
                format!("{{{}}}", fields.join(","))
            }),
        ]
    })
}

fn parse_everything(body: &[u8]) {
    let league = LeagueId("Covens".to_owned());
    let _ = NinjaFeed::Poe1 {
        league: league.clone(),
    }
    .parse(body);
    for category in ExchangeCategory::ALL {
        let _ = NinjaFeed::Poe2 {
            league: league.clone(),
            category,
        }
        .parse(body);
    }
    for game in [Game::Poe1, Game::Poe2] {
        let _ = parse_leagues(game, body);
    }
    if let Ok(digest) = Digest::parse(body) {
        let names: ItemNames = [("a", CHAOS_ORB), ("b", "Divine Orb")]
            .into_iter()
            .collect();
        let _ = digest.rates(&league, &CurrencyName::from(CHAOS_ORB), &names);
    }
}

proptest! {
    #[test]
    fn arbitrary_bytes_never_panic(body in prop::collection::vec(any::<u8>(), 0..512)) {
        parse_everything(&body);
    }

    #[test]
    fn arbitrary_json_never_panics(body in json_like()) {
        parse_everything(body.as_bytes());
    }
}
