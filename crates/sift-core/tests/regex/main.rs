//! The regex service against a temporary `state.db` and the bundled data
#![cfg(test)]

use std::{future::Future, path::Path, time::Duration};

use sift_core::{
    Command, CoreHandle, channels,
    regex::{
        Change, ChangeId, Mods, Outcome, Presets, QueryId, RegexService, RegexState, Request,
        SavedPreset, ToolId, ToolState, requests,
    },
    run,
};
use sift_game::Game;
use sift_regex::{EntryId, Mode, Preset, Property, Threshold, Tool};
use sift_store::State;
use tempfile::tempdir;
use tokio::{runtime::Builder, time::timeout};

const MAPS: ToolId = ToolId {
    game: Game::Poe1,
    tool: Tool::Maps,
};

fn block_on(future: impl Future<Output = ()>) {
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(future);
}

/// A core whose regex service keeps its presets in `dir`
async fn core(dir: &Path) -> (CoreHandle, State) {
    let store = State::open(dir).await.unwrap();
    let (handle, mut core) = channels(Game::Poe1);
    let (requests, inbox) = requests();
    core.services.regex = Some(requests);
    let service = RegexService::new(core.regex.clone(), store.clone());
    tokio::spawn(service.serve(inbox));
    tokio::spawn(run(core));
    (handle, store)
}

async fn send(core: &CoreHandle, request: Request) {
    core.commands.send(Command::Regex(request)).await.unwrap();
}

/// The first state that is `ready`
async fn wait(core: &mut CoreHandle, ready: impl Fn(&RegexState) -> bool) -> RegexState {
    let state = timeout(Duration::from_secs(20), core.regex.wait_for(ready)).await;
    state.expect("the service answers").unwrap().clone()
}

fn avoid(id: &str) -> sift_regex::Request {
    sift_regex::Request {
        unwanted: vec![EntryId::new(id)],
        ..Default::default()
    }
}

fn preset(name: &str) -> Preset {
    Preset {
        name: name.to_owned(),
        game: Game::Poe1,
        tool: Tool::Maps,
        request: sift_regex::Request {
            mode: Mode::All,
            thresholds: vec![Threshold {
                property: Property::PackSize,
                min: 25,
            }],
            ..avoid("no_such_mod")
        },
    }
}

/// Send a change and wait for its outcome
async fn change(core: &mut CoreHandle, id: u64, request: Request) -> (Outcome, Presets) {
    let id = ChangeId(id);
    send(core, request).await;
    let done = |state: &RegexState| {
        let last = state.presets(Game::Poe1)?.last?;
        (last.id == id).then_some(last)
    };
    let state = wait(core, |state| done(state).is_some()).await;
    let Change { outcome, .. } = done(&state).unwrap();
    (outcome, state.presets(Game::Poe1).unwrap().clone())
}

fn save(id: u64, preset: Preset, overwrite: bool) -> Request {
    Request::Save {
        id: ChangeId(id),
        preset,
        overwrite,
    }
}

#[test]
fn only_the_newest_of_several_selections_has_the_last_word() {
    block_on(async {
        let dir = tempdir().unwrap();
        let (mut core, _store) = core(dir.path()).await;
        assert_eq!(
            core.regex.borrow().tool(MAPS),
            None,
            "nothing loads unasked"
        );
        let ids = [
            "map_player_has_level_X_vulnerability",
            "map_monsters_life_+%",
            "map_ground_lightning",
        ];
        for (at, id) in (1..).zip(ids) {
            let request = Request::Search {
                of: MAPS,
                id: QueryId(at),
                request: avoid(id),
            };
            send(&core, request).await;
        }
        let answered = |state: &ToolState| state.answer.as_ref().map(|answer| answer.id);
        let state = wait(&mut core, |state| {
            state.tool(MAPS).and_then(answered) == Some(QueryId(3))
        })
        .await;
        let ToolState { mods, answer } = state.tool(MAPS).unwrap();
        let Mods::Ready(engine) = mods else {
            panic!("{mods:?}");
        };
        let expected = engine.engine().search(&avoid(ids[2]));
        assert_eq!(answer.as_ref().unwrap().result, expected);
    });
}

#[test]
fn a_burst_longer_than_every_queue_keeps_the_newest_selection() {
    block_on(async {
        let dir = tempdir().unwrap();
        let (mut core, _store) = core(dir.path()).await;
        let search = |id: u64| Request::Search {
            of: MAPS,
            id: QueryId(id),
            request: avoid("map_ground_lightning"),
        };
        // One arrives late, as a waiting send can
        for id in (1..=200).chain([150]) {
            send(&core, search(id)).await;
        }
        let newest = |state: &RegexState| {
            let answer = state.tool(MAPS)?.answer.as_ref()?;
            Some(answer.id)
        };
        wait(&mut core, |state| newest(state) == Some(QueryId(200))).await;
    });
}

