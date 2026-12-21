//! Interactive regions: the parts of a surface that take clicks
//!
//! Views wrap clickable content in [`interactive`] and each surface's root in
//! [`surface`]. The [`InteractiveRegions`] operation walks every surface's
//! widget tree and reports the bounds of its interactive content, so a shell
//! can make everything else click-through. This follows the custom-operation
//! approach `iced_exwlshell` uses for input regions; no code is shared.
use std::{any::Any, collections::BTreeMap};

use iced::{
    Element, Event, Length, Rectangle, Size, Task, Vector,
    advanced::{
        Clipboard, Layout, Renderer, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{
            Id, Operation, Tree, operate,
            operation::{Outcome, Scrollable},
            tree,
        },
    },
};
use sift_platform_api::{SurfaceId, SurfaceRect};

/// Interactive regions per surface, in surface-local logical pixels
pub type RegionMap = BTreeMap<SurfaceId, Vec<SurfaceRect>>;

/// What a [`Marked`] wrapper tells the [`InteractiveRegions`] operation
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marker {
    /// Everything below belongs to this surface
    Surface(SurfaceId),
    /// This content takes clicks
    Interactive,
}

/// Marks `content` as the root of one surface
///
/// Iced operates on every window in turn, so the root marker is how the
/// operation attributes regions to surfaces.
pub fn surface<'a, Message, Theme, R>(
    id: SurfaceId,
    content: impl Into<Element<'a, Message, Theme, R>>,
) -> Element<'a, Message, Theme, R>
where
    Message: 'a,
    Theme: 'a,
    R: Renderer + 'a,
{
    Element::new(Marked {
        content: content.into(),
        marker: Marker::Surface(id),
    })
}

/// Marks `content` as interactive: its bounds take clicks
pub fn interactive<'a, Message, Theme, R>(
    content: impl Into<Element<'a, Message, Theme, R>>,
) -> Element<'a, Message, Theme, R>
where
    Message: 'a,
    Theme: 'a,
    R: Renderer + 'a,
{
    Element::new(Marked {
        content: content.into(),
        marker: Marker::Interactive,
    })
}

/// A task that collects the interactive regions of every open surface
pub fn collect() -> Task<RegionMap> {
    operate(InteractiveRegions::default())
}

/// Widget operation that collects interactive regions per surface
///
/// Regions are where content appears, not where it is laid out: content
/// inside a scrollable is shifted by the scroll offset and clipped to the
/// visible viewport, and fully scrolled-out content reports nothing. A
/// surface root with no interactive content reports an empty region.
/// Interactive content outside any surface root is ignored.
#[derive(Debug, Default)]
pub struct InteractiveRegions {
    current: Option<SurfaceId>,
    viewport: Viewport,
    /// The viewport a scrollable reported for its children, entered by the
    /// traversal that follows it
    pending: Option<Viewport>,
    regions: RegionMap,
}

/// How the content being visited maps onto its surface
#[derive(Debug, Clone, Copy, Default)]
struct Viewport {
    /// Sum of the scroll offsets of every enclosing scrollable
    translation: Vector,
    /// The visible part of the surface; `None` is unclipped
    clip: Option<Rectangle>,
}

impl Viewport {
    /// The part of laid-out `bounds` that shows on the surface
    fn visible(self, bounds: Rectangle) -> Option<Rectangle> {
        let shown = Rectangle {
            x: bounds.x - self.translation.x,
            y: bounds.y - self.translation.y,
            ..bounds
        };
        self.clip
            .map_or(Some(shown), |clip| clip.intersection(&shown))
    }

    /// The viewport for the children of a scrollable at `bounds` scrolled by
    /// `translation`
    fn scrolled(self, bounds: Rectangle, translation: Vector) -> Self {
        Self {
            translation: Vector::new(
                self.translation.x + translation.x,
                self.translation.y + translation.y,
            ),
            // A scrollable that is itself clipped away hides all its content
            clip: Some(self.visible(bounds).unwrap_or_default()),
        }
    }
}

