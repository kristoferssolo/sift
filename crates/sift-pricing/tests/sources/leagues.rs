//! League lists in the trade site's documented shape, selection and rollover
use sift_game::{Game, LeagueId};
use sift_pricing::{
    Feed, LeagueChoice, LeagueKind, LeagueSelection, LeaguesFeed, Lifespan, Rollover, Rules,
    parse_leagues, resolve,
};

use crate::fixture;

fn ids(leagues: &[sift_pricing::League]) -> Vec<&str> {
    leagues.iter().map(|league| league.id.0.as_str()).collect()
}

fn fixed(id: &str) -> LeagueChoice {
    LeagueChoice::Fixed(LeagueId(id.to_owned()))
}

#[test]
fn each_game_keeps_its_pc_realm() {
    let poe1 = LeaguesFeed::new(Game::Poe1)
        .parse(&fixture("leagues-poe1.json"))
        .unwrap();
    assert_eq!(
        ids(&poe1),
        [
            "Covens",
            "Hardcore Covens",
            "Standard",
            "Hardcore",
            "Ruthless Covens",
            "Ruthless"
        ]
    );
    let poe2 = LeaguesFeed::new(Game::Poe2)
        .parse(&fixture("leagues-poe2.json"))
        .unwrap();
    assert_eq!(
        ids(&poe2),
        [
            "Conquerors of Wraeclast",
            "HC Conquerors of Wraeclast",
            "Standard",
            "Hardcore"
        ]
    );
    let hc = poe2.get(1).unwrap();
    assert_eq!(hc.text, "Hardcore Conquerors of Wraeclast");
    assert!(hc.kind.rules.hardcore && hc.kind.is_challenge());
    assert_eq!(
        LeaguesFeed::new(Game::Poe2).url(),
        "https://www.pathofexile.com/api/trade2/data/leagues"
    );
}

#[test]
fn league_ids_classify_rules_and_lifespan() {
    let kind = |rules: Rules, lifespan| LeagueKind { rules, lifespan };
    let rules = |hardcore, ruthless, solo| Rules {
        hardcore,
        ruthless,
        solo,
    };
    for (id, expected) in [
        (
            "Standard",
            kind(rules(false, false, false), Lifespan::Permanent),
        ),
        (
            "Hardcore",
            kind(rules(true, false, false), Lifespan::Permanent),
        ),
        (
            "SSF Hardcore",
            kind(rules(true, false, true), Lifespan::Permanent),
        ),
        (
            "Ruthless",
            kind(rules(false, true, false), Lifespan::Permanent),
        ),
        (
            "Covens",
            kind(rules(false, false, false), Lifespan::Challenge),
        ),
        (
            "HC SSF Covens",
            kind(rules(true, false, true), Lifespan::Challenge),
        ),
        (
            "Hardcore Ruthless Covens",
            kind(rules(true, true, false), Lifespan::Challenge),
        ),
        (
            "My League (PL12345)",
            kind(rules(false, false, false), Lifespan::Private),
        ),
        (
            "Standard (PL7)",
            kind(rules(false, false, false), Lifespan::Private),
        ),
        (
            "Odd (PLx)",
            kind(rules(false, false, false), Lifespan::Challenge),
        ),
    ] {
        assert_eq!(LeagueKind::of(id), expected, "{id}");
    }
}

#[test]
fn choices_resolve_to_current_or_fixed_leagues() {
    let leagues = parse_leagues(Game::Poe1, &fixture("leagues-poe1.json")).unwrap();
    let id = |choice: &LeagueChoice| resolve(choice, &leagues).map(|league| league.id.0.as_str());
    assert_eq!(id(&LeagueChoice::default()), Some("Covens"));
    assert_eq!(
        id(&LeagueChoice::Current { hardcore: true }),
        Some("Hardcore Covens")
    );
    assert_eq!(id(&fixed("Standard")), Some("Standard"));
    assert_eq!(id(&fixed("Ruthless Covens")), Some("Ruthless Covens"));
    assert_eq!(resolve(&LeagueChoice::default(), &[]), None);
}

#[test]
fn ended_leagues_roll_over_to_their_permanent_counterpart() {
    let during = parse_leagues(Game::Poe1, &fixture("leagues-poe1.json")).unwrap();
    let after = parse_leagues(Game::Poe1, &fixture("leagues-poe1-after-covens.json")).unwrap();
    let next = parse_leagues(Game::Poe1, &fixture("leagues-poe1-next.json")).unwrap();

    let mut current = LeagueSelection::default();
    let mut hardcore = LeagueSelection::new(fixed("Hardcore Covens"));
    let mut ruthless = LeagueSelection::new(fixed("Ruthless Covens"));
    for selection in [&mut current, &mut hardcore, &mut ruthless] {
        assert_eq!(selection.resolve(&during).unwrap().rollover, None);
    }

    let resolved = hardcore.resolve(&after).unwrap();
    assert_eq!(resolved.league.id.0, "Hardcore");
    assert_eq!(
        resolved.rollover,
        Some(Rollover {
            from: LeagueId("Hardcore Covens".to_owned()),
            to: LeagueId("Hardcore".to_owned()),
        })
    );
    assert_eq!(ruthless.resolve(&after).unwrap().league.id.0, "Ruthless");
    assert_eq!(current.resolve(&after).unwrap().league.id.0, "Standard");

    // The current choice follows the next league; a fixed one stays put
    let launched = current.resolve(&next).unwrap();
    assert_eq!(launched.league.id.0, "Synthetic");
    assert_eq!(
        launched.rollover.map(|rollover| rollover.from.0),
        Some("Standard".to_owned())
    );
    let stays = hardcore.resolve(&next).unwrap();
    assert_eq!(
        (stays.league.id.0.as_str(), stays.rollover),
        ("Hardcore", None)
    );
    // Without its own permanent counterpart, the closest rules win
    let mut solo = LeagueSelection::new(fixed("SSF Ruthless Covens"));
    assert_eq!(solo.resolve(&after).unwrap().league.id.0, "Ruthless");
}

#[test]
fn selections_round_trip_through_settings() {
    for selection in [
        LeagueSelection::default(),
        LeagueSelection {
            choice: fixed("Hardcore Covens"),
            last: Some("Hardcore Covens".to_owned()),
        },
    ] {
        let json = serde_json::to_string(&selection).unwrap();
        assert_eq!(
            serde_json::from_str::<LeagueSelection>(&json).unwrap(),
            selection
        );
    }
    assert_eq!(
        serde_json::to_string(&LeagueChoice::default()).unwrap(),
        r#"{"current":{"hardcore":false}}"#
    );
}
