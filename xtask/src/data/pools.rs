//! Mod pools of the items the in-game search tools cover
//!
//! The exports carry each modifier's rendered text, but not which game stat a
//! line comes from. Matching lines to the stat translations recovers it. The
//! lines that match nothing there are the reward lines of maps and waystones
//! ("16% increased Atlas Drops in this Area"): their wording lives in a
//! separate translation file, and items show their sum as a property.

use std::collections::{BTreeMap, BTreeSet};

use color_eyre::eyre::{ContextCompat, Result, ensure};
use sift_data::{Pool, PoolLine, PoolMod};
use sift_game::Game;

use crate::data::{Line, Mod, Stat, Strings, Translation};

/// Items of one search tool and the modifiers that roll on them
struct Recipe {
    name: &'static str,
    classes: &'static [&'static str],
    rolls: &'static [Rolls],
}

/// Modifiers of one domain; a modifier belongs when one of `tags` gives it a
/// spawn weight, or always when `tags` is empty
struct Rolls {
    domain: &'static str,
    generations: &'static [&'static str],
    tags: &'static [&'static str],
}

const POE1: [Recipe; 2] = [
    Recipe {
        name: "maps",
        classes: &["Map"],
        rolls: &[
            Rolls {
                domain: "area",
                generations: &["prefix", "suffix"],
                // The trailing space is in the export
                tags: &[
                    "default",
                    "low_tier_map",
                    "mid_tier_map",
                    "top_tier_map",
                    "uber_tier_map",
                    "has_uber_map_prefix ",
                    "has_uber_map_suffix",
                ],
            },
            Rolls {
                domain: "area",
                generations: &["corrupted", "memory_altar"],
                tags: &["default"],
            },
        ],
    },
    Recipe {
        name: "flasks",
        classes: &["LifeFlask", "ManaFlask", "HybridFlask", "UtilityFlask"],
        rolls: &[
            FLASK_AFFIXES,
            Rolls {
                domain: "item",
                generations: &[
                    "flask_enchantment_enkindling",
                    "flask_enchantment_instilling",
                ],
                tags: &["flask"],
            },
        ],
    },
];

const POE2: [Recipe; 2] = [
    Recipe {
        name: "waystones",
        classes: &["Map"],
        rolls: &[
            Rolls {
                domain: "area",
                generations: &["prefix", "suffix"],
                tags: &[
                    "default",
                    "map_key_low",
                    "map_key_medium",
                    "map_key_high",
                    "map_key_highest",
                ],
            },
            Rolls {
                domain: "area",
                generations: &["instilled"],
                tags: &[],
            },
        ],
    },
    Recipe {
        name: "flasks",
        // Charms are utility flasks in the game data
        classes: &["LifeFlask", "ManaFlask", "UtilityFlask"],
        rolls: &[FLASK_AFFIXES],
    },
];

const FLASK_AFFIXES: Rolls = Rolls {
    domain: "flask",
    generations: &["prefix", "suffix"],
    tags: &[
        "default",
        "flask",
        "life_flask",
        "mana_flask",
        "hybrid_flask",
        "utility_flask",
    ],
};

impl Rolls {
    fn include(&self, m: &Mod) -> bool {
        self.domain == m.domain
            && self.generations.contains(&m.generation_type.as_str())
            && (self.tags.is_empty()
                || m.spawn_weights
                    .iter()
                    .any(|s| s.weight > 0 && self.tags.contains(&s.tag.as_str())))
    }
}

/// Build every pool of one game
///
/// `mods` must be in modifier row order, and `classes` maps class ids to rows.
pub(super) fn build(
    game: Game,
    strings: &mut Strings,
    classes: &BTreeMap<String, u32>,
    mods: &BTreeMap<String, Mod>,
    rows: &[Translation],
) -> Result<Vec<Pool>> {
    let recipes = match game {
        Game::Poe1 => &POE1,
        Game::Poe2 => &POE2,
    };
    let wordings = Wordings::new(rows);
    recipes
        .iter()
        .map(|recipe| {
            let mut out = Vec::new();
            for (row, m) in mods.values().enumerate() {
                let Some(text) = &m.text else { continue };
                if !recipe.rolls.iter().any(|rolls| rolls.include(m)) {
                    continue;
                }
                out.push(PoolMod {
                    modifier: u32::try_from(row)?,
                    lines: text
                        .lines()
                        .map(|line| wordings.line(strings, &m.stats, line))
                        .collect::<Result<_>>()?,
                });
            }
            ensure!(!out.is_empty(), "no modifiers in pool {}", recipe.name);
            Ok(Pool {
                name: strings.intern(recipe.name)?,
                classes: recipe
                    .classes
                    .iter()
                    .map(|id| {
                        classes
                            .get(*id)
                            .copied()
                            .wrap_err_with(|| format!("unknown class {id}"))
                    })
                    .collect::<Result<_>>()?,
                mods: out,
            })
        })
        .collect()
}

