//! Filter requests on their way to a service that does not keep up

use std::time::Duration;

use sift_core::{
    Command, channels,
    filter_editor::{FilterAction, FilterRequest, Inbox, requests},
};
use sift_filter::{BlockId, Document, Edit, FontSize, Setting, Visibility};
use sift_game::Game;
use tokio::{
    runtime::Builder,
    time::{sleep, timeout},
};

const GAME: Game = Game::Poe1;

const fn request(action: FilterAction) -> FilterRequest {
    FilterRequest { game: GAME, action }
}

fn block() -> BlockId {
    let document = Document::parse("Show\n", GAME);
    document.blocks().next().unwrap().id()
}

/// A value of the drag numbered `drag`
fn slide(block: BlockId, size: u8, drag: u32) -> FilterRequest {
    let setting = Setting::FontSize(FontSize::new(size).unwrap());
    request(FilterAction::Edit {
        edit: Edit::Set { block, setting },
        drag: Some(drag),
    })
}

fn show_or_hide(block: BlockId, to: Visibility) -> FilterRequest {
    let edit = Edit::Visibility { block, to };
    request(FilterAction::Edit { edit, drag: None })
}

/// Everything in `inbox` once its senders are gone
async fn rest(mut inbox: Inbox) -> Vec<FilterRequest> {
    let mut requests = Vec::new();
    while let Some(request) = inbox.recv().await {
        requests.push(request);
    }
    requests
}

fn run(test: impl Future<Output = ()>) {
    let runtime = Builder::new_current_thread().enable_time().build();
    runtime.unwrap().block_on(test);
}

#[test]
fn a_drag_takes_one_place_and_a_save_stays_behind_it() {
    run(async {
        let (sender, inbox) = requests();
        let block = block();
        for size in (18..=45).cycle().take(28 * 100) {
            sender.push(slide(block, size, 1)).unwrap();
        }
        sender.push(request(FilterAction::Save)).unwrap();
        sender.push(slide(block, 20, 2)).unwrap();
        sender.push(slide(block, 30, 3)).unwrap();
        drop(sender);
        let expected = [
            slide(block, 45, 1),
            request(FilterAction::Save),
            slide(block, 20, 2),
            slide(block, 30, 3),
        ];
        assert_eq!(rest(inbox).await, expected);
    });
}

#[test]
fn a_stalled_editor_misses_nothing_and_holds_up_nobody_else() {
    run(async {
        let (mut core, mut channels) = channels(GAME);
        // Nobody reads the inbox until the end
        let (service, inbox) = requests();
        channels.services.filter = Some(service);
        let running = tokio::spawn(sift_core::run(channels));
        let block = block();
        let mut expected = Vec::new();
        for click in 0..100 {
            for size in 18..=45 {
                let value = slide(block, size, click);
                core.filter_requests.push(value).unwrap();
            }
            let hide = show_or_hide(block, Visibility::Hide);
            let save = request(FilterAction::Save);
            for next in [hide.clone(), save.clone()] {
                core.filter_requests.push(next).unwrap();
            }
            expected.extend([slide(block, 45, click), hide, save]);
        }
        // Let the core pass them all on, value by value of the last drag
        for size in 18..=45 {
            core.filter_requests.push(slide(block, size, 100)).unwrap();
            sleep(Duration::from_micros(10)).await;
        }
        expected.push(slide(block, 45, 100));

        core.commands
            .send(Command::SelectGame(Game::Poe2))
            .await
            .unwrap();
        let selected = core.snapshot.wait_for(|app| app.game == Game::Poe2);
        let selected = timeout(Duration::from_secs(10), selected).await.is_ok();
        assert!(selected, "the core still takes other commands");

        drop(core);
        running.await.unwrap();
        assert_eq!(rest(inbox).await, expected);
    });
}

#[test]
fn a_request_comes_back_once_the_editor_is_gone() {
    let (sender, inbox) = requests();
    drop(inbox);
    let save = request(FilterAction::Save);
    assert_eq!(sender.push(save.clone()), Err(save));
}
