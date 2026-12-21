//! Regular desktop windows as the native surfaces of the macOS development host
//!
//! Each surface is one decorated, transparent iced window. A regular window
//! cannot take clicks in some regions only, so interactive regions are
//! logged instead of applied (PoC-M1); `Passive` surfaces ignore the mouse as
//! a whole and every other surface takes all clicks. Keyboard modes need no
//! work: regular windows take focus when clicked.
use std::{
    collections::BTreeMap,
    fmt,
    io::{self, Write as _},
};

use iced::{Point, Size, Task, window};
use sift_platform_api::{InputMode, SurfaceId, SurfacePlacement, SurfaceRect, SurfaceSpec};
use sift_shell::{SurfaceHost, SurfaceUpdate};

/// Size of a surface that covers the game, which a regular window stands in
/// for without a game to cover
const COVER_GAME_SIZE: Size = Size::new(960.0, 540.0);

/// Window operations queued by [`Surfaces`](sift_shell::Surfaces) changes
pub(super) struct Windows<M> {
    ids: BTreeMap<SurfaceId, window::Id>,
    pending: Vec<Task<M>>,
}

impl<M> Default for Windows<M> {
    fn default() -> Self {
        Self {
            ids: BTreeMap::new(),
            pending: Vec::new(),
        }
    }
}

impl<M: Send + 'static> Windows<M> {
    /// The surface shown in `window`
    pub(super) fn surface(&self, window: window::Id) -> Option<SurfaceId> {
        self.ids
            .iter()
            .find_map(|(surface, id)| (*id == window).then_some(*surface))
    }

    /// The queued window operations, chained so they run in the order the
    /// changes were applied
    pub(super) fn take_tasks(&mut self) -> Task<M> {
        self.pending.drain(..).fold(Task::none(), Task::chain)
    }

    fn push(&mut self, task: Task<M>) {
        self.pending.push(task);
    }

    fn open(&mut self, spec: &SurfaceSpec) -> window::Id {
        let (id, open) = window::open(settings(spec));
        self.push(open.discard());
        if spec.input == InputMode::Passive {
            self.push(passthrough(id, spec.input));
        }
        id
    }
}

impl<M: Send + 'static> SurfaceHost for Windows<M> {
    fn create(&mut self, spec: &SurfaceSpec) {
        let id = self.open(spec);
        self.ids.insert(spec.id, id);
    }

    /// Opens the replacement before closing the old window, so the host never
    /// drops its last window and the GPU device with it
    fn recreate(&mut self, spec: &SurfaceSpec) {
        let id = self.open(spec);
        if let Some(old) = self.ids.insert(spec.id, id) {
            self.push(window::close(old));
        }
    }

    fn update(&mut self, spec: &SurfaceSpec, update: &SurfaceUpdate) {
        let Some(&id) = self.ids.get(&spec.id) else {
            return;
        };
        if let Some(placement) = update.placement {
            self.push(window::resize(id, size(placement)));
            if let window::Position::Specific(point) = position(placement) {
                self.push(window::move_to(id, point));
            }
        }
        if let Some(input) = update.input {
            self.push(passthrough(id, input));
        }
        if let Some(visible) = update.visible {
            let mode = if visible {
                window::Mode::Windowed
            } else {
                window::Mode::Hidden
            };
            self.push(window::set_mode(id, mode));
        }
    }

    fn destroy(&mut self, id: SurfaceId) {
        if let Some(window) = self.ids.remove(&id) {
            self.push(window::close(window));
        }
    }

    fn set_input_region(&mut self, id: SurfaceId, region: &[SurfaceRect]) {
        let mut stderr = io::stderr().lock();
        let _ = writeln!(stderr, "{}", RegionReport { id, region });
    }
}

fn settings(spec: &SurfaceSpec) -> window::Settings {
    window::Settings {
        size: size(spec.placement),
        position: position(spec.placement),
        visible: spec.visible,
        transparent: true,
        exit_on_close_request: false,
        ..window::Settings::default()
    }
}

/// Game-relative rectangles are taken relative to the desktop origin, since a
/// regular window has no game to follow
fn size(placement: SurfacePlacement) -> Size {
    match placement {
        SurfacePlacement::CoverGame => COVER_GAME_SIZE,
        SurfacePlacement::GameRelative(rect) => Size::new(length(rect.width), length(rect.height)),
    }
}

fn position(placement: SurfacePlacement) -> window::Position {
    match placement {
        SurfacePlacement::CoverGame => window::Position::Centered,
        SurfacePlacement::GameRelative(rect) => {
            window::Position::Specific(Point::new(coordinate(rect.x), coordinate(rect.y)))
        }
    }
}

/// A window length; lengths beyond any display clamp to the `u16` range,
/// which `f32` holds exactly
fn length(value: u32) -> f32 {
    u16::try_from(value).map_or_else(|_| f32::from(u16::MAX), f32::from)
}

