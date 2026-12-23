//! The window's tabs
//!
//! Every tab is a module with its own [`TabModule`] state and messages. A
//! new tab replaces its `unfinished!` line below; the window and the other
//! tabs stay as they are.

pub mod economy;
pub mod filter;
pub mod history;
mod parts;
pub mod price;
pub mod regex;
mod reveal;

pub use crate::tabs::reveal::reveal;
use iced::{
    advanced::widget::Id,
    widget::{container, svg::Handle},
};
use sift_core::Command;
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{SiftTheme, TextClass},
    widget::Label,
};

/// What a tab renders with
#[derive(Debug, Clone, Copy)]
pub struct Context {
    /// The selected game's theme
    pub theme: SiftTheme,
    /// The current time in Unix seconds
    pub now: u64,
}

/// What a tab asks of the window around it
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Ask the core for something
    Command(Command),
    /// Open a web page in the browser
    OpenLink(String),
    /// Switch to another tab
    Show(Tab),
    /// Scroll to the open row of the tab's list
    Reveal,
    /// Put this text on the clipboard
    Copy(String),
    /// Give a control of the new view the keyboard focus
    Focus(Id),
}

/// The behaviour of one tab
pub trait TabModule: Default {
    type Message;

    fn update(&mut self, message: Self::Message) -> Option<Action>;

    fn view(&self, context: Context) -> Element<'_, Self::Message>;

    /// The Unix second at which the view next changes by itself
    fn next_tick(&self, _context: Context) -> Option<u64> {
        None
    }
}

/// Declares the tabs in the order they show, with their module, label and
/// icon, and routes messages between them and the window
macro_rules! tabs {
    ($($(#[$attr:meta])* $tab:ident($module:ident, $label:literal, $icon:path),)+) => {
        /// One tab of the window
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
        pub enum Tab {
            $($(#[$attr])* $tab,)+
        }

        impl Tab {
            pub const ALL: &[Self] = &[$(Self::$tab),+];

            #[must_use]
            pub const fn label(self) -> &'static str {
                match self {
                    $(Self::$tab => $label,)+
                }
            }

            pub(crate) fn icon(self) -> Handle {
                match self {
                    $(Self::$tab => $icon(),)+
                }
            }
        }

        /// What the user did in one of the tabs
        #[derive(Debug, Clone, PartialEq)]
        pub enum Message {
            $($tab($module::Message),)+
        }

        /// The state of every tab, kept while another one is open
        #[derive(Debug, Default)]
        pub struct Tabs {
            $(pub(crate) $module: $module::State,)+
        }

        impl Tabs {
            pub(crate) fn update(&mut self, message: Message) -> Option<Action> {
                match message {
                    $(Message::$tab(message) => self.$module.update(message),)+
                }
            }

            pub(crate) fn view(&self, tab: Tab, context: Context) -> Element<'_, Message> {
                match tab {
                    $(Tab::$tab => self.$module.view(context).map(Message::$tab),)+
                }
            }

            pub(crate) fn next_tick(&self, tab: Tab, context: Context) -> Option<u64> {
                match tab {
                    $(Tab::$tab => self.$module.next_tick(context),)+
                }
            }
        }
    };
}

/// A module for each tab that has no content yet
macro_rules! unfinished {
    ($($module:ident),+ $(,)?) => {$(
        pub mod $module {
            use std::convert::Infallible;

            use sift_widgets::Element;

            use crate::tabs::{Action, Context, TabModule, note};

            /// This tab has no controls yet
            #[derive(Debug, Clone, Copy, PartialEq, Eq)]
            pub struct Message(Infallible);

            #[derive(Debug, Default)]
            pub struct State;

            impl TabModule for State {
                type Message = Message;

                fn update(&mut self, message: Message) -> Option<Action> {
                    match message.0 {}
                }

                fn view(&self, context: Context) -> Element<'_, Message> {
                    note(&context.theme, "Not available yet")
                }
            }
        }
    )+};
}

unfinished!(settings);

tabs! {
    #[default]
    Price(price, "Price check", icons::price),
    Filter(filter, "Filter editor", icons::filter),
    Economy(economy, "Economy audit", icons::economy),
    Regex(regex, "Regex", icons::regex),
    History(history, "History", icons::history),
    Settings(settings, "Settings", icons::settings),
}

/// A short line in the middle of a tab that has nothing else to show
fn note<'a, Message: 'a>(theme: &SiftTheme, text: &str) -> Element<'a, Message> {
    let t = theme.tokens();
    let text = Label::new(theme, FontRole::Body, t.typography.label_size.0, text);
    container(text.class(TextClass::Dim))
        .center(iced::Length::Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use sift_game::Game;

    use super::*;

    #[test]
    fn only_the_price_tab_has_anything_to_count() {
        let tabs = Tabs::default();
        let context = Context {
            theme: SiftTheme::new(Game::Poe1),
            now: 0,
        };
        for tab in Tab::ALL {
            assert_eq!(tabs.next_tick(*tab, context), None, "{}", tab.label());
        }
    }
}
