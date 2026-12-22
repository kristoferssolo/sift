use serde::{Deserialize, Serialize};
use sift_game::Game;
use thiserror::Error;

use crate::{request::Request, tool::Tool};

/// Format version written to storage
const VERSION: u16 = 1;

/// A saved request
///
/// Serializes with a format version, and refuses versions it does not know.
/// Entry ids are not checked here: [`Engine::search`](crate::Engine::search)
/// reports those the current game data lacks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "Stored", try_from = "Stored")]
pub struct Preset {
    pub name: String,
    pub game: Game,
    pub tool: Tool,
    pub request: Request,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum PresetError {
    #[error("unsupported preset version {0}")]
    Version(u16),
    #[error("{tool} presets do not exist in {game}")]
    UnsupportedTool { game: Game, tool: Tool },
}

#[derive(Serialize, Deserialize)]
struct Stored {
    version: u16,
    name: String,
    game: StoredGame,
    tool: Tool,
    request: Request,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StoredGame {
    Poe1,
    Poe2,
}

impl From<Preset> for Stored {
    fn from(preset: Preset) -> Self {
        Self {
            version: VERSION,
            name: preset.name,
            game: match preset.game {
                Game::Poe1 => StoredGame::Poe1,
                Game::Poe2 => StoredGame::Poe2,
            },
            tool: preset.tool,
            request: preset.request,
        }
    }
}

impl TryFrom<Stored> for Preset {
    type Error = PresetError;

    fn try_from(stored: Stored) -> Result<Self, PresetError> {
        if stored.version != VERSION {
            return Err(PresetError::Version(stored.version));
        }
        let (game, tool) = match stored.game {
            StoredGame::Poe1 => (Game::Poe1, stored.tool),
            StoredGame::Poe2 => (Game::Poe2, stored.tool),
        };
        if !tool.supports(game) {
            return Err(PresetError::UnsupportedTool { game, tool });
        }
        Ok(Self {
            name: stored.name,
            game,
            tool,
            request: stored.request,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EntryId, Mode, Phrase, Property, Threshold};

    fn preset() -> Preset {
        Preset {
            name: "Juicy".into(),
            game: Game::Poe1,
            tool: Tool::Maps,
            request: Request {
                mode: Mode::All,
                wanted: vec![EntryId::new("map_monsters_life_+%")],
                unwanted: vec![EntryId::new("-local_flask_effect_+%")],
                phrases: vec![Phrase {
                    text: "strand".into(),
                    wanted: true,
                }],
                thresholds: vec![Threshold {
                    property: Property::PackSize,
                    min: 30,
                }],
            },
        }
    }

    /// Stored presets must keep loading, so this text only changes together
    /// with the version
    const V1: &str = r#"{"version":1,"name":"Juicy","game":"poe1","tool":"maps","request":{"mode":"all","wanted":["map_monsters_life_+%"],"unwanted":["-local_flask_effect_+%"],"phrases":[{"text":"strand","wanted":true}],"thresholds":[{"property":"pack_size","min":30}]}}"#;

    #[test]
    fn version_one_round_trips() {
        assert_eq!(serde_json::to_string(&preset()).unwrap(), V1);
        assert_eq!(serde_json::from_str::<Preset>(V1).unwrap(), preset());
    }

    #[test]
    fn unknown_versions_and_tools_of_the_other_game_are_refused() {
        for (from, to, message) in [
            (
                "\"version\":1",
                "\"version\":2",
                "unsupported preset version 2",
            ),
            (
                "poe1",
                "poe2",
                "maps presets do not exist in Path of Exile 2",
            ),
        ] {
            let error = serde_json::from_str::<Preset>(&V1.replace(from, to)).unwrap_err();
            assert_eq!(error.to_string(), message);
        }
    }
}