#[test]
fn a_change_that_no_service_gets_fails_at_once() {
    block_on(async {
        let (mut handle, core) = channels(Game::Poe1);
        tokio::spawn(run(core));
        let (outcome, presets) = change(&mut handle, 1, save(1, preset("Juicy"), false)).await;
        assert_eq!((outcome, presets.saved), (Outcome::Failed, None));
        send(&handle, Request::Open(MAPS)).await;
        let failed = |state: &RegexState| {
            let mods = state.tool(MAPS).map(|state| &state.mods);
            mods == Some(&Mods::Failed)
        };
        wait(&mut handle, failed).await;
    });
}

#[test]
fn presets_survive_a_restart_with_everything_in_them() {
    block_on(async {
        let dir = tempdir().unwrap();
        let (mut handle, store) = core(dir.path()).await;
        let (outcome, _) = change(&mut handle, 1, save(1, preset("Juicy"), false)).await;
        assert_eq!(outcome, Outcome::Done);
        drop(handle);
        store.close().await.unwrap();

        let (mut handle, _store) = core(dir.path()).await;
        send(&handle, Request::Open(MAPS)).await;
        let state = wait(&mut handle, |state| state.presets(Game::Poe1).is_some()).await;
        let expected = SavedPreset {
            name: "Juicy".to_owned(),
            preset: Some(preset("Juicy")),
        };
        let presets = state.presets(Game::Poe1).unwrap();
        assert_eq!(presets.saved, Some(vec![expected]));
        assert_eq!(state.presets(Game::Poe2), None, "each game has its own");
    });
}

#[test]
fn a_preset_is_replaced_only_on_request_and_deleted_alone() {
    block_on(async {
        let dir = tempdir().unwrap();
        let (mut core, _store) = core(dir.path()).await;
        change(&mut core, 1, save(1, preset("b"), false)).await;
        change(&mut core, 2, save(2, preset("A"), false)).await;
        let changed = Preset {
            request: avoid("map_monsters_life_+%"),
            ..preset("b")
        };
        let (outcome, presets) = change(&mut core, 3, save(3, changed.clone(), false)).await;
        assert_eq!(outcome, Outcome::Taken);
        let stored = |presets: Presets| {
            let saved = presets.saved.unwrap().into_iter();
            saved.map(|saved| saved.preset.unwrap()).collect::<Vec<_>>()
        };
        assert_eq!(stored(presets), [preset("A"), preset("b")]);
        let (outcome, presets) = change(&mut core, 4, save(4, changed.clone(), true)).await;
        assert_eq!(outcome, Outcome::Done);
        assert_eq!(stored(presets), [preset("A"), changed.clone()]);
        let delete = Request::Delete {
            id: ChangeId(5),
            game: Game::Poe1,
            name: "A".to_owned(),
        };
        let (_, presets) = change(&mut core, 5, delete).await;
        assert_eq!(stored(presets), [changed]);
    });
}

#[test]
fn an_unreadable_preset_is_listed_and_kept() {
    block_on(async {
        let dir = tempdir().unwrap();
        let (mut core, store) = core(dir.path()).await;
        let key = "regex-preset/poe1/From later";
        store.put(key, &["a newer format"]).await.unwrap();
        let (_, presets) = change(&mut core, 1, save(1, preset("Mine"), false)).await;
        let names: Vec<_> = presets
            .saved
            .unwrap()
            .into_iter()
            .map(|saved| (saved.name, saved.preset.is_some()))
            .collect();
        assert_eq!(names, [("From later".into(), false), ("Mine".into(), true)]);
        let kept = store.get::<Vec<String>>(key).await.unwrap();
        assert_eq!(kept, Some(vec!["a newer format".to_owned()]));
    });
}

#[test]
fn a_store_that_fails_loses_no_known_preset() {
    block_on(async {
        let dir = tempdir().unwrap();
        let (mut core, store) = core(dir.path()).await;
        change(&mut core, 1, save(1, preset("Mine"), false)).await;
        store.close().await.unwrap();
        let (outcome, presets) = change(&mut core, 2, save(2, preset("Other"), false)).await;
        assert_eq!(outcome, Outcome::Failed);
        assert_eq!(presets.saved.map(|saved| saved.len()), Some(1));
    });
}
