//! Values of the style actions an edit writes and a label preview reads
//!
//! Ranges and names follow the public item filter reference, so a value of
//! these types is always valid on its action line.

use std::fmt;

use thiserror::Error;

/// A style value outside what the reference allows
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum ValueError {
    #[error("font size {0} is outside 1 to 45")]
    FontSize(u8),
    #[error("alert sound {0} is outside 1 to 16")]
    SoundId(u8),
    #[error("volume {0} is outside 0 to 300")]
    Volume(u16),
    #[error("`{0}` cannot name a sound file")]
    SoundFile(String),
}

/// Whether text fits between quotes on one line
pub(super) fn is_quotable(text: &str) -> bool {
    !text.trim().is_empty() && !text.contains(|c: char| c == '"' || c.is_control())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    /// `None` leaves the action's default: 240 for backgrounds, else 255
    pub alpha: Option<u8>,
}

impl Color {
    #[must_use]
    pub const fn rgb(red: u8, green: u8, blue: u8) -> Self {
        Self {
            red,
            green,
            blue,
            alpha: None,
        }
    }

    #[must_use]
    pub const fn with_alpha(mut self, alpha: u8) -> Self {
        self.alpha = Some(alpha);
        self
    }

    pub(super) fn parse<'a>(mut args: impl Iterator<Item = &'a str>) -> Option<Self> {
        let mut channel = || args.next().map(|arg| arg.parse::<u8>().ok());
        let color = Self::rgb(channel()??, channel()??, channel()??);
        match channel() {
            None => Some(color),
            Some(alpha) => Some(color.with_alpha(alpha?)),
        }
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} {}", self.red, self.green, self.blue)?;
        self.alpha.map_or(Ok(()), |alpha| write!(f, " {alpha}"))
    }
}

macro_rules! ranged {
    ($($(#[$doc:meta])* $name:ident($int:ty): $range:expr;)*) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name($int);

        impl $name {
            /// # Errors
            /// Returns [`ValueError`] outside the range the reference gives
            pub fn new(value: $int) -> Result<Self, ValueError> {
                if $range.contains(&value) {
                    Ok(Self(value))
                } else {
                    Err(ValueError::$name(value))
                }
            }

            #[must_use]
            pub const fn get(self) -> $int {
                self.0
            }

            pub(super) fn parse(text: &str) -> Option<Self> {
                Self::new(text.parse().ok()?).ok()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    )*};
}

ranged! {
    /// Label text size, 1 to 45
    FontSize(u8): 1..=45;
    /// Built-in alert sound, 1 to 16
    SoundId(u8): 1..=16;
    /// Sound volume, 0 to 300
    Volume(u16): 0..=300;
}

macro_rules! names {
    ($($(#[$doc:meta])* $name:ident { $($variant:ident),* $(,)? })*) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $($variant,)*
        }

        impl $name {
            /// Every value, in reference order
            pub const ALL: &[Self] = &[$(Self::$variant,)*];

            /// Name as the reference spells it
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => stringify!($variant),)*
                }
            }

            pub(super) fn parse(text: &str) -> Option<Self> {
                Self::ALL
                    .iter()
                    .copied()
                    .find(|value| value.name().eq_ignore_ascii_case(text))
            }
        }
    )*};
}

names! {
    /// Colour of minimap icons and beams
    EffectColor {
        Red, Green, Blue, Brown, White, Yellow, Cyan, Grey, Orange, Pink, Purple,
    }

    IconShape {
        Circle, Diamond, Hexagon, Square, Star, Triangle, Cross, Moon, Raindrop,
        Kite, Pentagon, UpsideDownHouse,
    }
}

/// Minimap icon size; the file writes 0 for the largest
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IconSize {
    Large,
    Medium,
    Small,
}

impl IconSize {
    const fn code(self) -> &'static str {
        match self {
            Self::Large => "0",
            Self::Medium => "1",
            Self::Small => "2",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        [Self::Large, Self::Medium, Self::Small]
            .into_iter()
            .find(|size| size.code() == text)
    }
}

/// `MinimapIcon 0 Red Star`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MinimapIcon {
    pub size: IconSize,
    pub color: EffectColor,
    pub shape: IconShape,
}

impl MinimapIcon {
    pub(super) const OFF: &str = "-1";

    pub(super) fn parse<'a>(mut args: impl Iterator<Item = &'a str>) -> Option<Self> {
        Some(Self {
            size: IconSize::parse(args.next()?)?,
            color: EffectColor::parse(args.next()?)?,
            shape: IconShape::parse(args.next()?)?,
        })
    }
}

impl fmt::Display for MinimapIcon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (size, color, shape) = (self.size.code(), self.color.name(), self.shape.name());
        write!(f, "{size} {color} {shape}")
    }
}

/// `PlayEffect Red Temp`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Beam {
    pub color: EffectColor,
    /// Shown only while the item drops
    pub temporary: bool,
}