impl Operation<RegionMap> for InteractiveRegions {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<RegionMap>)) {
        let outer = self.viewport;
        if let Some(inner) = self.pending.take() {
            self.viewport = inner;
        }
        operate(self);
        self.viewport = outer;
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        _content_bounds: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.pending = Some(self.viewport.scrolled(bounds, translation));
    }

    fn custom(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn Any) {
        match state.downcast_ref::<Marker>() {
            Some(Marker::Surface(id)) => {
                self.current = Some(*id);
                self.viewport = Viewport::default();
                self.pending = None;
                self.regions.entry(*id).or_default();
            }
            Some(Marker::Interactive) => {
                let visible = self.viewport.visible(bounds);
                if let (Some(id), Some(visible)) = (self.current, visible) {
                    self.regions
                        .entry(id)
                        .or_default()
                        .push(enclosing_rect(visible));
                }
            }
            None => {}
        }
    }

    fn finish(&self) -> Outcome<RegionMap> {
        Outcome::Some(self.regions.clone())
    }
}

/// The smallest whole-pixel rectangle that contains `bounds`, so rounding
/// never shrinks a clickable area
fn enclosing_rect(bounds: Rectangle) -> SurfaceRect {
    let left = saturating_i32(bounds.x.floor());
    let top = saturating_i32(bounds.y.floor());
    let right = saturating_i32((bounds.x + bounds.width).ceil());
    let bottom = saturating_i32((bounds.y + bounds.height).ceil());
    SurfaceRect {
        x: left,
        y: top,
        width: if right > left {
            right.abs_diff(left)
        } else {
            0
        },
        height: if bottom > top {
            bottom.abs_diff(top)
        } else {
            0
        },
    }
}

#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "no TryFrom<f32> exists; a float-to-int `as` saturates and maps NaN to 0, which is the clamping wanted for whole layout pixels"
)]
const fn saturating_i32(value: f32) -> i32 {
    value as i32
}

/// Transparent wrapper that reports a [`Marker`] to operations and otherwise
/// behaves exactly like its content
struct Marked<'a, Message, Theme, R> {
    content: Element<'a, Message, Theme, R>,
    marker: Marker,
}

