//! Which windows are the game
//!
//! A window is the game when its class, title and, when the process can be
//! queried, its executable all match. The class is the cheap first filter;
//! the title decides the game; the executable rejects launchers and browser
//! tabs that borrow the title. Steam ships one executable for both games, so
//! the executable never decides which game it is.

/// The window class every Path of Exile client registers
pub const GAME_CLASS: &str = "POEWindowClass";

/// The exact window titles of the two games
pub const GAME_TITLES: [&str; 2] = ["Path of Exile", "Path of Exile 2"];

/// Executable names of the standalone, Steam, Epic and Kakao clients,
/// compared without case and without the `.exe` suffix
pub const GAME_EXECUTABLES: [&str; 8] = [
    "PathOfExile",
    "PathOfExile_x64",
    "PathOfExileSteam",
    "PathOfExile_x64Steam",
    "PathOfExileEGS",
    "PathOfExile_x64EGS",
    "PathOfExile_KG",
    "PathOfExile_x64_KG",
];

/// What the tracker learned about one top-level window
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate<'a> {
    pub class: &'a str,
    pub title: &'a str,
    /// The full image path or file name of the owning process; `None` when
    /// the process denied the query, as an elevated game can
    pub executable: Option<&'a str>,
}

/// Whether `candidate` is a game window
#[must_use]
pub fn is_game(candidate: &Candidate<'_>) -> bool {
    candidate.class == GAME_CLASS
        && GAME_TITLES.contains(&candidate.title)
        && candidate.executable.is_none_or(is_game_executable)
}

/// Whether a path or file name names a game executable
#[must_use]
pub fn is_game_executable(path: &str) -> bool {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let stem = strip_suffix_ignore_case(name, ".exe").unwrap_or(name);
    GAME_EXECUTABLES
        .iter()
        .any(|known| known.eq_ignore_ascii_case(stem))
}

fn strip_suffix_ignore_case<'a>(value: &'a str, suffix: &str) -> Option<&'a str> {
    let split = value.len().checked_sub(suffix.len())?;
    let (stem, tail) = (value.get(..split)?, value.get(split..)?);
    tail.eq_ignore_ascii_case(suffix).then_some(stem)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn candidate<'a>(title: &'a str, executable: Option<&'a str>) -> Candidate<'a> {
        Candidate {
            class: GAME_CLASS,
            title,
            executable,
        }
    }

    #[test]
    fn both_games_match_by_class_title_and_executable() {
        let steam =
            r"C:\Program Files (x86)\Steam\steamapps\common\Path of Exile 2\PathOfExileSteam.exe";
        assert!(is_game(&candidate("Path of Exile", Some(steam))));
        assert!(is_game(&candidate("Path of Exile 2", Some(steam))));
        assert!(is_game(&candidate(
            "Path of Exile",
            Some("pathofexile_x64.EXE")
        )));
    }

    #[test]
    fn an_unreadable_process_still_matches_by_class_and_title() {
        assert!(is_game(&candidate("Path of Exile 2", None)));
    }

    #[test]
    fn other_titles_classes_and_executables_are_rejected() {
        assert!(!is_game(&candidate("Path of Exile - Trade", None)));
        assert!(!is_game(&candidate(
            "Path of Exile",
            Some(r"C:\Program Files\Browser\browser.exe")
        )));
        let launcher = Candidate {
            class: "Chrome_WidgetWin_1",
            title: "Path of Exile",
            executable: Some("PathOfExile.exe"),
        };
        assert!(!is_game(&launcher));
    }

    #[test]
    fn executable_names_need_the_whole_stem() {
        assert!(is_game_executable("PathOfExile_KG"));
        assert!(is_game_executable("/games/PathOfExileEGS.exe"));
        assert!(!is_game_executable("PathOfExile_x64Steam_old.exe"));
        assert!(!is_game_executable(".exe"));
        assert!(!is_game_executable(""));
    }
}
