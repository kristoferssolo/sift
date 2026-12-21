//! The live surfaces of a shell and the host operations that change them
use std::collections::BTreeMap;

use sift_platform_api::{InputMode, SurfaceId, SurfaceRect, SurfaceSpec};

use crate::diff::{SurfaceChange, SurfaceUpdate, diff};

/// The platform side of a shell: native operations on one surface each
///
/// [`Surfaces`] calls these only for what changed, so an implementation maps
/// each call straight to its platform mechanism.
pub trait SurfaceHost {
    /// Creates a native surface for `spec`
    fn create(&mut self, spec: &SurfaceSpec);

    /// Replaces a surface whose role changed
    ///
    /// The default destroys the old surface before creating the new one; a
    /// host that must keep a surface alive at all times creates first.
    fn recreate(&mut self, spec: &SurfaceSpec) {
        self.destroy(spec.id);
        self.create(spec);
    }

    /// Applies the changed properties in `update`; `spec` is the full new spec
    fn update(&mut self, spec: &SurfaceSpec, update: &SurfaceUpdate);

    /// Destroys a surface and releases its native resources
    fn destroy(&mut self, id: SurfaceId);

    /// Replaces the input region of a surface in [`InputMode::Regions`]
    ///
    /// `region` is sorted, without duplicates or empty rectangles; an empty
    /// slice makes the whole surface click-through.
    fn set_input_region(&mut self, id: SurfaceId, region: &[SurfaceRect]);
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Live {
    spec: SurfaceSpec,
    region: Vec<SurfaceRect>,
}

/// The surfaces a shell presents, kept in step with what the UI declares
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Surfaces {
    live: BTreeMap<SurfaceId, Live>,
}

impl Surfaces {
    /// Moves the live surfaces to `next`, calling `host` only for changes
    ///
    /// A later spec with an id already in `next` replaces the earlier one.
    /// Returns whether anything changed.
    pub fn apply<H: SurfaceHost>(
        &mut self,
        next: impl IntoIterator<Item = SurfaceSpec>,
        host: &mut H,
    ) -> bool {
        let next: BTreeMap<SurfaceId, SurfaceSpec> =
            next.into_iter().map(|spec| (spec.id, spec)).collect();
        let previous = self
            .live
            .iter()
            .map(|(id, live)| (*id, live.spec))
            .collect();
        let changes = diff(&previous, &next);
        for change in &changes {
            self.apply_change(change, host);
        }
        !changes.is_empty()
    }

    fn apply_change<H: SurfaceHost>(&mut self, change: &SurfaceChange, host: &mut H) {
        match change {
            SurfaceChange::Create(spec) => {
                host.create(spec);
                self.live.insert(spec.id, Live::new(*spec));
            }
            SurfaceChange::Recreate(spec) => {
                host.recreate(spec);
                self.live.insert(spec.id, Live::new(*spec));
            }
            SurfaceChange::Update(update) => {
                let Some(live) = self.live.get_mut(&update.id) else {
                    return;
                };
                let previous_input = live.spec.input;
                live.spec = apply_update(live.spec, update);
                host.update(&live.spec, update);
                let entered_regions =
                    live.spec.input == InputMode::Regions && previous_input != InputMode::Regions;
                if entered_regions {
                    host.set_input_region(update.id, &live.region);
                }
            }
            SurfaceChange::Destroy(id) => {
                host.destroy(*id);
                self.live.remove(id);
            }
        }
    }

    /// Records the interactive regions the UI reported and sends changed ones
    /// to `host`
    ///
    /// A live surface missing from `regions` has an empty region. Regions of
    /// surfaces that are not live are ignored. Only surfaces in
    /// [`InputMode::Regions`] reach the host; the others keep their region
    /// for when they switch modes. Returns whether any region changed.
    pub fn set_regions<H: SurfaceHost>(
        &mut self,
        regions: &BTreeMap<SurfaceId, Vec<SurfaceRect>>,
        host: &mut H,
    ) -> bool {
        let mut changed = false;
        for (id, live) in &mut self.live {
            let region = normalize(regions.get(id).map_or(&[], Vec::as_slice));
            if region == live.region {
                continue;
            }
            live.region = region;
            changed = true;
            if live.spec.input == InputMode::Regions {
                host.set_input_region(*id, &live.region);
            }
        }
        changed
    }

    /// The live spec of one surface
    #[must_use]
    pub fn spec(&self, id: SurfaceId) -> Option<&SurfaceSpec> {
        self.live.get(&id).map(|live| &live.spec)
    }