/// One line of a translation template
#[derive(Clone, Copy)]
struct Wording<'a> {
    row: &'a Translation,
    line: &'a Line,
    /// Line within the template, which can span several
    index: usize,
}

/// Template lines by their text without numbers and signs
struct Wordings<'a>(BTreeMap<String, Vec<Wording<'a>>>);

impl<'a> Wordings<'a> {
    fn new(rows: &'a [Translation]) -> Self {
        let mut out: BTreeMap<String, Vec<Wording<'a>>> = BTreeMap::new();
        for row in rows {
            for line in &row.english {
                for (index, text) in line.string.lines().enumerate() {
                    out.entry(unsigned(&placeholders(text)))
                        .or_default()
                        .push(Wording { row, line, index });
                }
            }
        }
        Self(out)
    }

    /// Pool line for one rendered line of a modifier with `stats`
    fn line(&self, strings: &mut Strings, stats: &[Stat], rendered: &str) -> Result<PoolLine> {
        let text = numbers(&markup(rendered));
        let found = self
            .0
            .get(&unsigned(&text))
            .into_iter()
            .flatten()
            .find_map(|wording| {
                let (at, stat) = wording
                    .row
                    .ids
                    .iter()
                    .enumerate()
                    .find_map(|(at, id)| Some((at, stats.iter().find(|s| s.id == *id)?)))?;
                Some((wording, at, stat))
            });
        let Some((wording, at, stat)) = found else {
            return Ok(PoolLine {
                texts: vec![strings.intern(&text)?],
                stat: None,
            });
        };
        let mut texts = BTreeSet::from([text]);
        texts.extend(wording.alternatives(at, stat));
        let negated = wording
            .line
            .index_handlers
            .iter()
            .flatten()
            .any(|handler| handler.starts_with("negate"));
        let sign = if negated { "-" } else { "" };
        Ok(PoolLine {
            texts: texts
                .iter()
                .map(|text| strings.intern(text))
                .collect::<Result<_>>()?,
            stat: Some(strings.intern(&format!("{sign}{}", stat.id))?),
        })
    }
}

impl Wording<'_> {
    /// Other wordings of this line that some roll of `stat` picks, such as a
    /// singular at the low end of `1 to 2`
    fn alternatives(&self, at: usize, stat: &Stat) -> Vec<String> {
        let (low, high) = (stat.min.min(stat.max), stat.min.max(stat.max));
        let picked = |roll: i64| {
            self.row.english.iter().find(|line| {
                line.condition.get(at).is_none_or(|c| {
                    let inside =
                        c.min.is_none_or(|min| roll >= min) && c.max.is_none_or(|max| roll <= max);
                    inside != c.negated
                })
            })
        };
        // Wordings differ only around zero, one and a handful of fixed values
        (low..=high)
            .take(200)
            .filter_map(picked)
            .filter_map(|line| line.string.lines().nth(self.index))
            .map(placeholders)
            .filter(|text| unsigned(text) != unsigned(&placeholders(self.text())))
            .collect()
    }

    fn text(&self) -> &str {
        self.line.string.lines().nth(self.index).unwrap_or_default()
    }
}

/// Replace `[Key]` and `[Key|Shown]` with the text the game shows
fn markup(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, link)) = rest.split_once('[') {
        let Some((link, after)) = link.split_once(']') else {
            break;
        };
        out.push_str(before);
        out.push_str(link.split_once('|').map_or(link, |(_, shown)| shown));
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Replace the `{0}` placeholders of a template with `#`
fn placeholders(template: &str) -> String {
    let template = markup(template);
    let mut out = String::with_capacity(template.len());
    let mut rest = template.as_str();
    while let Some((before, after)) = rest.split_once('{') {
        let Some((_, after)) = after.split_once('}') else {
            break;
        };
        out.push_str(before);
        out.push('#');
        rest = after;
    }
    out.push_str(rest);
    numbers(&out)
}

/// Replace every number and `(low-high)` roll range with `#`
fn numbers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some(after) = range(rest).or_else(|| number(rest)) {
            out.push('#');
            rest = after;
        } else {
            out.push(c);
            rest = rest.get(c.len_utf8()..).unwrap_or_default();
        }
    }
    out
}

