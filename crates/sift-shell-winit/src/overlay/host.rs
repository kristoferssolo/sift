//! The overlay surface host, independent of the platform's window calls
//!
//! Each surface is a window opened hidden. Once it exists and is styled,
//! the open task hands back an [`Attached`] message; from then on the host
//! applies every spec change to the styled window. Without a game frame
//! every window stays hidden and keeps its GPU resources (ADR 0013).
use std::{collections::BTreeMap, fmt, sync::Arc};

use iced::{Task, window};
use sift_platform_api::{
    InputMode, KeyboardMode, PhysicalRect, PlatformError, SurfaceId, SurfaceRect, SurfaceSpec,
};
use sift_shell::{SurfaceHost, SurfaceUpdate};

use crate::overlay::layout::{GameFrame, physical_region, surface_bounds};

/// The native operations the host needs from a styled window
pub trait StyledWindow: Send + Sync + 'static {
    /// Shows the window without activating it
    ///
    /// # Errors
    ///
    /// Returns the platform's refusal.
    fn show(&self) -> Result<(), PlatformError>;

    /// Hides the window, keeping its resources, passes every click and gives
    /// back keyboard focus
    ///
    /// # Errors
    ///
    /// Returns the platform's refusal.
    fn hide(&self) -> Result<(), PlatformError>;

    /// Places the window in physical virtual-screen pixels
    ///
    /// # Errors
    ///
    /// Returns the platform's refusal.
    fn set_bounds(&self, rect: PhysicalRect) -> Result<(), PlatformError>;

    /// Sets how the window takes clicks; `region` is window-relative
    ///
    /// # Errors
    ///
    /// Returns the platform's refusal.
    fn set_input(&self, mode: InputMode, region: &[PhysicalRect]) -> Result<(), PlatformError>;

    /// Sets whether a click may give the window keyboard focus; focus it
    /// may no longer have goes back
    ///
    /// # Errors
    ///
    /// Returns the platform's refusal.
    fn set_takes_focus(&self, takes_focus: bool) -> Result<(), PlatformError>;

    /// Gives the window keyboard focus now
    ///
    /// # Errors
    ///
    /// Returns the platform's refusal.
    fn activate(&self) -> Result<(), PlatformError>;
}

/// Opens a hidden window and styles it once it exists
pub type Opener<W> = fn() -> (window::Id, Task<Attached<W>>);

/// The styling of one window, or why it could not be applied
pub struct Attached<W> {
    window: window::Id,
    result: Result<Arc<W>, String>,
}

impl<W> Attached<W> {
    /// The outcome of styling `window`
    #[must_use]
    pub fn new(window: window::Id, result: Result<W, String>) -> Self {
        Self {
            window,
            result: result.map(Arc::new),
        }
    }
}

impl<W> Clone for Attached<W> {
    fn clone(&self) -> Self {
        Self {
            window: self.window,
            result: self.result.clone(),
        }
    }
}

impl<W> fmt::Debug for Attached<W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Attached")
            .field("window", &self.window)
            .field("error", &self.result.as_ref().err())
            .finish()
    }
}

struct Hosted<W> {
    window: window::Id,
    overlay: Option<Arc<W>>,
    spec: SurfaceSpec,
    region: Vec<SurfaceRect>,
    /// Whether the surface got focus for being exclusive this showing
    exclusive: bool,
}

/// An overlay [`SurfaceHost`] over styled windows of type `W`
pub struct OverlayHost<M, W> {
    game: Option<GameFrame>,
    surfaces: BTreeMap<SurfaceId, Hosted<W>>,
    pending: Vec<Task<M>>,
    open: Opener<W>,
    attached: fn(SurfaceId, Attached<W>) -> M,
    errors: Vec<String>,
}

