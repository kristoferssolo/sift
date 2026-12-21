//! Panic hook that leaves a crash file next to the logs

use std::{
    backtrace::Backtrace,
    fmt::Write as _,
    fs::{self, OpenOptions},
    io::{self, ErrorKind, Write as _},
    panic::{self, PanicHookInfo},
    path::{Path, PathBuf},
    process, thread,
    time::{SystemTime, UNIX_EPOCH},
};

/// Crash files are named `crash-<unix milliseconds>-<pid>-<nn>.txt`, which sort
/// chronologically
pub const CRASH_FILE_PREFIX: &str = "crash-";

/// Write a crash file into `dir` on every panic, then run the previous hook
///
/// The file is written synchronously from the panicking thread, before unwinding, so it
/// survives even when the process aborts afterwards
pub fn install_panic_hook(dir: PathBuf, app_version: &'static str) {
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let report = render_crash(info, app_version, &Backtrace::force_capture());
        match write_crash(&dir, &report) {
            Ok(path) => tracing::error!(
                target: "sift::panic",
                crash_file = %path.display(),
                "{}",
                first_line(&report),
            ),
            Err(error) => tracing::error!(
                target: "sift::panic",
                %error,
                "cannot write crash file",
            ),
        }
        previous(info);
    }));
}

/// Plain-text crash report
#[must_use]
pub fn render_crash(info: &PanicHookInfo<'_>, app_version: &str, backtrace: &Backtrace) -> String {
    let message = info.payload_as_str().unwrap_or("non-string panic payload");
    let location = info.location().map_or_else(
        || "unknown".to_owned(),
        |location| {
            format!(
                "{}:{}:{}",
                location.file(),
                location.line(),
                location.column()
            )
        },
    );
    let current = thread::current();
    let mut report = String::new();
    let _ = writeln!(report, "panic: {message}");
    let _ = writeln!(report, "location: {location}");
    let _ = writeln!(report, "thread: {}", current.name().unwrap_or("unnamed"));
    let _ = writeln!(report, "version: {app_version}");
    let _ = writeln!(
        report,
        "os: {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let _ = writeln!(report, "unix_time: {}", unix_seconds());
    let _ = writeln!(report, "\nbacktrace:\n{backtrace}");
    report
}

/// Attempts at a free crash file name before giving up; at most two digits so names
/// keep sorting chronologically
const MAX_NAME_ATTEMPTS: u32 = 100;

/// Write `report` to a new crash file in `dir`, creating the directory. Never replaces
/// an existing report, so concurrent panics each keep their own file
///
/// # Errors
/// Returns the filesystem error, or `AlreadyExists` when no free name was found
pub fn write_crash(dir: &Path, report: &str) -> io::Result<PathBuf> {
    write_crash_at(dir, unix_millis(), report)
}

fn write_crash_at(dir: &Path, millis: u128, report: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let stamp = format!("{CRASH_FILE_PREFIX}{millis:013}-{}", process::id());
    for attempt in 0..MAX_NAME_ATTEMPTS {
        let path = dir.join(format!("{stamp}-{attempt:02}.txt"));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(report.as_bytes())?;
                return Ok(path);
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        ErrorKind::AlreadyExists,
        "no free crash file name",
    ))
}

fn first_line(report: &str) -> &str {
    report.lines().next().unwrap_or_default()
}

fn unix_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis())
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crash_file_lands_in_a_created_directory() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("logs");
        let path = write_crash(&nested, "panic: boom\n").unwrap();
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with(CRASH_FILE_PREFIX));
        assert_eq!(path.extension().and_then(|ext| ext.to_str()), Some("txt"));
        assert_eq!(fs::read_to_string(path).unwrap(), "panic: boom\n");
    }

    #[test]
    fn reports_in_the_same_instant_keep_separate_sorted_files() {
        let dir = tempfile::tempdir().unwrap();
        let paths: Vec<_> = (0..11)
            .map(|index| write_crash_at(dir.path(), 1, &format!("panic: {index}\n")).unwrap())
            .collect();
        for (index, path) in paths.iter().enumerate() {
            assert_eq!(
                fs::read_to_string(path).unwrap(),
                format!("panic: {index}\n")
            );
        }
        let mut sorted = paths.clone();
        sorted.sort();
        assert_eq!(sorted, paths);
    }
}
