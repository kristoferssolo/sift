//! The redacted diagnostics bundle written by `sift diagnose`
//!
//! The bundle is one pretty-printed JSON file: users can read it before attaching it to
//! an issue, and no archive format is needed

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    CRASH_FILE_PREFIX, Error, LOG_FILE_PREFIX, LOG_FILE_SUFFIX, Redactor, system::SystemInfo,
};

/// Version of the bundle layout
pub const BUNDLE_SCHEMA: u32 = 1;

/// Total log bytes read, newest first
const MAX_LOG_BYTES: u64 = 256 * 1024;

/// Newest crash files included
const MAX_CRASH_FILES: usize = 3;

/// Bytes kept from the end of each crash file
const MAX_CRASH_BYTES: u64 = 64 * 1024;

/// Inputs gathered by the application
#[derive(Debug, Default)]
pub struct BundleSources {
    pub app_version: String,
    /// Selected backend per component, such as `shell = regular-window`
    pub backends: BTreeMap<String, String>,
    /// Reported platform capabilities
    pub capabilities: BTreeMap<String, String>,
    pub settings: SettingsSnapshot,
    /// Directory holding rolling logs and crash files
    pub log_dir: Option<PathBuf>,
}

/// Settings as loaded, before redaction
#[derive(Debug, Default)]
pub enum SettingsSnapshot {
    #[default]
    Unavailable,
    Loaded(Value),
    Failed(String),
}

impl SettingsSnapshot {
    /// Snapshot any serializable settings value
    pub fn from_serialize<T: Serialize>(settings: &T) -> Self {
        serde_json::to_value(settings)
            .map_or_else(|error| Self::Failed(error.to_string()), Self::Loaded)
    }
}

/// Redacted diagnostics for bug reports and live gate evidence
#[derive(Debug, Serialize)]
pub struct Bundle {
    pub schema: u32,
    pub created_unix: u64,
    pub app_version: String,
    pub system: SystemInfo,
    pub backends: BTreeMap<String, String>,
    pub capabilities: BTreeMap<String, String>,
    pub settings: Value,
    /// Recent log files, oldest first
    pub logs: Vec<LogFile>,
    /// Newest crash reports, oldest first
    pub crashes: Vec<CrashFile>,
    /// Problems met while collecting
    pub notes: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct LogFile {
    pub name: String,
    /// Older lines were dropped to fit the size limit
    pub truncated: bool,
    pub lines: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct CrashFile {
    pub name: String,
    pub truncated: bool,
    pub report: String,
}

impl Bundle {
    /// Gather and redact everything in `sources`
    #[must_use]
    pub fn collect(sources: BundleSources, redactor: &Redactor) -> Self {
        let mut notes = Vec::new();
        let system = redact_system(SystemInfo::collect(), redactor);
        let (logs, crashes) = read_log_dir(sources.log_dir.as_deref(), redactor, &mut notes);
        let redact_map = |map: BTreeMap<String, String>| {
            map.into_iter()
                .map(|(key, value)| (redactor.text(&key), redactor.text(&value)))
                .collect()
        };
        Self {
            schema: BUNDLE_SCHEMA,
            created_unix: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs()),
            app_version: sources.app_version,
            system,
            backends: redact_map(sources.backends),
            capabilities: redact_map(sources.capabilities),
            settings: match sources.settings {
                SettingsSnapshot::Unavailable => Value::Null,
                SettingsSnapshot::Loaded(value) => redactor.value(&value),
                SettingsSnapshot::Failed(error) => json!({ "error": redactor.text(&error) }),
            },
            logs,
            crashes,
            notes,
        }
    }

    /// Pretty-printed JSON
    ///
    /// # Errors
    /// Returns an error if serialization fails
    pub fn to_json(&self) -> Result<String, Error> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Write the bundle to `path`, replacing an existing file
    ///
    /// # Errors
    /// Returns serialization or filesystem errors
    pub fn write(&self, path: &Path) -> Result<(), Error> {
        fs::write(path, self.to_json()?)?;
        Ok(())
    }
}

fn redact_system(mut system: SystemInfo, redactor: &Redactor) -> SystemInfo {
    for value in system
        .session
        .values_mut()
        .chain(&mut system.distribution)
        .chain(&mut system.kernel)
    {
        *value = redactor.text(value);
    }
    system
}

fn read_log_dir(
    dir: Option<&Path>,
    redactor: &Redactor,
    notes: &mut Vec<String>,
) -> (Vec<LogFile>, Vec<CrashFile>) {
    let Some(dir) = dir else {
        notes.push("no log directory".to_owned());
        return (Vec::new(), Vec::new());
    };
    let mut names: Vec<String> = match fs::read_dir(dir) {
        Ok(entries) => entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect(),
        Err(error) => {
            notes.push(redactor.text(&format!("cannot list log directory: {error}")));
            return (Vec::new(), Vec::new());
        }
    };
    // Dated log names and unix-second crash names both sort chronologically
    names.sort_unstable();
    let mut note = |name: &str, error: &io::Error| {
        notes.push(redactor.text(&format!("cannot read {name}: {error}")));
    };

    let mut logs = Vec::new();
    let mut budget = MAX_LOG_BYTES;
    for name in names.iter().rev().filter(|name| is_log_file(name)) {
        if budget == 0 {
            break;
        }
        match read_tail(&dir.join(name), budget) {
            Ok(tail) => {
                budget = budget.saturating_sub(tail.bytes);
                logs.push(LogFile {
                    name: redactor.text(name),
                    truncated: tail.truncated,
                    lines: tail.text.lines().map(|line| redactor.text(line)).collect(),
                });
            }
            Err(error) => note(name, &error),
        }
    }
    logs.reverse();

    let mut crashes = Vec::new();
    for name in names
        .iter()
        .rev()
        .filter(|name| is_crash_file(name))
        .take(MAX_CRASH_FILES)
    {
        match read_tail(&dir.join(name), MAX_CRASH_BYTES) {
            Ok(tail) => crashes.push(CrashFile {
                name: redactor.text(name),
                truncated: tail.truncated,
                report: redactor.text(&tail.text),
            }),
            Err(error) => note(name, &error),
        }
    }
    crashes.reverse();
    (logs, crashes)
}

fn is_crash_file(name: &str) -> bool {
    name.starts_with(CRASH_FILE_PREFIX)
        && Path::new(name)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("txt"))
}

