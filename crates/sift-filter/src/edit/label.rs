//! Label style a filter gives an item, for the UI to draw

use crate::{
    edit::style::{AlertSound, Beam, Color, CustomSound, FontSize, MinimapIcon, is_off},
    keyword::{Action, Keyword, Visibility},
    matcher::Verdict,
    syntax::{Block, Rule},
};

/// How the game draws and announces an item
///
/// `None` means no block set the value, so the game's own default applies.
/// The reference does not give those defaults, and they depend on the item's
/// rarity; the UI chooses what to draw. Colours always carry their alpha.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabelStyle {
    /// [`Visibility::Minimal`] draws the smallest label on a transparent
    /// background
    pub visibility: Visibility,
    pub text: Option<Color>,
    pub border: Option<Color>,
    pub background: Option<Color>,
    pub font_size: Option<FontSize>,
    pub minimap_icon: Option<MinimapIcon>,
    pub beam: Option<Beam>,
    /// Built-in sound; with a [`LabelStyle::custom_sound`] only its fallback
    pub alert_sound: Option<AlertSound>,
    pub custom_sound: Option<CustomSound>,
}

impl LabelStyle {
    const fn new(visibility: Visibility) -> Self {
        Self {
            visibility,
            text: None,
            border: None,
            background: None,
            font_size: None,
            minimap_icon: None,
            beam: None,
            alert_sound: None,
            custom_sound: None,
        }
    }

    /// Lay a block over the style so far: its actions win, others stay
    fn apply(&mut self, block: Block<'_>) {
        self.visibility = block.visibility();
        for rule in block.rules().filter(Rule::is_valid) {
            if let Keyword::Action(action) = rule.keyword() {
                self.action(action, rule);
            }
        }
    }

    fn action(&mut self, action: Action, rule: Rule<'_>) {
        let args = rule.args();
        let first = args.clone().next().unwrap_or_default();
        match action {
            Action::SetTextColor => set(&mut self.text, color(args, 255)),
            Action::SetBorderColor => set(&mut self.border, color(args, 255)),
            Action::SetBackgroundColor => set(&mut self.background, color(args, 240)),
            Action::SetFontSize => set(&mut self.font_size, FontSize::parse(first)),
            Action::MinimapIcon if first == MinimapIcon::OFF => self.minimap_icon = None,
            Action::MinimapIcon => set(&mut self.minimap_icon, MinimapIcon::parse(args)),
            Action::PlayEffect if is_off(first) => self.beam = None,
            Action::PlayEffect => set(&mut self.beam, Beam::parse(args)),
            Action::PlayAlertSound | Action::PlayAlertSoundPositional if is_off(first) => {
                self.alert_sound = None;
            }
            Action::PlayAlertSound => set(&mut self.alert_sound, AlertSound::parse(args, false)),
            Action::PlayAlertSoundPositional => {
                set(&mut self.alert_sound, AlertSound::parse(args, true));
            }
            Action::CustomAlertSound | Action::CustomAlertSoundOptional if is_off(first) => {
                self.custom_sound = None;
            }
            Action::CustomAlertSound => {
                set(&mut self.custom_sound, CustomSound::parse(args, false));
            }
            Action::CustomAlertSoundOptional => {
                set(&mut self.custom_sound, CustomSound::parse(args, true));
            }
            _ => {}
        }
    }
}

/// Values the reference does not know leave the earlier value
fn set<T>(slot: &mut Option<T>, value: Option<T>) {
    if value.is_some() {
        *slot = value;
    }
}

fn color<'a>(args: impl Iterator<Item = &'a str>, default_alpha: u8) -> Option<Color> {
    let color = Color::parse(args)?;
    Some(color.with_alpha(color.alpha.unwrap_or(default_alpha)))
}

impl Block<'_> {
    /// Style this block sets by itself, without earlier `Continue` blocks
    #[must_use]
    pub fn label(&self) -> LabelStyle {
        let mut label = LabelStyle::new(self.visibility());
        label.apply(*self);
        label
    }
}

impl Verdict<'_> {
    /// Label the game draws for the item; `None` when the verdict is unknown
    ///
    /// Matching `Continue` blocks apply in file order, then the deciding
    /// block; a later block wins for each value it sets. The reference does
    /// not say which of two equal actions in one block wins; Sift reads the
    /// last one.
    #[must_use]
    pub fn label(&self) -> Option<LabelStyle> {
        match self {
            Self::Matched { block, continued } => {
                let mut label = LabelStyle::new(block.visibility());
                for block in continued.iter().chain([block]) {
                    label.apply(*block);
                }
                Some(label)
            }
            Self::Unmatched => Some(LabelStyle::new(Visibility::Show)),
            Self::Unknown { .. } => None,
        }
    }
}