impl<Message, Theme, R> Widget<Message, Theme, R> for Marked<'_, Message, Theme, R>
where
    R: Renderer,
{
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &R, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &R,
        operation: &mut dyn Operation,
    ) {
        operation.custom(None, layout.bounds(), &mut self.marker);
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &R,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &R,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut R,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &R,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, R>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

// The tests lay out with iced's null renderer, which iced compiles only with
// debug assertions; test builds have them unless built in release
#[cfg(test)]
#[cfg(debug_assertions)]
mod tests {
    use std::sync::mpsc;

    use iced::{
        Theme,
        advanced::widget::operation,
        widget::{column, row, scrollable, space},
    };

    use iced::widget::scrollable::AbsoluteOffset;

    use super::*;

    /// iced's null renderer lays out without a GPU
    type TestElement<'a> = Element<'a, (), Theme, ()>;

    fn block(width: f32, height: f32) -> TestElement<'static> {
        space().width(width).height(height).into()
    }

    /// Lays out each surface's root, scrolls the scrollable with
    /// [`SCROLL_ID`] down by `offset` and runs the operation over all of
    /// them, the way iced runs it over every open window
    fn collect_from(surfaces: Vec<TestElement<'_>>, offset: f32) -> RegionMap {
        let (tx, rx) = mpsc::channel();
        let mut operation = operation::map(InteractiveRegions::default(), move |regions| {
            let _ = tx.send(regions);
        });
        let limits = layout::Limits::new(Size::ZERO, Size::new(800.0, 600.0));
        for mut root in surfaces {
            let mut tree = Tree::new(root.as_widget());
            let node = root.as_widget_mut().layout(&mut tree, &(), &limits);
            let mut scroll = operation::scrollable::scroll_to::<()>(
                Id::new(SCROLL_ID),
                AbsoluteOffset {
                    x: None,
                    y: Some(offset),
                },
            );
            root.as_widget_mut()
                .operate(&mut tree, Layout::new(&node), &(), &mut scroll);
            root.as_widget_mut()
                .operate(&mut tree, Layout::new(&node), &(), &mut operation);
        }
        assert!(matches!(operation.finish(), Outcome::Some(())));
        rx.recv().expect("operation reports its regions")
    }

    const OVERLAY: SurfaceId = SurfaceId(0);
    const PANEL: SurfaceId = SurfaceId(1);
    const SCROLL_ID: &str = "scroll";

    /// A 200 px tall scrollable viewport over 100 px of filler, a 30x40
    /// control and 500 px of filler
    fn scrolled_list() -> TestElement<'static> {
        surface(
            OVERLAY,
            scrollable(column![
                block(10.0, 100.0),
                interactive(block(30.0, 40.0)),
                block(10.0, 500.0),
            ])
            .id(SCROLL_ID)
            .height(200.0),
        )
    }

    fn overlay_region(regions: &RegionMap) -> &[SurfaceRect] {
        regions.get(&OVERLAY).map_or(&[], Vec::as_slice)
    }

    #[test]
    fn scrolled_content_reports_where_it_shows() {
        let regions = collect_from(vec![scrolled_list()], 80.0);
        assert_eq!(
            overlay_region(&regions),
            [SurfaceRect {
                x: 0,
                y: 20,
                width: 30,
                height: 40,
            }]
        );
    }

    #[test]
    fn content_partly_scrolled_out_is_clipped_to_the_viewport() {
        let regions = collect_from(vec![scrolled_list()], 120.0);
        assert_eq!(
            overlay_region(&regions),
            [SurfaceRect {
                x: 0,
                y: 0,
                width: 30,
                height: 20,
            }]
        );
    }

    #[test]
    fn content_scrolled_out_of_view_reports_nothing() {
        let regions = collect_from(vec![scrolled_list()], 300.0);
        assert_eq!(overlay_region(&regions), []);
    }

    #[test]
    fn interactive_bounds_are_reported_per_surface() {
        let overlay = surface(
            OVERLAY,
            column![block(10.0, 20.0), interactive(block(30.0, 40.0))],
        );
        let panel = surface(PANEL, row![interactive(block(5.0, 5.0)), block(50.0, 5.0)]);

        let regions = collect_from(vec![overlay, panel], 0.0);
        assert_eq!(
            regions,
            RegionMap::from([
                (
                    OVERLAY,
                    vec![SurfaceRect {
                        x: 0,
                        y: 20,
                        width: 30,
                        height: 40,
                    }],
                ),
                (
                    PANEL,
                    vec![SurfaceRect {
                        x: 0,
                        y: 0,
                        width: 5,
                        height: 5,
                    }],
                ),
            ])
        );
    }

    #[test]
    fn a_surface_without_interactive_content_reports_an_empty_region() {
        let regions = collect_from(vec![surface(OVERLAY, block(10.0, 10.0))], 0.0);
        assert_eq!(regions, RegionMap::from([(OVERLAY, Vec::new())]));
    }

    #[test]
    fn interactive_content_outside_a_surface_is_ignored() {
        let regions = collect_from(vec![interactive(block(10.0, 10.0))], 0.0);
        assert_eq!(regions, RegionMap::new());
    }

    #[test]
    fn fractional_bounds_round_outward() {
        let rect = enclosing_rect(Rectangle {
            x: 1.5,
            y: -0.25,
            width: 2.0,
            height: 1.0,
        });
        assert_eq!(
            rect,
            SurfaceRect {
                x: 1,
                y: -1,
                width: 3,
                height: 2,
            }
        );
    }

    #[test]
    fn non_finite_bounds_collapse_instead_of_panicking() {
        let rect = enclosing_rect(Rectangle {
            x: f32::NAN,
            y: 0.0,
            width: f32::INFINITY,
            height: -5.0,
        });
        assert!(rect.is_empty());
    }
}
