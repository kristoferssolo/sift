//! Content with a glow behind it, such as an item name's halo
use crate::{
    Element,
    glow::Glow,
    gpu,
    theme::SiftTheme,
    widget::decorated::{Decorated, Decoration},
};
use iced::{Rectangle, Renderer, widget::container};

impl Decoration for Glow {
    fn draw(&self, renderer: &mut Renderer, _theme: &SiftTheme, bounds: Rectangle) {
        gpu::draw(renderer, *self, bounds);
    }
}

/// `content` padded by the glow's blur, with the glow behind it
pub fn glowing<'a, Message: 'a>(
    glow: Glow,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Decorated::new(container(content).padding(glow.blur), glow).into()
}
