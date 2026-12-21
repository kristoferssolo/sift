//! `sift diagnose`: gather application inputs and write the redacted bundle

use std::{
    collections::BTreeMap,
    error::Error,
    iter,
    path::{Path, PathBuf},
};

use color_eyre::eyre::{Result, WrapErr};
use sift_diag::{Bundle, BundleSources, Redactor, SettingsSnapshot};
use sift_shell::ShellKind;
use sift_store::{AppDirs, Settings};

/// Write the bundle to `output`, or to `sift-diagnose-<unix time>.json` in the current
/// directory, and return the path written
///
/// # Errors
/// Returns an error when the bundle cannot be encoded or written
pub fn run(dirs: Option<&AppDirs>, output: Option<&Path>) -> Result<PathBuf> {
    let sources = BundleSources {
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        backends: backends(),
        capabilities: BTreeMap::new(),
        settings: dirs.map_or(SettingsSnapshot::Unavailable, |dirs| settings(&dirs.config)),
        log_dir: dirs.map(|dirs| dirs.logs.clone()),
    };
    let bundle = Bundle::collect(sources, &Redactor::from_env());
    let path = output.map_or_else(
        || PathBuf::from(format!("sift-diagnose-{}.json", bundle.created_unix)),
        Path::to_owned,
    );
    bundle
        .write(&path)
        .wrap_err_with(|| format!("cannot write the diagnostics bundle to {}", path.display()))?;
    Ok(path)
}

fn backends() -> BTreeMap<String, String> {
    let shell = match sift_shell::select() {
        ShellKind::RegularWindow => "regular-window",
    };
    BTreeMap::from([("shell".to_owned(), shell.to_owned())])
}

fn settings(config: &Path) -> SettingsSnapshot {
    match Settings::load(config) {
        Ok(settings) => SettingsSnapshot::from_serialize(&settings),
        Err(error) => SettingsSnapshot::Failed(error_chain(&error)),
    }
}

fn error_chain(error: &(dyn Error + 'static)) -> String {
    iter::successors(Some(error), |&error| error.source())
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(": ")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::Value;

    use super::*;

    #[test]
    fn bundle_holds_settings_backends_and_logs() {
        let root = tempfile::tempdir().unwrap();
        let dirs = AppDirs {
            config: root.path().join("config"),
            data: root.path().join("data"),
            cache: root.path().join("cache"),
            logs: root.path().join("logs"),
        };
        fs::create_dir_all(&dirs.config).unwrap();
        fs::create_dir_all(&dirs.logs).unwrap();
        fs::write(
            dirs.config.join("settings.toml"),
            "schema = 3\n[poe2.trade]\npoesessid = \"0123456789abcdef0123456789abcdef\"\n",
        )
        .unwrap();
        fs::write(
            dirs.logs.join("sift.2026-12-21.log"),
            "INFO sift: started\n",
        )
        .unwrap();
        let output = root.path().join("bundle.json");

        let written = run(Some(&dirs), Some(&output)).unwrap();

        assert_eq!(written, output);
        let bundle: Value = serde_json::from_str(&fs::read_to_string(output).unwrap()).unwrap();
        assert_eq!(bundle["backends"]["shell"], "regular-window");
        assert_eq!(
            bundle["settings"]["poe2"]["trade"]["poesessid"],
            "<redacted>"
        );
        assert_eq!(bundle["logs"][0]["lines"][0], "INFO sift: started");
    }

    #[test]
    fn unreadable_settings_are_reported_with_their_cause() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("settings.toml"), "schema = [").unwrap();
        let SettingsSnapshot::Failed(message) = settings(root.path()) else {
            panic!("expected a settings failure");
        };
        assert!(message.starts_with("invalid settings: "));
    }
}
