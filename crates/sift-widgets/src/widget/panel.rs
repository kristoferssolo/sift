//! The List panel: a flat surface with elevation and no frame art
use crate::theme::{ContainerClass, SiftTheme};
use iced::{
    Padding, Renderer,
    widget::{Container, Rule, container, rule},
};

/// The padding of a panel, from the density tokens
#[must_use]
pub fn padding(theme: &SiftTheme) -> Padding {
    let density = &theme.tokens().density;
    Padding::from([density.pad_y.0, density.pad_x.0])
}

/// A panel around `content`, padded by [`padding`]
///
/// The result is an ordinary container, so callers can change its padding,
/// for example to let a header band reach the panel's edges.
pub fn panel<'a, Message: 'a>(
    theme: &SiftTheme,
    content: impl Into<crate::Element<'a, Message>>,
) -> Container<'a, Message, SiftTheme, Renderer> {
    container(content)
        .padding(padding(theme))
        .class(ContainerClass::Panel)
}

/// A full-width hairline rule in the frame colour, as between mod rows
#[must_use]
pub fn hairline<'a>(theme: &SiftTheme) -> Rule<'a, SiftTheme> {
    rule::horizontal(theme.tokens().border.hairline.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sift_game::Game;

    #[test]
    fn panels_pad_by_the_density_tokens() {
        let theme = SiftTheme::new(Game::Poe2);
        let density = &theme.tokens().density;
        let padding = padding(&theme);
        assert!((padding.top - density.pad_y.0).abs() < f32::EPSILON);
        assert!((padding.left - density.pad_x.0).abs() < f32::EPSILON);
    }
}