    /// The last reported interactive region of one surface
    #[must_use]
    pub fn region(&self, id: SurfaceId) -> Option<&[SurfaceRect]> {
        self.live.get(&id).map(|live| live.region.as_slice())
    }

    /// The live specs in id order
    pub fn specs(&self) -> impl Iterator<Item = &SurfaceSpec> {
        self.live.values().map(|live| &live.spec)
    }

    /// Whether no surface is live
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.live.is_empty()
    }
}

impl Live {
    const fn new(spec: SurfaceSpec) -> Self {
        Self {
            spec,
            region: Vec::new(),
        }
    }
}

const fn apply_update(spec: SurfaceSpec, update: &SurfaceUpdate) -> SurfaceSpec {
    SurfaceSpec {
        placement: match update.placement {
            Some(placement) => placement,
            None => spec.placement,
        },
        input: match update.input {
            Some(input) => input,
            None => spec.input,
        },
        keyboard: match update.keyboard {
            Some(keyboard) => keyboard,
            None => spec.keyboard,
        },
        visible: match update.visible {
            Some(visible) => visible,
            None => spec.visible,
        },
        ..spec
    }
}

fn normalize(region: &[SurfaceRect]) -> Vec<SurfaceRect> {
    let mut region: Vec<SurfaceRect> = region
        .iter()
        .copied()
        .filter(|rect| !rect.is_empty())
        .collect();
    region.sort_unstable();
    region.dedup();
    region
}

#[cfg(test)]
mod tests {
    use sift_platform_api::{KeyboardMode, SurfacePlacement, SurfaceRole};

    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Call {
        Create(SurfaceId),
        Recreate(SurfaceId),
        Update(SurfaceUpdate),
        Destroy(SurfaceId),
        Region(SurfaceId, Vec<SurfaceRect>),
    }

    #[derive(Default)]
    struct Recorder(Vec<Call>);

    impl SurfaceHost for Recorder {
        fn create(&mut self, spec: &SurfaceSpec) {
            self.0.push(Call::Create(spec.id));
        }

        fn recreate(&mut self, spec: &SurfaceSpec) {
            self.0.push(Call::Recreate(spec.id));
        }

        fn update(&mut self, _spec: &SurfaceSpec, update: &SurfaceUpdate) {
            self.0.push(Call::Update(*update));
        }

        fn destroy(&mut self, id: SurfaceId) {
            self.0.push(Call::Destroy(id));
        }

        fn set_input_region(&mut self, id: SurfaceId, region: &[SurfaceRect]) {
            self.0.push(Call::Region(id, region.to_vec()));
        }
    }

    const OVERLAY: SurfaceId = SurfaceId(0);
    const PANEL: SurfaceId = SurfaceId(1);

    const fn overlay() -> SurfaceSpec {
        SurfaceSpec {
            id: OVERLAY,
            role: SurfaceRole::Overlay,
            placement: SurfacePlacement::CoverGame,
            input: InputMode::Regions,
            keyboard: KeyboardMode::None,
            visible: true,
        }
    }

    const fn panel(visible: bool) -> SurfaceSpec {
        SurfaceSpec {
            id: PANEL,
            role: SurfaceRole::Panel,
            placement: SurfacePlacement::CoverGame,
            input: InputMode::Interactive,
            keyboard: KeyboardMode::OnDemand,
            visible,
        }
    }

    const fn rect(x: i32, width: u32) -> SurfaceRect {
        SurfaceRect {
            x,
            y: 0,
            width,
            height: 10,
        }
    }

    fn regions(entries: &[(SurfaceId, &[SurfaceRect])]) -> BTreeMap<SurfaceId, Vec<SurfaceRect>> {
        entries
            .iter()
            .map(|(id, rects)| (*id, rects.to_vec()))
            .collect()
    }

    #[test]
    fn reapplying_the_same_specs_calls_nothing() {
        let mut surfaces = Surfaces::default();
        let mut host = Recorder::default();
        assert!(surfaces.apply([overlay(), panel(true)], &mut host));
        assert_eq!(host.0, [Call::Create(OVERLAY), Call::Create(PANEL)]);

        let mut host = Recorder::default();
        assert!(!surfaces.apply([overlay(), panel(true)], &mut host));
        assert_eq!(host.0, []);
    }

