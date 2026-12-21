//! The `regular-window` backend: Sift in a normal desktop window
//!
//! Used on macOS (ADR 0012) and as the fallback where no overlay path
//! exists. It tracks no game window and cannot inject or move focus. Hotkeys
//! arrive from outside, through `sift ctl` bound in the desktop
//! environment. Clipboard access waits for a clipboard dependency to be
//! approved, so the backend reports none.
use sift_platform_api::{
    Backend, Capabilities, ClickThrough, Clipboard, ClipboardAccess, ClipboardText, Feature,
    FocusControl, FocusTarget, GameWindowTracker, HotkeyBinding, HotkeyId, HotkeyMode, HotkeyPress,
    HotkeyService, Injection, InputInjector, KeyPress, PlatformError, PlatformEvent, Presentation,
    SharedSink, SinkError, Tracking,
};

/// Sift in a decorated desktop window
pub struct RegularWindow {
    sink: SharedSink,
    bound: Vec<HotkeyId>,
    presses: u64,
}

impl RegularWindow {
    #[must_use]
    pub const fn new(sink: SharedSink) -> Self {
        Self {
            sink,
            bound: Vec::new(),
            presses: 0,
        }
    }

    /// Delivers a hotkey press that arrived through `sift ctl`; returns
    /// whether `hotkey` is bound
    ///
    /// # Errors
    ///
    /// Returns the sink's error.
    pub fn trigger(&mut self, hotkey: HotkeyId) -> Result<bool, SinkError> {
        if !self.bound.contains(&hotkey) {
            return Ok(false);
        }
        self.presses = self.presses.saturating_add(1);
        self.sink.push(PlatformEvent::Hotkey(HotkeyPress {
            hotkey,
            press: KeyPress::new(self.presses),
        }))?;
        Ok(true)
    }
}

impl Backend for RegularWindow {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            presentation: Presentation::RegularWindow,
            click_through: ClickThrough::None,
            tracking: Tracking::None,
            hotkeys: HotkeyMode::External,
            clipboard: ClipboardAccess::None,
            clipboard_sequence: false,
            injection: false,
            focus_control: false,
        }
    }
}

impl GameWindowTracker for RegularWindow {
    fn start(&mut self) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(Feature::Tracking))
    }

    fn stop(&mut self) {}
}

impl HotkeyService for RegularWindow {
    /// Records which ids [`RegularWindow::trigger`] accepts; the chords are
    /// bound outside Sift
    fn bind(&mut self, bindings: &[HotkeyBinding]) -> Result<(), PlatformError> {
        self.bound = bindings.iter().map(|binding| binding.id).collect();
        Ok(())
    }
}

impl InputInjector for RegularWindow {
    fn inject(&mut self, _injection: Injection, _press: KeyPress) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(Feature::Injection))
    }

    /// Never presses anything, so there is nothing to release
    fn release_modifiers(&mut self) -> Result<(), PlatformError> {
        Ok(())
    }
}

impl Clipboard for RegularWindow {
    fn read_text(&mut self) -> Result<Option<ClipboardText>, PlatformError> {
        Err(PlatformError::Unsupported(Feature::Clipboard))
    }

    fn write_text(&mut self, _text: &str) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(Feature::Clipboard))
    }
}

impl FocusControl for RegularWindow {
    fn focus(&mut self, _target: FocusTarget) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(Feature::FocusControl))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use sift_platform_api::{Chord, EventSink, Key, Modifiers};

    use super::*;

    #[derive(Default)]
    struct Recorder(Mutex<Vec<PlatformEvent>>);

    impl EventSink for Recorder {
        fn push(&self, event: PlatformEvent) -> Result<(), SinkError> {
            self.0.lock().unwrap().push(event);
            Ok(())
        }
    }

    #[test]
    fn only_bound_hotkeys_become_presses_with_rising_sequences() {
        let sink = Arc::new(Recorder::default());
        let mut backend = RegularWindow::new(sink.clone());
        let chord = Chord {
            modifiers: Modifiers::CTRL,
            key: Key::Character('d'),
        };
        backend
            .bind(&[HotkeyBinding {
                id: HotkeyId(1),
                chord,
            }])
            .unwrap();
        assert_eq!(backend.trigger(HotkeyId(2)), Ok(false));
        assert_eq!(backend.trigger(HotkeyId(1)), Ok(true));
        assert_eq!(backend.trigger(HotkeyId(1)), Ok(true));
        let sequences: Vec<_> = sink
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|event| match event {
                PlatformEvent::Hotkey(press) => press.press.sequence(),
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        assert_eq!(sequences, [1, 2]);
    }

    #[test]
    fn game_features_are_refused_as_unsupported() {
        let mut backend = RegularWindow::new(Arc::new(Recorder::default()));
        assert!(matches!(
            backend.start(),
            Err(PlatformError::Unsupported(Feature::Tracking))
        ));
        assert!(matches!(
            backend.inject(Injection::CopyItem, KeyPress::new(1)),
            Err(PlatformError::Unsupported(Feature::Injection))
        ));
        assert!(matches!(
            backend.focus(FocusTarget::Game),
            Err(PlatformError::Unsupported(Feature::FocusControl))
        ));
        assert_eq!(backend.capabilities().tracking, Tracking::None);
    }
}
