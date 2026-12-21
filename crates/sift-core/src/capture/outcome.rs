//! What one capture produced
use sift_game::Game;
use sift_item::{CopyMode, Item, Language, ParseError, parse};
use sift_platform_api::{Feature, HotkeyId, Injection, PlatformError};

/// The result of one hotkey press, reported exactly once per press
#[derive(Debug)]
pub enum CaptureOutcome {
    /// The game copied the hovered item
    Copied(Box<Captured>),
    /// Nothing was sent to the game
    Refused(Refusal),
    /// The copy keystroke was sent, or may have been, without a usable copy
    Failed(Failure),
    /// The capture was cancelled; a copy that lands after a sent keystroke
    /// is still replaced by the user's text
    Cancelled,
}

/// Why a press sent no keystroke
#[derive(Debug)]
pub enum Refusal {
    /// The press is not newer than one already handled
    StalePress,
    /// Another capture is still running or restoring the clipboard
    Busy,
    /// The game window does not have keyboard focus
    GameNotFocused,
    /// The active backend cannot inject or cannot read the clipboard
    /// while the game has focus
    Unsupported(Feature),
    /// The user's clipboard could not be saved, so it could not be put back
    Clipboard(PlatformError),
}

/// Why a sent keystroke produced no item text
#[derive(Debug)]
pub enum Failure {
    /// The injector failed partway, so the game may still copy
    Inject(PlatformError),
    /// No fresh copy arrived before the deadline, such as when nothing was
    /// hovered
    Timeout,
    /// The game's copy holds no text; the clipboard is left as it is
    NotText,
    /// Another application replaced the game's copy before Sift read it
    Overwritten,
    /// The game's copy arrived but could not be read; the clipboard is left
    /// as it is, since it may already be another application's
    Read(PlatformError),
}

/// Text the game copied, parsed as an item
#[derive(Debug)]
pub struct Captured {
    pub text: String,
    pub item: Result<Item, ParseError>,
    /// Set when the text is a basic copy, which lacks the modifier headers
    /// that tiers, affixes and roll ranges come from
    pub hint: Option<CopyHint>,
}

impl Captured {
    /// Parses `text` and decides whether the user needs a basic-copy hint
    #[must_use]
    pub fn new(text: String, injection: &Injection, game: Game, language: Language) -> Self {
        let item = parse(&text, game, language);
        let basic = item
            .as_ref()
            .is_ok_and(|item| item.copy_mode() == CopyMode::Basic);
        let hint = match injection {
            _ if !basic => None,
            Injection::CopyItemAdvanced => Some(CopyHint::LooksBasic),
            Injection::CopyItem | Injection::ChatText(_) => Some(CopyHint::AdvancedUnavailable),
        };
        Self { text, item, hint }
    }
}

/// Advice shown with a basic copy
///
/// Sift never copies again on its own: GGG allows one server-side action per
/// key press, so the hint asks the user instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CopyHint {
    /// Sift sent the advanced copy shortcut but the game answered with a
    /// basic copy; the game's advanced item descriptions option or its copy
    /// binding needs checking
    LooksBasic,
    /// Advanced copy is turned off in Sift's settings, so the game sent a
    /// basic copy
    AdvancedUnavailable,
}

/// What the capture flow tells the rest of `sift-core`
#[derive(Debug)]
pub enum CaptureEvent {
    /// A press finished; every press gets exactly one
    Finished {
        hotkey: HotkeyId,
        outcome: CaptureOutcome,
    },
    /// The user's clipboard text could not be put back
    RestoreFailed(PlatformError),
    /// The injector could not release its modifiers
    ReleaseFailed(PlatformError),
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASIC: &str = "\
Item Class: Rings
Rarity: Rare
Storm Loop
Ruby Ring
--------
Item Level: 80
--------
+29% to Fire Resistance (implicit)
--------
+40 to maximum Life
";

    const ADVANCED: &str = "\
Item Class: Rings
Rarity: Rare
Storm Loop
Ruby Ring
--------
Item Level: 80
--------
{ Implicit Modifier — Elemental, Fire, Resistance }
+29(20-30)% to Fire Resistance
--------
{ Prefix Modifier \"Virile\" (Tier: 5) — Life }
+40(40-49) to maximum Life
";

    fn captured(text: &str, injection: &Injection) -> Captured {
        Captured::new(text.into(), injection, Game::Poe1, Language::English)
    }

    #[test]
    fn basic_copies_get_a_hint_that_names_the_cause() {
        assert_eq!(
            captured(BASIC, &Injection::CopyItemAdvanced).hint,
            Some(CopyHint::LooksBasic)
        );
        assert_eq!(
            captured(BASIC, &Injection::CopyItem).hint,
            Some(CopyHint::AdvancedUnavailable)
        );
    }

    #[test]
    fn advanced_copies_and_unparsed_text_get_no_hint() {
        let advanced = captured(ADVANCED, &Injection::CopyItemAdvanced);
        assert!(advanced.item.is_ok());
        assert_eq!(advanced.hint, None);
        let other = captured("hello", &Injection::CopyItem);
        assert!(other.item.is_err());
        assert_eq!(other.hint, None);
    }
}
