//! Every search checked against every modifier of both games

mod items;

use std::sync::LazyLock;

use proptest::{collection::vec, prelude::*, sample::Index};
use sift_regex::{EntryId, Error, Mode, Outcome, Request, TooLong};

use crate::{
    cases::game::{Item, Search},
    cases::pool::items::{Fixture, Look, POOLS, Rolled, full_search, wanted},
};

static FIXTURES: LazyLock<Vec<Fixture>> = LazyLock::new(|| {
    POOLS
        .iter()
        .map(|(game, tool)| Fixture::new(*game, *tool))
        .collect()
});

const PLAIN: Look = Look {
    number: 12,
    rewards: true,
    magic: true,
    base: 0,
    wording: 0,
};

/// Modifiers and the item that shows them
type Checked = (Vec<Rolled>, Item);

/// Each modifier of the pool alone on an item
fn singles(fixture: &Fixture, look: Look) -> Vec<Checked> {
    fixture
        .mods()
        .iter()
        .map(|modifier| {
            let mods = vec![fixture.roll(modifier, look)];
            let item = Item::new(&fixture.render(&mods, look));
            (mods, item)
        })
        .collect()
}

fn check(fixture: &Fixture, request: &Request, search: &str, items: &[Checked]) {
    let parsed = Search::parse(search);
    for (mods, item) in items {
        assert_eq!(
            parsed.matches(item),
            wanted(&fixture.engine, request, mods),
            "{search}\n{request:?}\n{mods:?}"
        );
    }
}

/// Search for and against every entry of a pool, on items with every
/// modifier of the pool
fn check_entries(pool: usize) {
    let fixture = &FIXTURES[pool];
    let items: Vec<Checked> = [0, 1]
        .into_iter()
        .flat_map(|wording| singles(fixture, Look { wording, ..PLAIN }))
        .collect();
    for entry in fixture.engine.entries() {
        let ids = vec![entry.id().clone()];
        let requests = [
            Request {
                wanted: ids.clone(),
                ..Request::default()
            },
            Request {
                unwanted: ids,
                ..Request::default()
            },
        ];
        for request in requests {
            let answer = fixture.engine.search(&request).unwrap();
            let Outcome::Fits(search) = answer.outcome else {
                panic!("{entry:?}: {answer:?}");
            };
            check(fixture, &request, search.as_str(), &items);
        }
    }
}

#[test]
fn every_poe1_map_entry_is_told_apart_from_the_whole_pool() {
    check_entries(0);
}

#[test]
fn every_poe1_flask_entry_is_told_apart_from_the_whole_pool() {
    check_entries(1);
}

#[test]
fn every_poe2_waystone_entry_is_told_apart_from_the_whole_pool() {
    check_entries(2);
}

#[test]
fn every_poe2_flask_entry_is_told_apart_from_the_whole_pool() {
    check_entries(3);
}

#[test]
fn entry_ids_are_unique_and_name_their_entry() {
    for fixture in FIXTURES.iter() {
        assert!(fixture.engine.entries().len() > 15);
        for entry in fixture.engine.entries() {
            assert_eq!(fixture.engine.entry(entry.id()), Some(entry));
            assert_ne!(entry.lines().len(), 0);
        }
    }
}

#[derive(Debug, Clone)]
struct Choice {
    pool: usize,
    mode: Mode,
    wanted: Vec<Index>,
    unwanted: Vec<Index>,
    items: Vec<Vec<Index>>,
    look: Look,
}

fn choice(most: usize) -> impl Strategy<Value = Choice> {
    let look = (0_u16..1000, any::<[bool; 2]>(), 0_usize..500, 0_usize..2).prop_map(
        |(number, [rewards, magic], base, wording)| Look {
            number,
            rewards,
            magic,
            base,
            wording,
        },
    );
    (
        0..POOLS.len(),
        prop_oneof![Just(Mode::Any), Just(Mode::All)],
        vec(any::<Index>(), 0..most),
        vec(any::<Index>(), 0..most),
        vec(vec(any::<Index>(), 0..7), 40),
        look,
    )
        .prop_map(|(pool, mode, wanted, unwanted, items, look)| Choice {
            pool,
            mode,
            wanted,
            unwanted,
            items,
            look,
        })
}

