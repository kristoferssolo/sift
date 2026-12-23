//! What one user action asks for beyond the view, done once
use iced::{Task, clipboard, widget::operation};
use sift_core::{Command, CoreHandle};
use sift_shell::open_link;
use sift_ui::{Effect, tabs::reveal};
use tokio::sync::mpsc::error::TrySendError;

use crate::regular_window::host::Message;

pub(super) fn run(core: &CoreHandle, effect: Effect) -> Task<Message> {
    match effect {
        Effect::Command(command) => return send(core, command),
        Effect::OpenLink(url) => {
            if let Err(error) = open_link(&url) {
                tracing::warn!(%error, "could not open the browser");
            }
        }
        Effect::Reveal => return reveal(),
        Effect::Copy(text) => return clipboard::write(text),
        Effect::Focus(id) => return operation::focus(id),
    }
    Task::none()
}

/// Hand `command` to the core
///
/// A busy core drops it, because a click that took effect much later would
/// surprise the user. The regex tab waits for the string of its newest
/// selection, so its commands wait for room instead. Filter requests have a
/// queue of their own, which always has room.
fn send(core: &CoreHandle, command: Command) -> Task<Message> {
    if let Command::Filter(request) = command {
        if core.filter_requests.push(request).is_err() {
            tracing::warn!("the core is gone; dropped a filter request");
        }
        return Task::none();
    }
    match core.commands.try_send(command) {
        Ok(()) => {}
        Err(TrySendError::Full(command @ Command::Regex(_))) => {
            let commands = core.commands.clone();
            return Task::future(async move { commands.send(command).await }).discard();
        }
        Err(_) => tracing::warn!("the core is busy or gone; dropped a command"),
    }
    Task::none()
}

#[cfg(test)]
mod tests {
    use std::iter;

    use sift_core::{
        channels,
        filter_editor::{self, FilterAction, FilterRequest},
        regex,
    };
    use sift_game::Game;

    use super::*;

    #[test]
    fn a_busy_core_gets_the_newest_selection_later_but_no_late_clicks() {
        let (core, _channels) = channels(Game::Poe1);
        let click = || Command::SelectGame(Game::Poe2);
        while core.commands.try_send(click()).is_ok() {}
        assert_eq!(send(&core, click()).units(), 0, "dropped");
        let change = regex::Request::Delete {
            id: regex::ChangeId(1),
            game: Game::Poe1,
            name: "Juicy".to_owned(),
        };
        assert_eq!(send(&core, Command::Regex(change)).units(), 1, "waits");
    }

    #[test]
    fn a_busy_core_gets_every_filter_request_in_order() {
        let (core, mut channels) = channels(Game::Poe1);
        let (requests, mut inbox) = filter_editor::requests();
        channels.services.filter = Some(requests);
        let click = || Command::SelectGame(Game::Poe2);
        while core.commands.try_send(click()).is_ok() {}
        // More than the core's queue holds
        let sent: Vec<_> = iter::repeat_n([FilterAction::Undo, FilterAction::Save], 20)
            .flatten()
            .collect();
        for action in sent.clone() {
            let game = Game::Poe1;
            let request = Command::Filter(FilterRequest { game, action });
            assert_eq!(send(&core, request).units(), 0, "nothing waits");
        }
        drop(core);
        let received = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("build test runtime")
            .block_on(async {
                sift_core::run(channels).await;
                let mut received = Vec::new();
                while let Some(request) = inbox.recv().await {
                    received.push(request.action);
                }
                received
            });
        assert_eq!(received, sent);
    }
}
