//! Typed token values parsed from TOML
use color_eyre::eyre::{Result, WrapErr, bail, ensure, eyre};
use serde::Deserialize;
use toml::Value as Raw;

/// An RGBA colour with 8-bit channels
pub(super) type Rgba = [u8; 4];

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Value {
    Color(Rgba),
    Px(f64),
    Em(f64),
    Percent(f64),
    Millis(u64),
    Number(f64),
    Weight(u16),
    FontStack(Vec<String>),
    Easing([f64; 4]),
    Shadow(Shadow),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shadow {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) blur: f64,
    pub(super) color: Rgba,
}

/// The value type of a token; both games must agree on it for per-game tokens
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Color,
    Px,
    Em,
    Percent,
    Duration,
    Number,
    Weight,
    FontStack,
    Easing,
    Shadow,
}

impl Kind {
    /// The `sift-theme` type that holds this kind
    pub(super) const fn rust_type(self) -> &'static str {
        match self {
            Self::Color => "Color",
            Self::Px => "Px",
            Self::Em => "Em",
            Self::Percent => "Percent",
            Self::Duration => "Duration",
            Self::Number => "f32",
            Self::Weight => "FontWeight",
            Self::FontStack => "FontStack",
            Self::Easing => "CubicBezier",
            Self::Shadow => "Shadow",
        }
    }

    /// Whether the Rust type implements `Eq`, so generated structs can derive it
    pub(super) const fn is_eq(self) -> bool {
        matches!(
            self,
            Self::Color | Self::Duration | Self::Weight | Self::FontStack
        )
    }
}

impl Value {
    pub(super) const fn kind(&self) -> Kind {
        match self {
            Self::Color(_) => Kind::Color,
            Self::Px(_) => Kind::Px,
            Self::Em(_) => Kind::Em,
            Self::Percent(_) => Kind::Percent,
            Self::Millis(_) => Kind::Duration,
            Self::Number(_) => Kind::Number,
            Self::Weight(_) => Kind::Weight,
            Self::FontStack(_) => Kind::FontStack,
            Self::Easing(_) => Kind::Easing,
            Self::Shadow(_) => Kind::Shadow,
        }
    }
}

impl TryFrom<Raw> for Value {
    type Error = color_eyre::Report;

    fn try_from(raw: Raw) -> Result<Self> {
        match raw {
            Raw::String(text) => parse_text(&text),
            Raw::Integer(weight) => parse_weight(weight),
            Raw::Float(number) => finite(number).map(Self::Number),
            Raw::Array(items) => parse_array(items),
            Raw::Table(table) => parse_shadow(Raw::Table(table)),
            other => bail!("unsupported value {other}"),
        }
    }
}

fn finite(number: f64) -> Result<f64> {
    ensure!(number.is_finite(), "{number} is not a finite number");
    Ok(number)
}

fn parse_number(text: &str) -> Result<f64> {
    let number: f64 = text
        .parse()
        .wrap_err_with(|| format!("{text:?} is not a number"))?;
    finite(number)
}

fn parse_text(text: &str) -> Result<Value> {
    if let Some(hex) = text.strip_prefix('#') {
        return parse_color(hex).map(Value::Color);
    }
    let unit_start = text
        .find(|c: char| c.is_ascii_alphabetic() || c == '%')
        .ok_or_else(|| eyre!("{text:?} has no unit; write a number for unitless values"))?;
    let (number, unit) = text
        .split_at_checked(unit_start)
        .ok_or_else(|| eyre!("{text:?} has no unit"))?;
    match unit {
        "px" => parse_number(number).map(Value::Px),
        "em" => parse_number(number).map(Value::Em),
        "%" => parse_number(number).map(Value::Percent),
        "ms" => number
            .parse()
            .map(Value::Millis)
            .wrap_err_with(|| format!("{text:?} is not a whole number of milliseconds")),
        _ => bail!("{text:?} has unknown unit {unit:?}; expected px, em, % or ms"),
    }
}

pub(super) fn parse_color(hex: &str) -> Result<Rgba> {
    ensure!(
        matches!(hex.len(), 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit()),
        "#{hex} is not #rrggbb or #rrggbbaa"
    );
    let channel = |at: usize| {
        hex.get(at..at.saturating_add(2))
            .map_or(Ok(u8::MAX), |pair| u8::from_str_radix(pair, 16))
    };
    Ok([channel(0)?, channel(2)?, channel(4)?, channel(6)?])
}

fn parse_weight(weight: i64) -> Result<Value> {
    let valid = u16::try_from(weight)
        .ok()
        .filter(|w| (100..=900).contains(w) && w.checked_rem(100) == Some(0));
    valid
        .map(Value::Weight)
        .ok_or_else(|| eyre!("font weight {weight} is not 100 to 900 in steps of 100"))
}