/// A window coordinate; coordinates beyond any display clamp to the `i16`
/// range, which `f32` holds exactly
fn coordinate(value: i32) -> f32 {
    let clamped = value.clamp(i32::from(i16::MIN), i32::from(i16::MAX));
    i16::try_from(clamped).map_or(0.0, f32::from)
}

fn passthrough<M: Send + 'static>(id: window::Id, input: InputMode) -> Task<M> {
    match input {
        InputMode::Passive => window::enable_mouse_passthrough(id),
        InputMode::Regions | InputMode::Interactive => window::disable_mouse_passthrough(id),
    }
}

/// One log line for a changed input region
struct RegionReport<'a> {
    id: SurfaceId,
    region: &'a [SurfaceRect],
}

impl fmt::Display for RegionReport<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "sift-shell: surface {} interactive regions [", self.id.0)?;
        for (index, rect) in self.region.iter().enumerate() {
            let separator = if index == 0 { "" } else { ", " };
            write!(
                f,
                "{separator}{}x{}+{}+{}",
                rect.width, rect.height, rect.x, rect.y
            )?;
        }
        f.write_str("]")
    }
}

#[cfg(test)]
mod tests {
    use sift_platform_api::{KeyboardMode, LogicalRect, SurfaceRole};

    use super::*;

    const fn spec(id: u32, input: InputMode) -> SurfaceSpec {
        SurfaceSpec {
            id: SurfaceId(id),
            role: SurfaceRole::Panel,
            placement: SurfacePlacement::CoverGame,
            input,
            keyboard: KeyboardMode::None,
            visible: true,
        }
    }

    #[test]
    fn surfaces_map_to_their_windows_until_destroyed() {
        let mut windows = Windows::<()>::default();
        windows.create(&spec(0, InputMode::Regions));
        let window = windows.ids[&SurfaceId(0)];
        assert_eq!(windows.surface(window), Some(SurfaceId(0)));

        windows.destroy(SurfaceId(0));
        assert_eq!(windows.surface(window), None);
        assert_eq!(windows.pending.len(), 2);
    }

    #[test]
    fn recreating_keeps_the_surface_on_a_new_window() {
        let mut windows = Windows::<()>::default();
        windows.create(&spec(0, InputMode::Regions));
        let old = windows.ids[&SurfaceId(0)];
        drop(windows.take_tasks());

        windows.recreate(&spec(0, InputMode::Passive));
        let new = windows.ids[&SurfaceId(0)];
        assert_ne!(old, new);
        assert_eq!(windows.surface(old), None);
        // open, passthrough for the passive surface, then close the old window
        assert_eq!(windows.pending.len(), 3);
    }

    #[test]
    fn updates_for_unknown_surfaces_queue_nothing() {
        let mut windows = Windows::<()>::default();
        let update = SurfaceUpdate {
            id: SurfaceId(7),
            placement: None,
            input: None,
            keyboard: None,
            visible: Some(false),
        };
        windows.update(&spec(7, InputMode::Regions), &update);
        assert!(windows.pending.is_empty());
    }

    #[test]
    fn game_relative_placement_sets_size_and_position() {
        let placement = SurfacePlacement::GameRelative(LogicalRect {
            x: -40,
            y: 96,
            width: 320,
            height: 200,
        });
        assert_eq!(size(placement), Size::new(320.0, 200.0));
        assert!(matches!(
            position(placement),
            window::Position::Specific(Point { x: -40.0, y: 96.0 })
        ));
    }

    #[test]
    fn out_of_range_coordinates_saturate() {
        assert_eq!(length(u32::MAX).to_bits(), f32::from(u16::MAX).to_bits());
        assert_eq!(
            coordinate(i32::MIN).to_bits(),
            f32::from(i16::MIN).to_bits()
        );
        assert_eq!(
            coordinate(i32::MAX).to_bits(),
            f32::from(i16::MAX).to_bits()
        );
        assert_eq!(coordinate(-1).to_bits(), (-1.0_f32).to_bits());
    }

    #[test]
    fn region_report_lists_each_rectangle() {
        let region = [
            SurfaceRect {
                x: 24,
                y: 24,
                width: 180,
                height: 40,
            },
            SurfaceRect {
                x: 0,
                y: -2,
                width: 1,
                height: 1,
            },
        ];
        let report = RegionReport {
            id: SurfaceId(0),
            region: &region,
        };
        assert_eq!(
            report.to_string(),
            "sift-shell: surface 0 interactive regions [180x40+24+24, 1x1+0+-2]"
        );
        let empty = RegionReport {
            id: SurfaceId(1),
            region: &[],
        };
        assert_eq!(
            empty.to_string(),
            "sift-shell: surface 1 interactive regions []"
        );
    }
}
