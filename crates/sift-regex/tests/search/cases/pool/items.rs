//! Items rendered straight from the game data, and what a correct search
//! must do with them

use std::fmt::Write;

use sift_data::{Pool, PoolMod, Tables, baseline};
use sift_game::Game;
use sift_regex::{Engine, Entry, Mode, Outcome, Request, Tool};

pub(super) const POOLS: [(Game, Tool); 4] = [
    (Game::Poe1, Tool::Maps),
    (Game::Poe1, Tool::Flasks),
    (Game::Poe2, Tool::Waystones),
    (Game::Poe2, Tool::Flasks),
];

pub(super) struct Fixture {
    pub(super) engine: Engine,
    tables: Tables,
    tool: Tool,
    bases: Vec<String>,
}

/// One rolled modifier: its printed lines and its affix name
#[derive(Clone, Debug)]
pub(super) struct Rolled {
    pub(super) shown: Vec<String>,
    rewards: Vec<String>,
    name: Option<String>,
}

/// Choices that change an item's text but never what it should match
#[derive(Clone, Copy, Debug)]
pub(super) struct Look {
    pub(super) number: u16,
    /// Print reward lines, as advanced descriptions might
    pub(super) rewards: bool,
    /// Put affix names into the item name, as magic items do
    pub(super) magic: bool,
    pub(super) base: usize,
    /// Wording for lines whose roll picks one
    pub(super) wording: usize,
}

impl Fixture {
    pub(super) fn new(game: Game, tool: Tool) -> Self {
        let tables = baseline(game).unwrap();
        let engine = Engine::new(game, tool, &tables).unwrap();
        let pool = pool(&tables, tool);
        let bases = tables
            .bases
            .iter()
            .filter(|base| pool.classes.contains(&base.class))
            .map(|base| tables.text(base.name).unwrap().to_owned())
            .collect();
        Self {
            engine,
            tables,
            tool,
            bases,
        }
    }

    pub(super) fn mods(&self) -> &[PoolMod] {
        &pool(&self.tables, self.tool).mods
    }

    pub(super) fn roll(&self, modifier: &PoolMod, look: Look) -> Rolled {
        let text = |shown: bool| {
            modifier
                .lines
                .iter()
                .filter(|line| line.stat.is_some() == shown)
                .map(|line| {
                    let text = line.texts[look.wording.checked_rem(line.texts.len()).unwrap()];
                    self.tables.text(text).unwrap().to_owned()
                })
                .collect()
        };
        let row = usize::try_from(modifier.modifier).unwrap();
        Rolled {
            shown: text(true),
            rewards: text(false),
            name: self.tables.modifiers[row]
                .name
                .map(|name| self.tables.text(name).unwrap().to_owned()),
        }
    }

    /// Clipboard text of an item with these modifiers
    pub(super) fn render(&self, mods: &[Rolled], look: Look) -> String {
        let class = match self.tool {
            Tool::Maps => "Maps",
            Tool::Waystones => "Waystones",
            _ => "Life Flasks",
        };
        let mut name = self.bases[look.base.checked_rem(self.bases.len()).unwrap()].clone();
        if look.magic {
            // The game names at most one affix of each kind
            let names = || mods.iter().filter_map(|m| m.name.as_ref());
            if let Some(prefix) = names().find(|name| !name.starts_with("of ")) {
                name = format!("{prefix} {name}");
            }
            if let Some(suffix) = names().find(|name| name.starts_with("of ")) {
                name = format!("{name} {suffix}");
            }
        }
        let mut out = format!(
            "Item Class: {class}\nRarity: Rare\n{name}\n--------\nItem Rarity: +{}% (augmented)\n\
             Quality: +20% (augmented)\n--------\nItem Level: 83\n--------\n",
            look.number
        );
        for rolled in mods {
            let kind = if rolled.name.as_ref().is_some_and(|n| n.starts_with("of ")) {
                "Suffix"
            } else {
                "Prefix"
            };
            let affix = rolled.name.as_deref().unwrap_or_default();
            writeln!(
                out,
                "{{ {kind} Modifier \"{affix}\" (Tier: 1) — Damage, Elemental, Fire }}"
            )
            .unwrap();
            let rewards = rolled.rewards.iter().filter(|_| look.rewards);
            for line in rolled.shown.iter().chain(rewards) {
                out.push_str(&line.replace('#', &look.number.to_string()));
                out.push('\n');
            }
        }
        out.push_str("--------\nCorrupted\n");
        out
    }
}

fn pool(tables: &Tables, tool: Tool) -> &Pool {
    tables
        .search
        .pools
        .iter()
        .find(|pool| tables.text(pool.name) == Some(tool.to_string().as_str()))
        .unwrap()
}

/// Whether an item with these modifiers is what the request asks for
pub(super) fn wanted(engine: &Engine, request: &Request, mods: &[Rolled]) -> bool {
    let shows = |entry: &Entry| {
        mods.iter()
            .flat_map(|m| &m.shown)
            .any(|line| entry.lines().contains(line))
    };
    let mut chosen = request.wanted.iter().map(|id| engine.entry(id).unwrap());
    let found = match request.mode {
        Mode::All => chosen.all(shows),
        Mode::Any => request.wanted.is_empty() || chosen.any(shows),
    };
    found
        && !request
            .unwanted
            .iter()
            .any(|id| shows(engine.entry(id).unwrap()))
}

/// Every complete search in an outcome; the parts of a split only count
/// together
pub(super) fn full_search(outcome: &Outcome) -> Option<&str> {
    match outcome {
        Outcome::Empty => None,
        Outcome::Fits(search) => Some(search.as_str()),
        Outcome::TooLong(long) => Some(long.search.as_str()),
    }
}
