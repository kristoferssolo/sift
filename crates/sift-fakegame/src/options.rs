//! Command-line options and the item texts the fake game copies
use std::fmt;

/// What a basic copy (Ctrl+C) puts on the clipboard
///
/// Written for Sift in the shape of a game item copy; no game text is
/// reproduced.
pub const BASIC_ITEM: &str = "Item Class: Rings\r\n\
Rarity: Rare\r\n\
Fakegame Loop\r\n\
Iron Ring\r\n\
--------\r\n\
Item Level: 42\r\n\
--------\r\n\
+12 to maximum Life\r\n";

/// What an advanced copy (Ctrl+Alt+C) puts on the clipboard
pub const ADVANCED_ITEM: &str = "Item Class: Rings\r\n\
Rarity: Rare\r\n\
Fakegame Loop\r\n\
Iron Ring\r\n\
--------\r\n\
Item Level: 42\r\n\
--------\r\n\
{ Prefix Modifier \"Hale\" (Tier: 9) }\r\n\
+12(10-19) to maximum Life\r\n";

/// How the fake game behaves
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// The window title, "Path of Exile" unless given
    pub title: String,
    /// The window class; tests use another class for a non-game window
    pub class: String,
    /// Delay between the copy key and the clipboard write
    pub latency_ms: u32,
    /// Window position and size in physical pixels
    pub rect: [i32; 4],
}

impl Default for Options {
    fn default() -> Self {
        Self {
            title: "Path of Exile".into(),
            class: "POEWindowClass".into(),
            latency_ms: 0,
            rect: [100, 100, 800, 600],
        }
    }
}

/// Why the arguments were refused
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageError(pub String);

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}\nusage: sift-fakegame [--title T] [--class C] [--latency MS] [--rect X,Y,W,H]",
            self.0
        )
    }
}

impl Options {
    /// Parses `--title`, `--class`, `--latency` and `--rect`
    ///
    /// # Errors
    ///
    /// Returns [`UsageError`] for an unknown flag, a missing value or a
    /// malformed number.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, UsageError> {
        let mut options = Self::default();
        let mut args = args.into_iter();
        while let Some(flag) = args.next() {
            let value = args
                .next()
                .ok_or_else(|| UsageError(format!("{flag} needs a value")))?;
            match flag.as_str() {
                "--title" => options.title = value,
                "--class" => options.class = value,
                "--latency" => options.latency_ms = number(&flag, &value)?,
                "--rect" => options.rect = rect(&value)?,
                _ => return Err(UsageError(format!("unknown flag {flag}"))),
            }
        }
        Ok(options)
    }
}

fn number<T: std::str::FromStr>(flag: &str, value: &str) -> Result<T, UsageError> {
    value
        .parse()
        .map_err(|_| UsageError(format!("{flag} takes a number, not {value}")))
}

fn rect(value: &str) -> Result<[i32; 4], UsageError> {
    let parts: Vec<i32> = value
        .split(',')
        .map(|part| number("--rect", part))
        .collect::<Result<_, _>>()?;
    parts
        .try_into()
        .map_err(|_| UsageError(format!("--rect takes X,Y,W,H, not {value}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options, UsageError> {
        Options::parse(args.iter().map(ToString::to_string))
    }

    #[test]
    fn defaults_look_like_the_first_game() {
        assert_eq!(parse(&[]), Ok(Options::default()));
        assert_eq!(Options::default().class, "POEWindowClass");
    }

    #[test]
    fn every_flag_is_read() {
        let options = parse(&[
            "--title",
            "Path of Exile 2",
            "--latency",
            "120",
            "--rect",
            "-10,20,640,480",
            "--class",
            "Notepad",
        ])
        .unwrap();
        assert_eq!(options.title, "Path of Exile 2");
        assert_eq!(options.latency_ms, 120);
        assert_eq!(options.rect, [-10, 20, 640, 480]);
        assert_eq!(options.class, "Notepad");
    }

    #[test]
    fn bad_arguments_are_refused() {
        assert!(parse(&["--title"]).is_err());
        assert!(parse(&["--latency", "soon"]).is_err());
        assert!(parse(&["--rect", "1,2,3"]).is_err());
        assert!(parse(&["--fullscreen", "yes"]).is_err());
    }

    #[test]
    fn the_advanced_copy_adds_modifier_headers() {
        assert!(ADVANCED_ITEM.contains("{ Prefix Modifier"));
        assert!(!BASIC_ITEM.contains('{'));
    }
}
