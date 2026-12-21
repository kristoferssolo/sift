//! Rust output: token structs in `schema.rs` and per-game constants in `values.rs`
use crate::codegen::{
    HEADER,
    model::{GAMES, GroupSchema, Token, Tokens},
    value::{Rgba, Value},
};
use color_eyre::eyre::{Result, ensure};
use sift_game::Game;
use std::{collections::BTreeSet, fmt::Write as _};

/// Rust keywords that are valid group names, with the field name used instead
const RENAMES: [(&str, &str); 2] = [("mod", "mods"), ("type", "typography")];

const KEYWORDS: [&str; 51] = [
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate",
    "do", "dyn", "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl",
    "in", "let", "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref",
    "return", "self", "static", "struct", "super", "trait", "true", "try", "type", "typeof",
    "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

/// The snake-case Rust field name of a group or token
fn field(name: &str) -> Result<String> {
    if let Some((_, renamed)) = RENAMES.iter().find(|(keyword, _)| *keyword == name) {
        return Ok((*renamed).to_owned());
    }
    let snake = name.replace('-', "_");
    ensure!(
        !KEYWORDS.contains(&snake.as_str()),
        "{name:?} is a Rust keyword; rename it or add a rename"
    );
    Ok(snake)
}

fn type_name(group: &str) -> String {
    let mut chars = group.chars();
    chars.next().map_or_else(String::new, |first| {
        format!("{}{}Tokens", first.to_ascii_uppercase(), chars.as_str())
    })
}

/// Imports for the value types the output uses, in rustfmt order
fn imports(kinds: &BTreeSet<&'static str>, schema: bool) -> String {
    let mut out = String::new();
    if kinds.contains("Duration") {
        out.push_str("use std::time::Duration;\n\n");
    }
    let mut names: Vec<&str> = kinds
        .iter()
        .copied()
        .filter(|name| !matches!(*name, "Duration" | "f32"))
        .collect();
    if schema {
        names.push("schema");
    }
    match names.as_slice() {
        [] => {}
        [single] => {
            let _ = writeln!(out, "use crate::{single};");
        }
        _ => {
            let _ = writeln!(out, "use crate::{{{}}};", names.join(", "));
        }
    }
    out
}

/// Fails when two names map to one Rust field, such as `mod` and `mods`
fn ensure_unique<'a>(scope: &str, names: impl Iterator<Item = &'a str>) -> Result<()> {
    let mut seen = BTreeSet::new();
    for name in names {
        let ident = field(name)?;
        ensure!(
            !seen.contains(&ident),
            "{scope}: {name:?} maps to the Rust field `{ident}`, which another name already uses"
        );
        seen.insert(ident);
    }
    Ok(())
}

pub(super) fn schema(tokens: &Tokens) -> Result<String> {
    let schema = tokens.schema();
    ensure_unique("groups", schema.iter().map(|group| group.name))?;
    for group in &schema {
        ensure_unique(group.name, group.fields.iter().map(|f| f.name))?;
    }
    let kinds = schema
        .iter()
        .flat_map(|group| group.fields.iter().map(|f| f.kind.rust_type()))
        .collect();
    let mut out = format!("{HEADER}\n{}", imports(&kinds, false));
    for group in &schema {
        render_struct(&mut out, group)?;
    }
    out.push_str("\n/// Every token for one game\n");
    out.push_str("#[derive(Clone, Debug, PartialEq)]\npub struct Tokens {\n");
    for group in &schema {
        let _ = writeln!(
            out,
            "    /// `--{}-*` tokens\n    pub {}: {},",
            group.name,
            field(group.name)?,
            type_name(group.name)
        );
    }
    out.push_str("}\n");
    Ok(out)
}

fn render_struct(out: &mut String, group: &GroupSchema<'_>) -> Result<()> {
    let eq = if group.fields.iter().all(|f| f.kind.is_eq()) {
        ", Eq"
    } else {
        ""
    };
    let _ = writeln!(
        out,
        "\n/// `--{}-*` tokens\n#[derive(Clone, Copy, Debug, PartialEq{eq})]\npub struct {} {{",
        group.name,
        type_name(group.name)
    );
    for f in &group.fields {
        let _ = writeln!(
            out,
            "    /// `--{}-{}`\n    pub {}: {},",
            group.name,
            f.name,
            field(f.name)?,
            f.kind.rust_type()
        );
    }
    out.push_str("}\n");
    Ok(())
}

pub(super) fn values(tokens: &Tokens) -> Result<String> {
    let kinds: BTreeSet<&'static str> = tokens
        .schema()
        .iter()
        .flat_map(|group| group.fields.iter().map(|f| f.kind.rust_type()))
        .collect();
    let mut out = format!("{HEADER}\n{}", imports(&kinds, true));
    for game in GAMES {
        render_game(&mut out, game, &tokens.resolve(game))?;
    }
    Ok(out)
}

const fn const_name(game: Game) -> &'static str {
    match game {
        Game::Poe1 => "POE1",
        Game::Poe2 => "POE2",
    }
}

