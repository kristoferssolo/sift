//! `tokens.toml` schema: validation, the merged schema and per-game resolution
use crate::codegen::value::{Kind, Value};
use color_eyre::eyre::{Result, WrapErr, bail, ensure};
use serde::Deserialize;
use sift_game::Game;
use std::collections::BTreeMap;
use toml::{Spanned, Value as Raw};

pub(super) const GAMES: [Game; 2] = [Game::Poe1, Game::Poe2];

type RawSection = BTreeMap<String, BTreeMap<String, Spanned<Raw>>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDocument {
    shared: RawSection,
    poe1: RawSection,
    poe2: RawSection,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Token {
    pub(super) name: String,
    pub(super) value: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Group {
    pub(super) name: String,
    pub(super) tokens: Vec<Token>,
}

/// One TOML section (`shared`, `poe1` or `poe2`) in document order
type Section = Vec<Group>;

/// A field of the merged schema
pub(super) struct Field<'a> {
    pub(super) name: &'a str,
    pub(super) kind: Kind,
}

pub(super) struct GroupSchema<'a> {
    pub(super) name: &'a str,
    pub(super) fields: Vec<Field<'a>>,
}

/// A validated token document
#[derive(Debug)]
pub(super) struct Tokens {
    shared: Section,
    poe1: Section,
    poe2: Section,
}

fn is_word(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// Group names are single words so `--<group>-<token>` splits unambiguously
fn check_group_name(name: &str) -> Result<()> {
    ensure!(
        is_word(name),
        "group {name:?} must be a lowercase word without hyphens"
    );
    Ok(())
}

fn check_token_name(group: &str, name: &str) -> Result<()> {
    ensure!(
        name.split('-').all(is_word),
        "token {group}.{name} must be lowercase words joined by hyphens"
    );
    Ok(())
}

/// Converts a section to groups and tokens in document order
fn section(raw: RawSection) -> Result<Section> {
    let mut groups = raw
        .into_iter()
        .map(|(name, tokens)| {
            check_group_name(&name)?;
            let mut tokens = tokens
                .into_iter()
                .map(|(token, spanned)| {
                    check_token_name(&name, &token)?;
                    let start = spanned.span().start;
                    let value = Value::try_from(spanned.into_inner())
                        .wrap_err_with(|| format!("token {name}.{token}"))?;
                    Ok((start, Token { name: token, value }))
                })
                .collect::<Result<Vec<_>>>()?;
            tokens.sort_by_key(|(start, _)| *start);
            let start = tokens.first().map_or(0, |(start, _)| *start);
            let tokens = tokens.into_iter().map(|(_, token)| token).collect();
            Ok((start, Group { name, tokens }))
        })
        .collect::<Result<Vec<_>>>()?;
    groups.sort_by_key(|(start, _)| *start);
    Ok(groups.into_iter().map(|(_, group)| group).collect())
}

fn find<'a>(section: &'a Section, group: &str, token: &str) -> Option<&'a Token> {
    section
        .iter()
        .find(|g| g.name == group)?
        .tokens
        .iter()
        .find(|t| t.name == token)
}

fn tokens(section: &Section) -> impl Iterator<Item = (&str, &Token)> {
    section.iter().flat_map(|group| {
        group
            .tokens
            .iter()
            .map(|token| (group.name.as_str(), token))
    })
}

impl Tokens {
    pub(super) fn parse(source: &str) -> Result<Self> {
        let raw: RawDocument = toml::from_str(source).wrap_err("parsing tokens.toml")?;
        let tokens = Self {
            shared: section(raw.shared)?,
            poe1: section(raw.poe1)?,
            poe2: section(raw.poe2)?,
        };
        tokens.validate()?;
        Ok(tokens)
    }

    pub(super) const fn shared(&self) -> &Section {
        &self.shared
    }

    pub(super) const fn game(&self, game: Game) -> &Section {
        match game {
            Game::Poe1 => &self.poe1,
            Game::Poe2 => &self.poe2,
        }
    }

    /// Every per-game token exists in every game with one kind, and no
    /// token is both shared and per-game
    fn validate(&self) -> Result<()> {
        for game in GAMES {
            for (group, token) in tokens(self.game(game)) {
                ensure!(
                    find(&self.shared, group, &token.name).is_none(),
                    "token {group}.{} is both shared and defined for {game}",
                    token.name
                );
                for other in GAMES {
                    let Some(twin) = find(self.game(other), group, &token.name) else {
                        bail!("token {group}.{} is missing for {other}", token.name);
                    };
                    ensure!(
                        twin.value.kind() == token.value.kind(),
                        "token {group}.{} has kind {:?} for {game} but {:?} for {other}",
                        token.name,
                        token.value.kind(),
                        twin.value.kind()
                    );
                }
            }
        }
        Ok(())
    }