impl Beam {
    const TEMPORARY: &str = "Temp";

    pub(super) fn parse<'a>(mut args: impl Iterator<Item = &'a str>) -> Option<Self> {
        let color = EffectColor::parse(args.next()?)?;
        let temporary = match args.next() {
            None => false,
            Some(arg) if arg.eq_ignore_ascii_case(Self::TEMPORARY) => true,
            Some(_) => return None,
        };
        Some(Self { color, temporary })
    }
}

impl fmt::Display for Beam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.color.name())?;
        if self.temporary {
            write!(f, " {}", Self::TEMPORARY)?;
        }
        Ok(())
    }
}

/// `None` turns beams and both kinds of sound off
pub(super) const OFF: &str = "None";

pub(super) const fn is_off(text: &str) -> bool {
    text.eq_ignore_ascii_case(OFF)
}

fn write_volume(f: &mut fmt::Formatter<'_>, volume: Option<Volume>) -> fmt::Result {
    volume.map_or(Ok(()), |volume| write!(f, " {volume}"))
}

/// An optional volume after the sound; an invalid one spoils the line
fn parse_volume(arg: Option<&str>) -> Result<Option<Volume>, ()> {
    arg.map(|arg| Volume::parse(arg).ok_or(())).transpose()
}

/// `PlayAlertSound 6 300`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AlertSound {
    pub id: SoundId,
    /// `None` leaves the default, 50
    pub volume: Option<Volume>,
    /// Played from the item's place in the world: `PlayAlertSoundPositional`
    pub positional: bool,
}

impl AlertSound {
    pub(super) fn parse<'a>(
        mut args: impl Iterator<Item = &'a str>,
        positional: bool,
    ) -> Option<Self> {
        Some(Self {
            id: SoundId::parse(args.next()?)?,
            volume: parse_volume(args.next()).ok()?,
            positional,
        })
    }
}

impl fmt::Display for AlertSound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.id.fmt(f)?;
        write_volume(f, self.volume)
    }
}

/// File name or path of a custom sound, or several joined by `;`
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SoundFile(String);

impl SoundFile {
    /// # Errors
    /// Returns [`ValueError::SoundFile`] for blank text, text with a quote or
    /// control character, and `None`, which the game reads as "no sound"
    pub fn new(file: impl Into<String>) -> Result<Self, ValueError> {
        let file = file.into();
        if is_quotable(&file) && !is_off(&file) {
            Ok(Self(file))
        } else {
            Err(ValueError::SoundFile(file))
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// `CustomAlertSound "drop.mp3" 200`
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CustomSound {
    pub file: SoundFile,
    /// `None` leaves the default, 100
    pub volume: Option<Volume>,
    /// Falls back to the alert sound when the file is missing:
    /// `CustomAlertSoundOptional`
    pub optional: bool,
}

impl CustomSound {
    pub(super) fn parse<'a>(
        mut args: impl Iterator<Item = &'a str>,
        optional: bool,
    ) -> Option<Self> {
        Some(Self {
            file: SoundFile::new(args.next()?).ok()?,
            volume: parse_volume(args.next()).ok()?,
            optional,
        })
    }
}

impl fmt::Display for CustomSound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "\"{}\"", self.file.as_str())?;
        write_volume(f, self.volume)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_outside_the_reference_are_refused() {
        assert_eq!(FontSize::new(0), Err(ValueError::FontSize(0)));
        assert_eq!(FontSize::new(46), Err(ValueError::FontSize(46)));
        assert_eq!(SoundId::new(17), Err(ValueError::SoundId(17)));
        assert_eq!(Volume::new(301), Err(ValueError::Volume(301)));
        for file in ["", " ", "a\"b", "a\nb", "none"] {
            assert!(SoundFile::new(file).is_err(), "{file:?}");
        }
    }

    #[test]
    fn written_values_read_back() {
        let icon = MinimapIcon {
            size: IconSize::Small,
            color: EffectColor::Grey,
            shape: IconShape::UpsideDownHouse,
        };
        let text = icon.to_string();
        assert_eq!(text, "2 Grey UpsideDownHouse");
        assert_eq!(MinimapIcon::parse(text.split(' ')), Some(icon));

        let color = Color::rgb(1, 20, 255).with_alpha(0);
        assert_eq!(color.to_string(), "1 20 255 0");
        assert_eq!(Color::parse("1 20 255 0".split(' ')), Some(color));
        assert_eq!(Color::parse("1 20 255 x".split(' ')), None);
        assert_eq!(Color::parse("1 20".split(' ')), None);

        let beam = Beam {
            color: EffectColor::Cyan,
            temporary: true,
        };
        assert_eq!(beam.to_string(), "Cyan Temp");
        assert_eq!(Beam::parse("cyan temp".split(' ')), Some(beam));
        assert_eq!(Beam::parse("Cyan Forever".split(' ')), None);
    }
}
