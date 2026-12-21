//! Layer 4 custom iced widgets and the `SiftTheme` catalogs
pub mod theme;

use iced::advanced::{Layout, Renderer as _, Widget, layout, mouse, renderer, widget::Tree};
use iced::{Color, Length, Rectangle, Renderer, Size, Theme};
// Enable PNG and WebP decoding for iced's shared image dependency
use image as _;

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