    #[test]
    fn hiding_a_panel_updates_only_visibility() {
        let mut surfaces = Surfaces::default();
        surfaces.apply([overlay(), panel(true)], &mut Recorder::default());

        let mut host = Recorder::default();
        surfaces.apply([overlay(), panel(false)], &mut host);
        assert_eq!(
            host.0,
            [Call::Update(SurfaceUpdate {
                id: PANEL,
                placement: None,
                input: None,
                keyboard: None,
                visible: Some(false),
            })]
        );
        assert_eq!(surfaces.spec(PANEL), Some(&panel(false)));
    }

    #[test]
    fn dropping_a_spec_destroys_its_surface() {
        let mut surfaces = Surfaces::default();
        surfaces.apply([overlay(), panel(true)], &mut Recorder::default());

        let mut host = Recorder::default();
        surfaces.apply([overlay()], &mut host);
        assert_eq!(host.0, [Call::Destroy(PANEL)]);
        assert_eq!(surfaces.spec(PANEL), None);
    }

    #[test]
    fn role_change_recreates_through_the_host() {
        let mut surfaces = Surfaces::default();
        surfaces.apply([overlay()], &mut Recorder::default());

        let mut host = Recorder::default();
        let as_panel = SurfaceSpec {
            role: SurfaceRole::Panel,
            ..overlay()
        };
        surfaces.apply([as_panel], &mut host);
        assert_eq!(host.0, [Call::Recreate(OVERLAY)]);
    }

    #[test]
    fn regions_reach_the_host_only_when_they_change() {
        let mut surfaces = Surfaces::default();
        surfaces.apply([overlay()], &mut Recorder::default());

        let mut host = Recorder::default();
        let first = regions(&[(OVERLAY, &[rect(0, 5)])]);
        assert!(surfaces.set_regions(&first, &mut host));
        assert!(!surfaces.set_regions(&first, &mut host));
        assert_eq!(host.0, [Call::Region(OVERLAY, vec![rect(0, 5)])]);
    }

    #[test]
    fn regions_are_normalized_before_comparing() {
        let mut surfaces = Surfaces::default();
        surfaces.apply([overlay()], &mut Recorder::default());

        let mut host = Recorder::default();
        surfaces.set_regions(&regions(&[(OVERLAY, &[rect(9, 1), rect(0, 5)])]), &mut host);
        let shuffled = regions(&[(OVERLAY, &[rect(0, 5), rect(3, 0), rect(9, 1), rect(0, 5)])]);
        assert!(!surfaces.set_regions(&shuffled, &mut host));
        assert_eq!(
            host.0,
            [Call::Region(OVERLAY, vec![rect(0, 5), rect(9, 1)])]
        );
    }

    #[test]
    fn missing_regions_clear_a_surface() {
        let mut surfaces = Surfaces::default();
        surfaces.apply([overlay()], &mut Recorder::default());
        surfaces.set_regions(
            &regions(&[(OVERLAY, &[rect(0, 5)])]),
            &mut Recorder::default(),
        );

        let mut host = Recorder::default();
        assert!(surfaces.set_regions(&BTreeMap::new(), &mut host));
        assert_eq!(host.0, [Call::Region(OVERLAY, Vec::new())]);
    }

    #[test]
    fn interactive_surfaces_keep_regions_for_a_later_mode_switch() {
        let mut surfaces = Surfaces::default();
        surfaces.apply([panel(true)], &mut Recorder::default());

        let mut host = Recorder::default();
        assert!(surfaces.set_regions(&regions(&[(PANEL, &[rect(0, 5)])]), &mut host));
        assert_eq!(host.0, []);
        assert_eq!(surfaces.region(PANEL), Some([rect(0, 5)].as_slice()));

        let regions_mode = SurfaceSpec {
            input: InputMode::Regions,
            ..panel(true)
        };
        surfaces.apply([regions_mode], &mut host);
        assert_eq!(
            host.0,
            [
                Call::Update(SurfaceUpdate {
                    id: PANEL,
                    placement: None,
                    input: Some(InputMode::Regions),
                    keyboard: None,
                    visible: None,
                }),
                Call::Region(PANEL, vec![rect(0, 5)]),
            ]
        );
    }

    #[test]
    fn regions_of_unknown_surfaces_are_ignored() {
        let mut surfaces = Surfaces::default();
        let mut host = Recorder::default();
        assert!(!surfaces.set_regions(&regions(&[(OVERLAY, &[rect(0, 5)])]), &mut host));
        assert_eq!(host.0, []);
    }
}