fn render_game(out: &mut String, game: Game, resolved: &[(&str, &Token)]) -> Result<()> {
    let _ = writeln!(
        out,
        "\n/// {game} tokens\npub const {}: schema::Tokens = schema::Tokens {{",
        const_name(game)
    );
    let mut open: Option<&str> = None;
    for (group, token) in resolved {
        if open != Some(*group) {
            if open.is_some() {
                out.push_str("    },\n");
            }
            let _ = writeln!(
                out,
                "    {}: schema::{} {{",
                field(group)?,
                type_name(group)
            );
            open = Some(group);
        }
        let _ = writeln!(
            out,
            "        {}: {},",
            field(&token.name)?,
            literal(&token.value)
        );
    }
    if open.is_some() {
        out.push_str("    },\n");
    }
    out.push_str("};\n");
    Ok(())
}

fn float(number: f64) -> String {
    format!("{number:?}")
}

fn color([r, g, b, a]: Rgba) -> String {
    format!("Color::rgba(0x{r:02x}, 0x{g:02x}, 0x{b:02x}, 0x{a:02x})")
}

fn literal(value: &Value) -> String {
    match value {
        Value::Color(rgba) => color(*rgba),
        Value::Px(px) => format!("Px({})", float(*px)),
        Value::Em(em) => format!("Em({})", float(*em)),
        Value::Percent(percent) => format!("Percent({})", float(*percent)),
        Value::Millis(ms) => format!("Duration::from_millis({ms})"),
        Value::Number(number) => float(*number),
        Value::Weight(weight) => format!("FontWeight({weight})"),
        Value::FontStack(faces) => {
            let faces: Vec<String> = faces.iter().map(|face| format!("{face:?}")).collect();
            format!("FontStack(&[{}])", faces.join(", "))
        }
        Value::Easing(points) => {
            let points: Vec<String> = points.iter().copied().map(float).collect();
            format!("CubicBezier::new({})", points.join(", "))
        }
        Value::Shadow(shadow) => format!(
            "Shadow::new(Px({}), Px({}), Px({}), {})",
            float(shadow.x),
            float(shadow.y),
            float(shadow.blur),
            color(shadow.color)
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = r##"
[shared.mod]
crafted = "#b8daf1"

[shared.motion]
fast = "90ms"
easing-standard = [0.2, 0.0, 0.0, 1.0]

[poe1.mod]
corrupted = "#e85a50"

[poe2.mod]
corrupted = "#f26a5f80"
"##;

    #[test]
    fn renders_structs_with_renamed_keyword_groups() {
        let tokens = Tokens::parse(SOURCE).unwrap();
        let expected = format!(
            "{HEADER}
use std::time::Duration;

use crate::{{Color, CubicBezier}};

/// `--mod-*` tokens
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModTokens {{
    /// `--mod-crafted`
    pub crafted: Color,
    /// `--mod-corrupted`
    pub corrupted: Color,
}}

/// `--motion-*` tokens
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionTokens {{
    /// `--motion-fast`
    pub fast: Duration,
    /// `--motion-easing-standard`
    pub easing_standard: CubicBezier,
}}

/// Every token for one game
#[derive(Clone, Debug, PartialEq)]
pub struct Tokens {{
    /// `--mod-*` tokens
    pub mods: ModTokens,
    /// `--motion-*` tokens
    pub motion: MotionTokens,
}}
"
        );
        assert_eq!(schema(&tokens).unwrap(), expected);
    }

    #[test]
    fn renders_one_constant_per_game() {
        let tokens = Tokens::parse(SOURCE).unwrap();
        let rendered = values(&tokens).unwrap();
        assert!(rendered.contains("use crate::{Color, CubicBezier, schema};\n"));
        assert!(rendered.contains(
            "
/// Path of Exile 2 tokens
pub const POE2: schema::Tokens = schema::Tokens {
    mods: schema::ModTokens {
        crafted: Color::rgba(0xb8, 0xda, 0xf1, 0xff),
        corrupted: Color::rgba(0xf2, 0x6a, 0x5f, 0x80),
    },
    motion: schema::MotionTokens {
        fast: Duration::from_millis(90),
        easing_standard: CubicBezier::new(0.2, 0.0, 0.0, 1.0),
    },
};
"
        ));
    }

    #[test]
    fn renders_literals() {
        assert_eq!(literal(&Value::Px(-6.0)), "Px(-6.0)");
        assert_eq!(literal(&Value::Number(0.92)), "0.92");
        assert_eq!(literal(&Value::Weight(600)), "FontWeight(600)");
        assert_eq!(
            literal(&Value::FontStack(vec![
                "EB Garamond".into(),
                "serif".into()
            ])),
            "FontStack(&[\"EB Garamond\", \"serif\"])"
        );
    }

    #[test]
    fn rejects_unrenamed_keywords() {
        assert_eq!(field("type").unwrap(), "typography");
        assert_eq!(field("lg-width").unwrap(), "lg_width");
        assert!(field("loop").is_err());
    }

    #[test]
    fn rejects_names_that_collide_after_renaming() {
        let groups = "[shared.mod]\na = \"1px\"\n[shared.mods]\nb = \"1px\"\n[poe1]\n[poe2]\n";
        assert!(schema(&Tokens::parse(groups).unwrap()).is_err());
        let renamed = "[shared.space]\ntype = \"1px\"\ntypography = \"1px\"\n[poe1]\n[poe2]\n";
        assert!(schema(&Tokens::parse(renamed).unwrap()).is_err());
    }
}
