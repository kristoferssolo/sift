use std::{collections::BTreeMap, env, fs, io, path::Path};

use serde_json::{Value, json};
use sift_diag::{Bundle, BundleSources, Config, Redactor, SettingsSnapshot, build};

const SESSION: &str = "9f86d081884c7d659a2feaa0c55ad015";
const TOKEN: &str = "tok_live_Q2xhdWRlU2lmdA";
const USER: &str = "zelda";
const HOME: &str = "/home/zelda";

fn write_logs(dir: &Path) -> io::Result<()> {
    fs::write(
        dir.join("sift.2026-12-20.log"),
        format!(
            "INFO sift_net: request cookie=\"POESESSID={SESSION}\"\n\
             WARN sift_store: cannot read {HOME}/.config/sift/settings.toml\n"
        ),
    )?;
    fs::write(
        dir.join("sift.2026-12-21.log"),
        format!(
            "DEBUG sift_net: headers Authorization: Bearer {TOKEN}\n\
             INFO sift_app: started by Zelda on C:\\Users\\zelda\\AppData\n\
             INFO sift_net: refresh_token={TOKEN} expires_in=3600\n\
             INFO sift_core: stray session {SESSION}\n"
        ),
    )?;
    fs::write(
        dir.join("crash-1766300000-42.txt"),
        format!("panic: failed to open {HOME}/state.db with token={TOKEN}\n"),
    )?;
    fs::write(dir.join("unrelated.txt"), SESSION)
}

fn sources(dir: &Path) -> BundleSources {
    BundleSources {
        app_version: "0.1.0".to_owned(),
        backends: BTreeMap::from([("shell".to_owned(), "regular-window".to_owned())]),
        capabilities: BTreeMap::from([("click_through".to_owned(), "false".to_owned())]),
        settings: SettingsSnapshot::from_serialize(&json!({
            "schema": 3,
            "poesessid": SESSION,
            "poe2": { "league": "Standard", "trade": { "api_key": TOKEN } },
            "filter": format!("{HOME}/filters/strict.filter"),
            "account": USER,
        })),
        log_dir: Some(dir.to_owned()),
    }
}

fn assert_clean(json: &str, secrets: &[&str]) {
    let lower = json.to_ascii_lowercase();
    for secret in secrets {
        assert!(
            !lower.contains(&secret.to_ascii_lowercase()),
            "bundle leaks {secret:?}:\n{json}"
        );
    }
}

#[test]
fn bundle_never_contains_secrets_paths_or_user_names() {
    let dir = tempfile::tempdir().unwrap();
    write_logs(dir.path()).unwrap();
    let redactor = Redactor::new(Some(Path::new(HOME)), [USER]);

    let bundle = Bundle::collect(sources(dir.path()), &redactor);
    let out = dir.path().join("bundle.json");
    bundle.write(&out).unwrap();
    let json = fs::read_to_string(&out).unwrap();

    assert_clean(&json, &[SESSION, TOKEN, USER, HOME, "/home/"]);
    let value: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["settings"]["poesessid"], "<redacted>");
    assert_eq!(value["settings"]["poe2"]["trade"]["api_key"], "<redacted>");
    assert_eq!(value["settings"]["poe2"]["league"], "Standard");
    assert_eq!(value["settings"]["filter"], "~/filters/strict.filter");
    assert_eq!(value["backends"]["shell"], "regular-window");
    assert_eq!(value["logs"].as_array().unwrap().len(), 2);
    assert_eq!(value["logs"][0]["name"], "sift.2026-12-20.log");
    assert_eq!(
        value["logs"][1]["lines"][1],
        "INFO sift_app: started by <user> on C:\\Users\\<user>\\AppData"
    );
    assert_eq!(value["crashes"].as_array().unwrap().len(), 1);
}

#[test]
fn bundle_from_the_environment_hides_the_real_home_directory() {
    let Some(home) = env::home_dir() else {
        return;
    };
    let home = home.to_str().unwrap().to_owned();
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("sift.2026-12-21.log"),
        format!("INFO sift_store: settings at {home}/settings.toml\n"),
    )
    .unwrap();
    let bundle = Bundle::collect(
        BundleSources {
            log_dir: Some(dir.path().to_owned()),
            ..BundleSources::default()
        },
        &Redactor::from_env(),
    );
    let json = bundle.to_json().unwrap();
    assert_clean(&json, &[&home]);
    assert!(json.contains("~/settings.toml") || json.contains("~\\\\settings.toml"));
}

#[test]
fn missing_log_directory_is_noted_not_fatal() {
    let bundle = Bundle::collect(
        BundleSources {
            log_dir: Some(Path::new("/nonexistent/sift-diag-test").to_owned()),
            settings: SettingsSnapshot::Failed("invalid settings".to_owned()),
            ..BundleSources::default()
        },
        &Redactor::default(),
    );
    assert_eq!(bundle.logs.len(), 0);
    assert_eq!(bundle.notes.len(), 1);
    assert_eq!(bundle.settings, json!({ "error": "invalid settings" }));
}

#[test]
fn secrets_logged_through_the_file_formatter_are_redacted() {
    let dir = tempfile::tempdir().unwrap();
    let config = Config {
        log_dir: Some(dir.path().to_owned()),
        filter: "info".to_owned(),
        ring_capacity: 8,
        app_version: "0.0.0-test",
    };
    let (subscriber, diagnostics, problems) = build(&config);
    assert_eq!(problems.len(), 0);
    tracing::subscriber::with_default(subscriber, || {
        let body = format!(r#"{{"access_token":"{TOKEN}","poesessid":"{SESSION}"}}"#);
        tracing::info!(body = body.as_str(), "token response");
        tracing::info!(cookie = %format!("POESESSID={SESSION}"), "request");
        let login = json!({ "password": r"pre\SuffixFragment", "api_key": r"\LeadingSecret" });
        tracing::info!(body = login.to_string().as_str(), "login");
    });
    // Dropping the guard flushes the writer thread
    drop(diagnostics);

    let bundle = Bundle::collect(
        BundleSources {
            log_dir: Some(dir.path().to_owned()),
            ..BundleSources::default()
        },
        &Redactor::default(),
    );
    let json = bundle.to_json().unwrap();
    assert_clean(&json, &[SESSION, TOKEN, "SuffixFragment", "LeadingSecret"]);
    let lines: Vec<&String> = bundle.logs.iter().flat_map(|log| &log.lines).collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].contains(r#"body="{\"access_token\":\"<redacted>\""#));
}