impl<M: Send + 'static, W: StyledWindow> OverlayHost<M, W> {
    /// A host that opens windows with `open` and reports their styling
    /// through `attached`
    #[must_use]
    pub const fn new(open: Opener<W>, attached: fn(SurfaceId, Attached<W>) -> M) -> Self {
        Self {
            game: None,
            surfaces: BTreeMap::new(),
            pending: Vec::new(),
            open,
            attached,
            errors: Vec::new(),
        }
    }

    /// The surface shown in `window`
    #[must_use]
    pub fn surface(&self, window: window::Id) -> Option<SurfaceId> {
        self.surfaces
            .iter()
            .find_map(|(id, hosted)| (hosted.window == window).then_some(*id))
    }

    /// The queued window operations, in the order they were made
    pub fn take_tasks(&mut self) -> Task<M> {
        self.pending.drain(..).fold(Task::none(), Task::chain)
    }

    /// Failures since the last call, for the diagnostics log
    pub fn take_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.errors)
    }

    /// Follows the game's client area; every surface is placed again, or
    /// hidden while there is no game
    pub fn set_game(&mut self, game: Option<GameFrame>) {
        self.game = game;
        let ids: Vec<SurfaceId> = self.surfaces.keys().copied().collect();
        for id in ids {
            self.apply(id);
        }
    }

    /// Records the styling of a surface's window and applies its spec
    ///
    /// A result for a window the surface no longer uses is dropped.
    pub fn attached(&mut self, id: SurfaceId, attached: Attached<W>) {
        let Some(hosted) = self
            .surfaces
            .get_mut(&id)
            .filter(|hosted| hosted.window == attached.window)
        else {
            return;
        };
        match attached.result {
            Ok(overlay) => {
                hosted.overlay = Some(overlay);
                self.apply(id);
            }
            Err(error) => self.errors.push(error),
        }
    }

    fn open(&mut self, spec: &SurfaceSpec) -> window::Id {
        let (window, open) = (self.open)();
        let attached = self.attached;
        let id = spec.id;
        self.pending
            .push(open.map(move |result| attached(id, result)));
        window
    }

    /// Hides and closes a window no surface uses any more; hiding first
    /// returns the keyboard focus it may have
    fn retire(&mut self, old: Hosted<W>) {
        if let Some(overlay) = old.overlay {
            self.errors
                .extend(overlay.hide().err().map(|error| error.to_string()));
        }
        self.pending.push(window::close(old.window));
    }

    /// Applies the whole spec of one surface to its styled window
    fn apply(&mut self, id: SurfaceId) {
        let Some(hosted) = self.surfaces.get_mut(&id) else {
            return;
        };
        let Some(overlay) = hosted.overlay.clone() else {
            return;
        };
        let Some(game) = self.game else {
            hosted.exclusive = false;
            self.errors
                .extend(overlay.hide().err().map(|error| error.to_string()));
            return;
        };
        let region = physical_region(&hosted.region, game.scale);
        let spec = hosted.spec;
        let exclusive = spec.visible && spec.keyboard == KeyboardMode::Exclusive;
        // Once per showing: a later update must not pull focus back after
        // the user switched away
        let activate = exclusive && !hosted.exclusive;
        let mut results = vec![
            overlay.set_input(spec.input, &region),
            overlay.set_takes_focus(spec.keyboard != KeyboardMode::None),
        ];
        if let Some(bounds) = surface_bounds(spec.placement, game) {
            results.push(overlay.set_bounds(bounds));
        }
        results.push(if spec.visible {
            overlay.show()
        } else {
            overlay.hide()
        });
        hosted.exclusive &= exclusive;
        if activate {
            let activated = overlay.activate();
            // A refusal leaves the next update to try again
            hosted.exclusive = activated.is_ok();
            results.push(activated);
        }
        self.errors.extend(
            results
                .into_iter()
                .filter_map(Result::err)
                .map(|error| error.to_string()),
        );
    }
}