fn is_log_file(name: &str) -> bool {
    name.strip_prefix(LOG_FILE_PREFIX)
        .and_then(|rest| rest.strip_suffix(LOG_FILE_SUFFIX))
        .is_some_and(|middle| middle.starts_with('.') && middle.ends_with('.'))
}

struct Tail {
    text: String,
    bytes: u64,
    truncated: bool,
}

/// The last `max` bytes of a file, starting at a whole line when cut
fn read_tail(path: &Path, max: u64) -> io::Result<Tail> {
    let mut file = File::open(path)?;
    let start = file.metadata()?.len().saturating_sub(max);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(max).read_to_end(&mut bytes)?;
    let read = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    let text = String::from_utf8_lossy(&bytes);
    let truncated = start > 0;
    let text = if truncated {
        text.split_once('\n').map_or("", |(_, rest)| rest)
    } else {
        &text
    };
    Ok(Tail {
        text: text.to_owned(),
        bytes: read,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_strings_are_redacted() {
        let redactor = Redactor::new(Some(Path::new("/home/alice")), ["alice"]);
        let system = SystemInfo {
            os: "linux",
            family: "unix",
            arch: "x86_64",
            distribution: Some("Alice's build".to_owned()),
            kernel: Some("6.12.0-alice".to_owned()),
            session: BTreeMap::from([("DESKTOP_SESSION", "/home/alice/.xsession".to_owned())]),
        };
        let system = redact_system(system, &redactor);
        assert_eq!(system.distribution.as_deref(), Some("<user>'s build"));
        assert_eq!(system.kernel.as_deref(), Some("6.12.0-<user>"));
        assert_eq!(system.session["DESKTOP_SESSION"], "~/.xsession");
    }

    #[test]
    fn newest_crash_reports_are_selected_across_suffix_digits() {
        let dir = tempfile::tempdir().unwrap();
        for index in 0..11 {
            crate::write_crash(dir.path(), &format!("panic: {index}\n")).unwrap();
        }
        let mut notes = Vec::new();
        let (_, crashes) = read_log_dir(Some(dir.path()), &Redactor::default(), &mut notes);
        let reports: Vec<_> = crashes.iter().map(|crash| crash.report.as_str()).collect();
        assert_eq!(reports, ["panic: 8\n", "panic: 9\n", "panic: 10\n"]);
        assert_eq!(notes.len(), 0);
    }

    #[test]
    fn log_file_names_match_the_rolling_pattern() {
        assert!(is_log_file("sift.2026-12-21.log"));
        assert!(is_log_file("sift.log"));
        assert!(!is_log_file("sift-other.log"));
        assert!(!is_log_file("crash-1-2.txt"));
    }

    #[test]
    fn tail_starts_at_a_whole_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sift.log");
        fs::write(&path, "first line\nsecond line\nthird\n").unwrap();
        let tail = read_tail(&path, 15).unwrap();
        assert!(tail.truncated);
        assert_eq!(tail.text, "third\n");
        let whole = read_tail(&path, 1024).unwrap();
        assert!(!whole.truncated);
        assert_eq!(whole.text.lines().count(), 3);
    }
}
