//! Where each game keeps its loot filters

use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
};

use sift_game::Game;

/// Steam's data folders below the home folder: the native package, its
/// older links, Flatpak and Snap
const STEAM: [&str; 5] = [
    ".local/share/Steam",
    ".steam/steam",
    ".steam/root",
    ".var/app/com.valvesoftware.Steam/.local/share/Steam",
    "snap/steam/common/.local/share/Steam",
];

/// The systems whose folders differ
#[derive(Clone, Copy, Debug)]
enum System {
    Windows,
    MacOs,
    Linux,
}

const CURRENT: System = if cfg!(windows) {
    System::Windows
} else if cfg!(target_os = "macos") {
    System::MacOs
} else {
    System::Linux
};

/// The folders where `game` may look for filters on this system
///
/// Not all of them exist. On Linux they are inside the Proton prefixes of
/// every Steam library. On Windows a Documents folder moved elsewhere than
/// to `OneDrive` is not found.
#[must_use]
pub fn filter_folders(game: Game) -> Vec<PathBuf> {
    let folder = |key| env::var_os(key).map(PathBuf::from);
    env::home_dir().map_or_else(Vec::new, |home| {
        let more = match CURRENT {
            System::Windows => folder("OneDrive"),
            System::MacOs => None,
            System::Linux => folder("XDG_DATA_HOME").map(|data| data.join("Steam")),
        };
        candidates(CURRENT, game, &home, more)
    })
}

/// `more` is the `OneDrive` folder on Windows and another Steam folder on
/// Linux
fn candidates(system: System, game: Game, home: &Path, more: Option<PathBuf>) -> Vec<PathBuf> {
    let documents = match system {
        System::Windows | System::MacOs => [Some(home.to_owned()), more]
            .into_iter()
            .flatten()
            .map(|folder| folder.join("Documents"))
            .collect(),
        System::Linux => {
            let steam = STEAM.iter().map(|path| home.join(path)).chain(more);
            proton_documents(game, steam)
        }
    };
    let name = game.to_string();
    documents
        .into_iter()
        .map(|documents| documents.join("My Games").join(&name))
        .collect()
}

/// The Documents folders of `game`'s Proton prefix in every library that
/// `steam` lists
fn proton_documents(game: Game, steam: impl Iterator<Item = PathBuf>) -> Vec<PathBuf> {
    let app = match game {
        Game::Poe1 => "238960",
        Game::Poe2 => "2694490",
    };
    let libraries = steam.flat_map(|steam| {
        let listed = fs::read_to_string(steam.join("steamapps/libraryfolders.vdf"));
        let mut libraries = listed.map_or_else(|_| Vec::new(), |vdf| library_paths(&vdf));
        libraries.push(steam);
        libraries
    });
    libraries
        .flat_map(|library| {
            let user = library
                .join("steamapps/compatdata")
                .join(app)
                .join("pfx/drive_c/users/steamuser");
            // Prefixes made by an old Proton have the second name
            ["Documents", "My Documents"].map(|name| user.join(name))
        })
        .collect()
}

/// The values of the `"path"` keys in Steam's list of libraries
fn library_paths(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|line| {
            let value = line.trim().strip_prefix("\"path\"")?.trim();
            let path = value.strip_prefix('"')?.strip_suffix('"')?;
            Some(PathBuf::from(path.replace("\\\\", "\\")))
        })
        .collect()
}

/// The `.filter` files in `folders` by name, or `None` when none of the
/// folders can be read
///
/// A file that two folders reach, such as through a link, comes once. Names
/// that are not Unicode are left out, because settings cannot hold them.
/// Blocks on the disk.
#[must_use]
pub fn list_filters(folders: &[PathBuf]) -> Option<Vec<PathBuf>> {
    let mut read = folders
        .iter()
        .filter_map(|folder| fs::read_dir(folder).ok())
        .peekable();
    read.peek()?;
    let mut seen = HashSet::new();
    let mut files: Vec<_> = read
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| is_filter(path))
        .filter(|path| fs::canonicalize(path).is_ok_and(|file| seen.insert(file)))
        .collect();
    files.sort_by_cached_key(|path| {
        let name = path.file_name().unwrap_or_default();
        (name.to_string_lossy().to_lowercase(), path.clone())
    });
    Some(files)
}

fn is_filter(path: &Path) -> bool {
    let extension = path.extension();
    extension.is_some_and(|extension| extension.eq_ignore_ascii_case("filter"))
        && path.to_str().is_some()
        && path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn windows_and_macos_keep_filters_in_documents() {
        let home = Path::new("home");
        let one_drive = Some(PathBuf::from("cloud"));
        let windows = candidates(System::Windows, Game::Poe2, home, one_drive);
        let folder = |root: &str, game| {
            Path::new(root)
                .join("Documents")
                .join("My Games")
                .join(game)
        };
        let poe2 = "Path of Exile 2";
        assert_eq!(windows, [folder("home", poe2), folder("cloud", poe2)]);
        let macos = candidates(System::MacOs, Game::Poe1, home, None);
        assert_eq!(macos, [folder("home", "Path of Exile")]);
    }

    #[test]
    fn linux_finds_the_prefix_in_every_steam_library() {
        let home = tempdir().unwrap();
        let library = home.path().join("games");
        let steam = home.path().join(".local/share/Steam/steamapps");
        fs::create_dir_all(&steam).unwrap();
        let listed = library.to_str().unwrap().replace('\\', "\\\\");
        let vdf = format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{listed}\"\n\t\t\"label\"\t\t\"\"\n\t}}\n}}"
        );
        fs::write(steam.join("libraryfolders.vdf"), vdf).unwrap();
        for (game, app) in [(Game::Poe1, "238960"), (Game::Poe2, "2694490")] {
            let folders = candidates(System::Linux, game, home.path(), None);
            for library in [&library, &home.path().join(STEAM[0])] {
                let prefix = library.join("steamapps/compatdata").join(app);
                let user = prefix.join("pfx/drive_c/users/steamuser");
                let folder = user
                    .join("Documents")
                    .join("My Games")
                    .join(game.to_string());
                assert!(folders.contains(&folder), "{}", folder.display());
            }
        }
    }

    #[test]
    fn filters_are_listed_once_and_by_name() {
        let dir = tempdir().unwrap();
        let folder = dir.path().join("game");
        fs::create_dir_all(folder.join("folder.filter")).unwrap();
        for name in ["strict.filter", "Leveling.FILTER", "notes.txt", "a.filter"] {
            fs::write(folder.join(name), "").unwrap();
        }
        // The same folder by another way, and one that is missing
        let folders = [folder.clone(), folder.join("."), dir.path().join("none")];
        let files = list_filters(&folders).unwrap();
        let names: Vec<_> = files.iter().filter_map(|path| path.file_name()).collect();
        assert_eq!(names, ["a.filter", "Leveling.FILTER", "strict.filter"]);
    }

    #[test]
    fn a_missing_folder_is_not_an_empty_one() {
        let dir = tempdir().unwrap();
        assert_eq!(list_filters(&[dir.path().join("none")]), None);
        assert_eq!(list_filters(&[]), None);
        assert_eq!(list_filters(&[dir.path().to_owned()]), Some(Vec::new()));
    }
}