fn parse_array(items: Vec<Raw>) -> Result<Value> {
    if items.iter().all(Raw::is_str) {
        let faces: Vec<String> = items
            .into_iter()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect();
        ensure!(!faces.is_empty(), "a font stack needs at least one face");
        ensure!(
            faces
                .iter()
                .all(|face| !face.trim().is_empty() && !face.contains(['"', '\\'])),
            "font faces must be non-empty and contain no quotes or backslashes"
        );
        return Ok(Value::FontStack(faces));
    }
    let numbers = items
        .iter()
        .map(|item| match item {
            Raw::Float(number) => finite(*number),
            Raw::Integer(number) => i32::try_from(*number)
                .map(f64::from)
                .wrap_err("easing value out of range"),
            other => bail!("expected a number in an easing, found {other}"),
        })
        .collect::<Result<Vec<_>>>()?;
    let points: [f64; 4] = numbers
        .try_into()
        .map_err(|_| eyre!("an easing needs exactly four numbers: [x1, y1, x2, y2]"))?;
    let [x1, _, x2, _] = points;
    ensure!(
        (0.0..=1.0).contains(&x1) && (0.0..=1.0).contains(&x2),
        "easing x coordinates must be between 0 and 1"
    );
    Ok(Value::Easing(points))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawShadow {
    x: String,
    y: String,
    blur: String,
    color: String,
}

fn px(text: &str) -> Result<f64> {
    match parse_text(text)? {
        Value::Px(px) => Ok(px),
        _ => bail!("{text:?} must be a px length"),
    }
}

fn parse_shadow(raw: Raw) -> Result<Value> {
    let shadow: RawShadow = raw
        .try_into()
        .wrap_err("a shadow is { x, y, blur, color }")?;
    let color = shadow
        .color
        .strip_prefix('#')
        .ok_or_else(|| eyre!("shadow colour must start with #"))?;
    let blur = px(&shadow.blur)?;
    ensure!(blur >= 0.0, "shadow blur must not be negative");
    Ok(Value::Shadow(Shadow {
        x: px(&shadow.x)?,
        y: px(&shadow.y)?,
        blur,
        color: parse_color(color)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(source: &str) -> Result<Value> {
        let table: toml::Table = toml::from_str(&format!("v = {source}"))?;
        Value::try_from(table["v"].clone())
    }

    #[test]
    fn parses_every_kind() {
        let cases = [
            ("\"#c8c8c8\"", Value::Color([200, 200, 200, 255])),
            ("\"#000000b3\"", Value::Color([0, 0, 0, 179])),
            ("\"-6px\"", Value::Px(-6.0)),
            ("\"-0.08em\"", Value::Em(-0.08)),
            ("\"18%\"", Value::Percent(18.0)),
            ("\"90ms\"", Value::Millis(90)),
            ("600", Value::Weight(600)),
            ("1.28", Value::Number(1.28)),
            (
                "[\"EB Garamond\", \"serif\"]",
                Value::FontStack(vec!["EB Garamond".into(), "serif".into()]),
            ),
            ("[0.2, 0, 0.0, 1]", Value::Easing([0.2, 0.0, 0.0, 1.0])),
            (
                "{ x = \"0px\", y = \"14px\", blur = \"40px\", color = \"#000000b3\" }",
                Value::Shadow(Shadow {
                    x: 0.0,
                    y: 14.0,
                    blur: 40.0,
                    color: [0, 0, 0, 179],
                }),
            ),
        ];
        for (source, expected) in cases {
            assert_eq!(parse(source).unwrap(), expected, "{source}");
        }
    }

    #[test]
    fn rejects_malformed_values() {
        for source in [
            "\"#c8c8c\"",
            "\"#gggggg\"",
            "\"12\"",
            "\"12pt\"",
            "\"1.5ms\"",
            "\"pxpx\"",
            "450",
            "1000",
            "[]",
            "[\"\"]",
            "[\"Bad \\\"Face\\\"\"]",
            "[0.2, 0, 0]",
            "[1.2, 0, 0, 1]",
            "[\"serif\", 1]",
            "{ x = \"0px\", y = \"1px\", blur = \"-1px\", color = \"#000000\" }",
            "{ x = \"0em\", y = \"1px\", blur = \"1px\", color = \"#000000\" }",
            "{ x = \"0px\", y = \"1px\", blur = \"1px\", color = \"#000000\", z = 1 }",
            "true",
        ] {
            assert!(parse(source).is_err(), "{source} should be rejected");
        }
    }
}