    /// The merged schema: groups in order of first appearance, shared tokens
    /// before per-game tokens
    pub(super) fn schema(&self) -> Vec<GroupSchema<'_>> {
        let mut schema: Vec<GroupSchema<'_>> = Vec::new();
        for (group, token) in tokens(&self.shared).chain(tokens(&self.poe1)) {
            let field = Field {
                name: &token.name,
                kind: token.value.kind(),
            };
            match schema.iter_mut().find(|g| g.name == group) {
                Some(existing) => existing.fields.push(field),
                None => schema.push(GroupSchema {
                    name: group,
                    fields: vec![field],
                }),
            }
        }
        schema
    }

    /// Every token of one game, shared and per-game, in schema order
    pub(super) fn resolve(&self, game: Game) -> Vec<(&str, &Token)> {
        self.schema()
            .into_iter()
            .flat_map(|group| {
                group.fields.into_iter().filter_map(move |field| {
                    find(&self.shared, group.name, field.name)
                        .or_else(|| find(self.game(game), group.name, field.name))
                        .map(|token| (group.name, token))
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r##"
[shared.space]
md = "8px"
xs = "4px"

[poe1.color]
text = "#ffffff"

[poe1.space]
gutter = "20px"

[poe2.color]
text = "#eeeeee"

[poe2.space]
gutter = "24px"
"##;

    fn names(tokens: &Tokens, game: Game) -> Vec<String> {
        tokens
            .resolve(game)
            .into_iter()
            .map(|(group, token)| format!("{group}.{}", token.name))
            .collect()
    }

    #[test]
    fn resolves_shared_and_game_tokens_in_document_order() {
        let tokens = Tokens::parse(MINIMAL).unwrap();
        let expected = ["space.md", "space.xs", "space.gutter", "color.text"];
        for game in GAMES {
            assert_eq!(names(&tokens, game), expected);
        }
        let poe2 = tokens.resolve(Game::Poe2);
        assert_eq!(poe2[2].1.value, Value::Px(24.0));
    }

    #[test]
    fn rejects_invalid_documents() {
        let cases = [
            ("[shared.space]\nmd = \"8px\"\n[poe1]\n", "missing poe2"),
            (
                "[shared]\n[poe1]\n[poe2]\n[poe3]\n",
                "unknown top-level section",
            ),
            (
                "[shared.space]\nmd = \"8px\"\n[poe1.space]\nmd = \"9px\"\n[poe2.space]\nmd = \"9px\"\n",
                "token both shared and per-game",
            ),
            (
                "[shared]\n[poe1.color]\ntext = \"#ffffff\"\n[poe2]\n",
                "token missing for poe2",
            ),
            (
                "[shared]\n[poe1]\n[poe2.color]\ntext = \"#ffffff\"\n",
                "token missing for poe1",
            ),
            (
                "[shared]\n[poe1.space]\nmd = \"8px\"\n[poe2.space]\nmd = \"8em\"\n",
                "kind differs between games",
            ),
            (
                "[shared.bad-group]\nmd = \"8px\"\n[poe1]\n[poe2]\n",
                "hyphenated group",
            ),
            (
                "[shared.space]\nMd = \"8px\"\n[poe1]\n[poe2]\n",
                "uppercase token",
            ),
            (
                "[shared.space]\nmd- = \"8px\"\n[poe1]\n[poe2]\n",
                "trailing hyphen",
            ),
            (
                "[shared.space]\nmd = \"8pt\"\n[poe1]\n[poe2]\n",
                "bad value",
            ),
        ];
        for (source, reason) in cases {
            assert!(Tokens::parse(source).is_err(), "{reason}");
        }
    }

    #[test]
    fn every_token_resolves_for_both_games() {
        let source = include_str!("../../../crates/sift-theme/tokens.toml");
        let tokens = Tokens::parse(source).unwrap();
        let schema = tokens.schema();
        let expected: Vec<String> = schema
            .iter()
            .flat_map(|g| g.fields.iter().map(|f| format!("{}.{}", g.name, f.name)))
            .collect();
        for game in GAMES {
            let resolved = tokens.resolve(game);
            assert_eq!(names(&tokens, game), expected, "{game}");
            for ((_, token), field) in resolved.iter().zip(schema.iter().flat_map(|g| &g.fields)) {
                assert_eq!(token.value.kind(), field.kind, "{game} {}", token.name);
            }
        }
    }
}