fn request(fixture: &Fixture, choice: &Choice) -> Request {
    let ids = |indices: &[Index]| -> Vec<EntryId> {
        indices
            .iter()
            .map(|index| index.get(fixture.engine.entries()).id().clone())
            .collect()
    };
    Request {
        mode: choice.mode,
        wanted: ids(&choice.wanted),
        unwanted: ids(&choice.unwanted),
        ..Request::default()
    }
}

/// Without phrases and thresholds, dropping modifiers always helps
fn check_reduced(fixture: &Fixture, request: &Request, long: &TooLong, items: &[Checked]) {
    let reduced = long.reduced.as_ref().expect("a way to shorten the search");
    assert!(reduced.search.length() <= long.limit);
    assert_ne!(reduced.drop.len(), 0);
    let mut less = request.clone();
    less.wanted.retain(|id| !reduced.drop.contains(id));
    less.unwanted.retain(|id| !reduced.drop.contains(id));
    assert_eq!(request.wanted.is_empty(), less.wanted.is_empty());
    assert!(!less.wanted.is_empty() || !less.unwanted.is_empty());
    check(fixture, &less, reduced.search.as_str(), items);
}

#[test]
fn excluding_too_much_suggests_what_to_drop() {
    let fixture = &FIXTURES[0];
    // Neighbours stay allowed, so few fragments cover several entries
    let every_second = fixture.engine.entries().iter().step_by(2);
    let request = Request {
        unwanted: every_second.map(|entry| entry.id().clone()).collect(),
        ..Request::default()
    };
    let answer = fixture.engine.search(&request).unwrap();
    let Outcome::TooLong(long) = &answer.outcome else {
        panic!("{answer:?}");
    };
    check_reduced(fixture, &request, long, &singles(fixture, PLAIN));
}

fn check_choice(choice: &Choice) {
    let fixture = &FIXTURES[choice.pool];
    let mut request = request(fixture, choice);
    // Wanting what is also avoided is an error, so leave those out
    let answer = loop {
        match fixture.engine.search(&request) {
            Ok(answer) => break answer,
            Err(Error::Conflict(id)) => {
                let before = request.wanted.len();
                request.wanted.retain(|wanted| *wanted != id);
                assert!(request.wanted.len() < before, "{id} was not wanted");
            }
            Err(error) => panic!("{error}: {request:?}"),
        }
    };
    assert_eq!(answer.missing, []);
    let mixed: Vec<Checked> = choice
        .items
        .iter()
        .map(|mods| {
            let mods: Vec<Rolled> = mods
                .iter()
                .map(|index| fixture.roll(index.get(fixture.mods()), choice.look))
                .collect();
            let item = Item::new(&fixture.render(&mods, choice.look));
            (mods, item)
        })
        .collect();
    let mut items = singles(fixture, choice.look);
    items.extend(mixed);
    if let Some(search) = full_search(&answer.outcome) {
        check(fixture, &request, search, &items);
    }
    let Outcome::TooLong(long) = &answer.outcome else {
        return;
    };
    assert!(long.search.length() > long.limit);
    check_reduced(fixture, &request, long, &items);
    if let Some(split) = &long.split {
        assert!(split.iter().all(|search| search.length() <= long.limit));
        let parts: Vec<Search> = split.iter().map(|s| Search::parse(s.as_str())).collect();
        for (mods, item) in &items {
            let found = parts.iter().any(|search| search.matches(item));
            assert_eq!(found, wanted(&fixture.engine, &request, mods), "{mods:?}");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(192))]

    #[test]
    fn small_selections_match_exactly(choice in choice(6)) {
        check_choice(&choice);
    }

    #[test]
    fn large_selections_match_exactly_or_say_how_to_fit(choice in choice(60)) {
        check_choice(&choice);
    }
}
