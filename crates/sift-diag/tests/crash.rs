use std::{fs, panic};

use sift_diag::{CRASH_FILE_PREFIX, install_panic_hook};

#[test]
fn panic_hook_writes_a_crash_file_and_keeps_unwinding() {
    let dir = tempfile::tempdir().unwrap();
    install_panic_hook(dir.path().to_owned(), "9.9.9-test");

    let outcome = panic::catch_unwind(|| panic!("boom at {}", 1));
    assert!(outcome.is_err());

    let crashes: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(crashes.len(), 1);
    let name = crashes[0].file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with(CRASH_FILE_PREFIX));
    let report = fs::read_to_string(&crashes[0]).unwrap();
    assert!(report.starts_with("panic: boom at 1\n"));
    assert!(report.contains("version: 9.9.9-test"));
    assert!(report.contains("crash.rs:"));
    assert!(report.contains("backtrace:"));
}
