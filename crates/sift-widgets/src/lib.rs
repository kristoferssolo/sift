//! Layer 4 custom iced widgets, wgpu primitives and the `SiftTheme` catalogs
//!
//! - [`ornament`]: atlas-textured 9-slice frames and separators
//! - [`glow`]: Gaussian halos
//! - [`widget`]: panels, separators, glowing content and the tracked [`widget::Label`]
//! - [`fonts`]: the bundled OFL faces and their roles
pub mod atlas;
pub mod fonts;
pub mod geometry;
pub mod glow;
pub mod gpu;
pub mod ornament;
pub mod theme;
pub mod widget;

use iced::advanced::{Layout, Renderer as _, Widget, layout, mouse, renderer, widget::Tree};
use iced::{Color, Length, Rectangle, Renderer, Size, Theme};

/// An element styled by [`theme::SiftTheme`] on iced's wgpu renderer
pub type Element<'a, Message> = iced::Element<'a, Message, theme::SiftTheme, Renderer>;

pub struct Marker(pub Color);

impl<Message> Widget<Message, Theme, Renderer> for Marker {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(8.0), Length::Fixed(8.0))
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let size = <Self as Widget<Message, Theme, Renderer>>::size(self);
        layout::Node::new(limits.resolve(size.width, size.height, Size::ZERO))
    }
    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        renderer.fill_quad(
            renderer::Quad {
                bounds: layout.bounds(),
                ..Default::default()
            },
            self.0,
        );
    }
}
