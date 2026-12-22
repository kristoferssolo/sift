//! Rule classes
use crate::theme::{SiftTheme, color};
use iced::widget::rule::{Catalog, FillMode, Style};

/// The colour of a divider line
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RuleClass {
    /// A quiet hairline in the frame colour, as between mod rows
    #[default]
    Frame,
    /// A lighter divider in the frame highlight colour
    Highlight,
    /// A divider in the accent colour
    Accent,
}

impl Catalog for SiftTheme {
    type Class<'a> = RuleClass;

    fn default<'a>() -> Self::Class<'a> {
        RuleClass::default()
    }

    fn style(&self, class: &Self::Class<'_>) -> Style {
        let c = &self.tokens.color;
        let token = match class {
            RuleClass::Frame => c.frame,
            RuleClass::Highlight => c.frame_highlight,
            RuleClass::Accent => c.accent,
        };
        Style {
            color: color(token),
            radius: self.tokens.radius.none.0.into(),
            fill_mode: FillMode::Full,
            snap: true,
        }
    }
}