impl<M: Send + 'static, W: StyledWindow> SurfaceHost for OverlayHost<M, W> {
    fn create(&mut self, spec: &SurfaceSpec) {
        let window = self.open(spec);
        self.surfaces.insert(
            spec.id,
            Hosted {
                window,
                overlay: None,
                spec: *spec,
                region: Vec::new(),
                exclusive: false,
            },
        );
    }

    /// Opens the replacement before closing the old window, so the GPU
    /// device never loses its last surface
    fn recreate(&mut self, spec: &SurfaceSpec) {
        let window = self.open(spec);
        let old = self.surfaces.insert(
            spec.id,
            Hosted {
                window,
                overlay: None,
                spec: *spec,
                region: Vec::new(),
                exclusive: false,
            },
        );
        if let Some(old) = old {
            self.retire(old);
        }
    }

    fn update(&mut self, spec: &SurfaceSpec, _update: &SurfaceUpdate) {
        if let Some(hosted) = self.surfaces.get_mut(&spec.id) {
            hosted.spec = *spec;
            self.apply(spec.id);
        }
    }

    fn destroy(&mut self, id: SurfaceId) {
        if let Some(hosted) = self.surfaces.remove(&id) {
            self.retire(hosted);
        }
    }

    fn set_input_region(&mut self, id: SurfaceId, region: &[SurfaceRect]) {
        if let Some(hosted) = self.surfaces.get_mut(&id) {
            hosted.region = region.to_vec();
            if hosted.spec.input == InputMode::Regions {
                self.apply(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    use sift_platform_api::{Scale, SurfacePlacement, SurfaceRole};

    use super::*;

    #[derive(Default)]
    struct FakeWindow {
        visible: AtomicBool,
        activations: AtomicU32,
        refuses_focus: AtomicBool,
    }

    impl StyledWindow for FakeWindow {
        fn show(&self) -> Result<(), PlatformError> {
            self.visible.store(true, Ordering::Relaxed);
            Ok(())
        }

        fn hide(&self) -> Result<(), PlatformError> {
            self.visible.store(false, Ordering::Relaxed);
            Ok(())
        }

        fn set_bounds(&self, _rect: PhysicalRect) -> Result<(), PlatformError> {
            Ok(())
        }

        fn set_input(
            &self,
            _mode: InputMode,
            _region: &[PhysicalRect],
        ) -> Result<(), PlatformError> {
            Ok(())
        }

        fn set_takes_focus(&self, _takes_focus: bool) -> Result<(), PlatformError> {
            Ok(())
        }

        fn activate(&self) -> Result<(), PlatformError> {
            if self.refuses_focus.load(Ordering::Relaxed) {
                return Err(PlatformError::GameNotFocused);
            }
            self.activations.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
    }

    type Host = OverlayHost<(), FakeWindow>;

    const SPEC: SurfaceSpec = SurfaceSpec {
        id: SurfaceId(1),
        role: SurfaceRole::Overlay,
        placement: SurfacePlacement::CoverGame,
        input: InputMode::Regions,
        keyboard: KeyboardMode::None,
        visible: true,
    };

    fn game() -> GameFrame {
        GameFrame {
            rect: PhysicalRect {
                x: 0,
                y: 0,
                width: 800,
                height: 600,
            },
            scale: Scale::try_from(120).unwrap(),
        }
    }

    fn host() -> Host {
        let mut host = Host::new(|| (window::Id::unique(), Task::none()), |_, _| ());
        host.create(&SPEC);
        host
    }

    fn current_window(host: &Host) -> window::Id {
        host.surfaces.get(&SPEC.id).unwrap().window
    }

    /// Delivers the styling of `window`, as its open task would
    fn attach(host: &mut Host, window: window::Id) -> Arc<FakeWindow> {
        let attached = Attached::new(window, Ok(FakeWindow::default()));
        let overlay = attached.result.clone().unwrap();
        host.attached(SPEC.id, attached);
        overlay
    }

    #[test]
    fn surfaces_hide_without_a_game_and_return_with_it() {
        let mut host = host();
        host.set_game(Some(game()));
        let window = current_window(&host);
        let overlay = attach(&mut host, window);
        assert!(overlay.visible.load(Ordering::Relaxed));
        host.set_game(None);
        assert!(!overlay.visible.load(Ordering::Relaxed));
        host.set_game(Some(game()));
        assert!(overlay.visible.load(Ordering::Relaxed));
    }

    #[test]
    fn only_exclusive_surfaces_take_focus_and_only_once_per_showing() {
        let mut host = host();
        host.set_game(Some(game()));
        let window = current_window(&host);
        let overlay = attach(&mut host, window);
        let mut apply = |keyboard, visible| {
            host.surfaces.get_mut(&SPEC.id).unwrap().spec = SurfaceSpec {
                keyboard,
                visible,
                ..SPEC
            };
            host.apply(SPEC.id);
            overlay.activations.load(Ordering::Relaxed)
        };
        assert_eq!(apply(KeyboardMode::OnDemand, true), 0);
        assert_eq!(apply(KeyboardMode::Exclusive, false), 0);
        assert_eq!(apply(KeyboardMode::Exclusive, true), 1);
        assert_eq!(apply(KeyboardMode::Exclusive, true), 1);
        assert_eq!(apply(KeyboardMode::Exclusive, false), 1);
        assert_eq!(apply(KeyboardMode::Exclusive, true), 2);
    }

    #[test]
    fn refused_focus_is_reported_and_tried_again() {
        let mut host = host();
        host.set_game(Some(game()));
        let window = current_window(&host);
        let overlay = attach(&mut host, window);
        overlay.refuses_focus.store(true, Ordering::Relaxed);
        host.surfaces.get_mut(&SPEC.id).unwrap().spec.keyboard = KeyboardMode::Exclusive;
        host.apply(SPEC.id);
        assert_eq!(host.take_errors().len(), 1);
        overlay.refuses_focus.store(false, Ordering::Relaxed);
        host.apply(SPEC.id);
        host.apply(SPEC.id);
        assert_eq!(overlay.activations.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_window_hides_before_it_is_closed_or_replaced() {
        let mut host = host();
        host.set_game(Some(game()));
        let window = current_window(&host);
        let replaced = attach(&mut host, window);
        host.recreate(&SPEC);
        assert!(!replaced.visible.load(Ordering::Relaxed));
        let window = current_window(&host);
        let destroyed = attach(&mut host, window);
        assert!(destroyed.visible.load(Ordering::Relaxed));
        host.destroy(SPEC.id);
        assert!(!destroyed.visible.load(Ordering::Relaxed));
    }

    #[test]
    fn a_late_attachment_never_replaces_a_recreated_window() {
        let mut host = host();
        host.set_game(Some(game()));
        let old = current_window(&host);
        host.recreate(&SPEC);
        let stale = attach(&mut host, old);
        assert!(!stale.visible.load(Ordering::Relaxed));
        let window = current_window(&host);
        let overlay = attach(&mut host, window);
        assert!(overlay.visible.load(Ordering::Relaxed));
    }
}
