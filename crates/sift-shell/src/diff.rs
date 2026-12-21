//! Differences between two lists of surface specs
use std::collections::BTreeMap;

use sift_platform_api::{InputMode, KeyboardMode, SurfaceId, SurfacePlacement, SurfaceSpec};

/// One change a shell applies to move from the previous surfaces to the next
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SurfaceChange {
    /// A new surface
    Create(SurfaceSpec),
    /// A surface whose role changed, so the shell rebuilds it
    Recreate(SurfaceSpec),
    /// A surface whose properties changed in place
    Update(SurfaceUpdate),
    /// A surface the UI no longer declares
    Destroy(SurfaceId),
}

/// The properties of one surface that changed; `None` means unchanged
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceUpdate {
    pub id: SurfaceId,
    pub placement: Option<SurfacePlacement>,
    pub input: Option<InputMode>,
    pub keyboard: Option<KeyboardMode>,
    pub visible: Option<bool>,
}

impl SurfaceUpdate {
    /// The in-place update from `previous` to `next`, or `None` when nothing
    /// changed
    ///
    /// Both specs describe the same surface, and a role change is a
    /// [`SurfaceChange::Recreate`], so neither the id nor the role is
    /// compared.
    #[must_use]
    pub fn between(previous: &SurfaceSpec, next: &SurfaceSpec) -> Option<Self> {
        let update = Self {
            id: next.id,
            placement: changed(previous.placement, next.placement),
            input: changed(previous.input, next.input),
            keyboard: changed(previous.keyboard, next.keyboard),
            visible: changed(previous.visible, next.visible),
        };
        update.has_changes().then_some(update)
    }

    const fn has_changes(&self) -> bool {
        self.placement.is_some()
            || self.input.is_some()
            || self.keyboard.is_some()
            || self.visible.is_some()
    }
}

fn changed<T: Copy + PartialEq>(previous: T, next: T) -> Option<T> {
    (previous != next).then_some(next)
}

/// The changes that turn `previous` into `next`, in the order a shell applies
/// them
///
/// Creations and recreations come first and destructions last, so a shell
/// never closes its last surface while a replacement is on the way: dropping
/// the last surface can tear down the GPU device ([ADR 0013]). Within each
/// group the order follows the surface ids.
///
/// [ADR 0013]: https://github.com/kristoferssolo/sift/blob/main/docs/adr/0013-performance-budgets.md
#[must_use]
pub fn diff(
    previous: &BTreeMap<SurfaceId, SurfaceSpec>,
    next: &BTreeMap<SurfaceId, SurfaceSpec>,
) -> Vec<SurfaceChange> {
    let created = next
        .values()
        .filter_map(|spec| match previous.get(&spec.id) {
            None => Some(SurfaceChange::Create(*spec)),
            Some(old) if old.role != spec.role => Some(SurfaceChange::Recreate(*spec)),
            Some(_) => None,
        });
    let updated = next.values().filter_map(|spec| {
        previous
            .get(&spec.id)
            .filter(|old| old.role == spec.role)
            .and_then(|old| SurfaceUpdate::between(old, spec))
            .map(SurfaceChange::Update)
    });
    let destroyed = previous
        .keys()
        .filter(|id| !next.contains_key(id))
        .map(|id| SurfaceChange::Destroy(*id));
    created.chain(updated).chain(destroyed).collect()
}

#[cfg(test)]
mod tests {
    use sift_platform_api::{LogicalRect, SurfaceRole};

    use super::*;

    const fn spec(id: u32, role: SurfaceRole) -> SurfaceSpec {
        SurfaceSpec {
            id: SurfaceId(id),
            role,
            placement: SurfacePlacement::CoverGame,
            input: InputMode::Regions,
            keyboard: KeyboardMode::None,
            visible: true,
        }
    }

    fn set(specs: &[SurfaceSpec]) -> BTreeMap<SurfaceId, SurfaceSpec> {
        specs.iter().map(|spec| (spec.id, *spec)).collect()
    }

    #[test]
    fn identical_lists_need_no_changes() {
        let specs = set(&[spec(0, SurfaceRole::Overlay), spec(1, SurfaceRole::Panel)]);
        assert_eq!(diff(&specs, &specs), []);
    }

    #[test]
    fn update_carries_only_changed_properties() {
        let before = spec(1, SurfaceRole::Panel);
        let rect = LogicalRect {
            x: 10,
            y: 20,
            width: 300,
            height: 200,
        };
        let after = SurfaceSpec {
            placement: SurfacePlacement::GameRelative(rect),
            visible: false,
            ..before
        };
        assert_eq!(
            diff(&set(&[before]), &set(&[after])),
            [SurfaceChange::Update(SurfaceUpdate {
                id: SurfaceId(1),
                placement: Some(SurfacePlacement::GameRelative(rect)),
                input: None,
                keyboard: None,
                visible: Some(false),
            })]
        );
    }

    #[test]
    fn role_change_recreates_the_surface() {
        let before = set(&[spec(0, SurfaceRole::Overlay)]);
        let after = set(&[spec(0, SurfaceRole::Panel)]);
        assert_eq!(
            diff(&before, &after),
            [SurfaceChange::Recreate(spec(0, SurfaceRole::Panel))]
        );
    }

    #[test]
    fn creations_come_before_destructions() {
        let before = set(&[spec(0, SurfaceRole::Overlay)]);
        let after = set(&[spec(1, SurfaceRole::Overlay)]);
        assert_eq!(
            diff(&before, &after),
            [
                SurfaceChange::Create(spec(1, SurfaceRole::Overlay)),
                SurfaceChange::Destroy(SurfaceId(0)),
            ]
        );
    }

    #[test]
    fn mixed_changes_are_grouped_by_kind() {
        let hidden = SurfaceSpec {
            visible: false,
            ..spec(1, SurfaceRole::Panel)
        };
        let before = set(&[spec(0, SurfaceRole::Overlay), spec(1, SurfaceRole::Panel)]);
        let after = set(&[hidden, spec(2, SurfaceRole::Panel)]);
        assert_eq!(
            diff(&before, &after),
            [
                SurfaceChange::Create(spec(2, SurfaceRole::Panel)),
                SurfaceChange::Update(SurfaceUpdate {
                    id: SurfaceId(1),
                    placement: None,
                    input: None,
                    keyboard: None,
                    visible: Some(false),
                }),
                SurfaceChange::Destroy(SurfaceId(0)),
            ]
        );
    }
}
