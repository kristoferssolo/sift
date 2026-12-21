//! Layer 0 game identity and injectable monotonic time
use std::{fmt, str::FromStr, time::Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Game {
    Poe1,
    Poe2,
}

impl fmt::Display for Game {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Poe1 => "Path of Exile",
            Self::Poe2 => "Path of Exile 2",
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct UnknownGame;
impl fmt::Display for UnknownGame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("expected poe1 or poe2")
    }
}
impl std::error::Error for UnknownGame {}
impl FromStr for Game {
    type Err = UnknownGame;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "poe1" | "Path of Exile" => Ok(Self::Poe1),
            "poe2" | "Path of Exile 2" => Ok(Self::Poe2),
            _ => Err(UnknownGame),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct LeagueId(pub String);
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct RealmId(pub String);

pub trait Clock {
    fn now(&self) -> Instant;
}
pub struct SystemClock;
impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_round_trip_and_unknown_games_fail() {
        for game in [Game::Poe1, Game::Poe2] {
            assert_eq!(game.to_string().parse(), Ok(game));
        }
        assert_eq!("poe3".parse::<Game>(), Err(UnknownGame));
    }
}