/// Text after a leading unsigned number
fn number(text: &str) -> Option<&str> {
    let after = text.trim_start_matches(|c: char| c.is_ascii_digit());
    if after.len() == text.len() {
        return None;
    }
    let fraction = after
        .strip_prefix('.')
        .filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    Some(fraction.map_or(after, |rest| {
        rest.trim_start_matches(|c: char| c.is_ascii_digit())
    }))
}

/// Text after a leading `(low-high)`, where either end can be negative
fn range(text: &str) -> Option<&str> {
    let signed = |text| number(str::strip_prefix(text, '-').unwrap_or(text));
    let high = signed(text.strip_prefix('(')?)?.strip_prefix('-')?;
    signed(high)?.strip_prefix(')')
}

/// Drop the signs in front of `#`, which the exports keep in a separate
/// format field
fn unsigned(text: &str) -> String {
    text.replace("+#", "#").replace("-#", "#")
}

#[cfg(test)]
mod tests {
    use sift_data::Text;

    use super::*;

    #[test]
    fn rendered_lines_lose_markup_and_numbers() {
        for (rendered, expected) in [
            (
                "Monsters have (140-180)% increased [Critical|Critical Hit] Chance",
                "Monsters have #% increased Critical Hit Chance",
            ),
            (
                "Players have -(12-9)% to all maximum Resistances",
                "Players have -#% to all maximum Resistances",
            ),
            ("(-10--5)% to [Fire] Resistance", "#% to Fire Resistance"),
            ("Gains 0.2 Charges per Second", "Gains # Charges per Second"),
            ("Tier 3 (maximum)", "Tier # (maximum)"),
        ] {
            assert_eq!(numbers(&markup(rendered)), expected);
        }
    }

    fn rows(json: &str) -> Vec<Translation> {
        serde_json::from_str(json).unwrap()
    }

    fn texts(strings: &Strings, line: &PoolLine) -> Vec<String> {
        line.texts
            .iter()
            .map(|Text(id)| strings.strings[usize::try_from(*id).unwrap()].clone())
            .collect()
    }

    #[test]
    fn lines_keep_every_wording_their_roll_picks() {
        let rows = rows(
            r##"[{"ids":["uniques"],"English":[
                {"string":"Drops an additional Item","condition":[{"min":1,"max":1}],"format":["#"],"index_handlers":[[]]},
                {"string":"Drops {0} additional Items","condition":[{"min":2}],"format":["#"],"index_handlers":[[]]}
            ]}]"##,
        );
        let wordings = Wordings::new(&rows);
        let mut strings = Strings::default();
        let stat = |min, max| {
            [Stat {
                id: "uniques".into(),
                min,
                max,
            }]
        };
        let varied = wordings
            .line(&mut strings, &stat(1, 2), "Drops (1-2) additional Items")
            .unwrap();
        assert_eq!(
            texts(&strings, &varied),
            ["Drops # additional Items", "Drops an additional Item"]
        );
        let fixed = wordings
            .line(&mut strings, &stat(2, 4), "Drops (2-4) additional Items")
            .unwrap();
        assert_eq!(texts(&strings, &fixed), ["Drops # additional Items"]);
    }

    #[test]
    fn reward_lines_have_no_stat_and_reductions_are_signed() {
        let rows = rows(
            r##"[{"ids":["duration"],"English":[
                {"string":"{0}% reduced Duration","condition":[{"max":-1}],"format":["#"],"index_handlers":[["negate"]]}
            ]}]"##,
        );
        let wordings = Wordings::new(&rows);
        let mut strings = Strings::default();
        let stats = [Stat {
            id: "duration".into(),
            min: -38,
            max: -33,
        }];
        let line = wordings
            .line(&mut strings, &stats, "(38-33)% reduced Duration")
            .unwrap();
        let Some(Text(stat)) = line.stat else {
            panic!("the line names its stat");
        };
        assert_eq!(strings.strings[usize::try_from(stat).unwrap()], "-duration");
        let reward = wordings
            .line(&mut strings, &stats, "5% increased Pack size")
            .unwrap();
        assert_eq!(reward.stat, None);
    }
}
