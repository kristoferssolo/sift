use sift_store::{Cache, Error, Settings, State};
use sqlx::{SqlitePool, sqlite::SqliteConnectOptions};
use std::{fs, time::Duration};
use tempfile::tempdir;

#[test]
fn settings_migrate_both_steps_and_back_up_original() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let raw = "# old\nschema = 1\n[game]\nscale = 2\n[global]\nlocale = 'en'";
    fs::write(&path, raw).unwrap();
    let mut settings = Settings::load(dir.path()).unwrap();
    assert_eq!(settings.schema(), 3);
    assert_eq!(
        settings.global.get("locale").and_then(toml::Value::as_str),
        Some("en")
    );
    assert_eq!(
        settings.poe1.get("scale").and_then(toml::Value::as_integer),
        Some(2)
    );
    settings.poe2.insert("scale".into(), 4.into());
    settings.save(dir.path()).unwrap();
    assert_eq!(
        fs::read_to_string(dir.path().join("settings.toml.bak")).unwrap(),
        raw
    );
    let next = Settings::load(dir.path()).unwrap();
    assert_eq!(next.poe1, settings.poe1);
    assert_eq!(next.poe2, settings.poe2);
    assert_eq!(next.global, settings.global);
}

#[test]
fn newer_settings_survive_stale_writers() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    fs::write(&path, "schema = 9").unwrap();
    let future = Settings::load(dir.path()).unwrap();
    for settings in [future, Settings::default()] {
        assert!(matches!(settings.save(dir.path()), Err(Error::ReadOnly(9))));
    }
    assert_eq!(fs::read_to_string(path).unwrap(), "schema = 9");
}

#[tokio::test]
async fn a_prefix_lists_its_own_keys_and_reports_each_bad_value() {
    let dir = tempdir().unwrap();
    let state = State::open(dir.path()).await.unwrap();
    for (key, value) in [("a/two", "2"), ("a/one%", "1"), ("b/one", "3")] {
        state.put(key, &value).await.unwrap();
    }
    state.put("a/bad", &4).await.unwrap();
    let listed = state.list::<String>("a/").await.unwrap();
    let values: Vec<_> = listed
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_deref().ok()))
        .collect();
    assert_eq!(
        values,
        [("bad", None), ("one%", Some("1")), ("two", Some("2"))]
    );
    assert!(state.list::<String>("%").await.unwrap().is_empty());
}

#[tokio::test]
async fn state_migrates_once_and_preserves_types_across_reopen() {
    let dir = tempdir().unwrap();
    let state = State::open(dir.path()).await.unwrap();
    state.put("key", &42).await.unwrap();
    state.clone().put("key", &[1, 2]).await.unwrap();
    state.close().await.unwrap();
    let state = State::open(dir.path()).await.unwrap();
    assert_eq!(state.get::<[u8; 2]>("key").await.unwrap(), Some([1, 2]));
    assert!(matches!(
        state.get::<String>("key").await,
        Err(Error::Value(_))
    ));
    assert!(state.remove("key").await.unwrap());
    assert_eq!(state.get::<u32>("key").await.unwrap(), None);
    state.close().await.unwrap();

    let raw =
        SqlitePool::connect_with(SqliteConnectOptions::new().filename(dir.path().join("state.db")))
            .await
            .unwrap();
    let applied: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
        .fetch_one(&raw)
        .await
        .unwrap();
    assert_eq!(applied, 1);
    raw.close().await;
}

#[tokio::test]
async fn cache_reopens_expires_and_can_be_deleted() {
    let dir = tempdir().unwrap();
    let cache = Cache::open(dir.path()).await.unwrap();
    cache
        .put("x", vec![0, 255], Duration::from_secs(60))
        .await
        .unwrap();
    cache.close().await.unwrap();
    let cache = Cache::open(dir.path()).await.unwrap();
    assert_eq!(cache.get("x").await.unwrap(), Some(vec![0, 255]));
    cache.put("x", vec![1], Duration::ZERO).await.unwrap();
    assert_eq!(cache.get("x").await.unwrap(), None);
    cache.close().await.unwrap();
    fs::remove_file(dir.path().join("cache.db")).unwrap();
    Cache::open(dir.path())
        .await
        .unwrap()
        .close()
        .await
        .unwrap();
}

#[tokio::test]
async fn corrupt_state_is_reported_and_preserved_while_cache_is_rebuilt() {
    let dir = tempdir().unwrap();
    let original = dir.path().join("state.db");
    fs::write(&original, b"broken database").unwrap();
    fs::write(dir.path().join("cache.db"), b"broken database").unwrap();
    let Err(Error::Quarantined { path, .. }) = State::open(dir.path()).await else {
        panic!("expected quarantined state");
    };
    assert!(!original.try_exists().unwrap());
    assert_eq!(fs::read(path).unwrap(), b"broken database");
    let cache = Cache::open(dir.path()).await.unwrap();
    assert_eq!(cache.get("key").await.unwrap(), None);
    cache.close().await.unwrap();
}

#[tokio::test]
async fn startup_snapshot_restores_committed_state() {
    let dir = tempdir().unwrap();
    let state = State::open(dir.path()).await.unwrap();
    state.put("key", &42).await.unwrap();
    state.close().await.unwrap();
    let state = State::open(dir.path()).await.unwrap();
    state.remove("key").await.unwrap();
    state.close().await.unwrap();

    let restore = tempdir().unwrap();
    fs::copy(
        dir.path().join("state.db.bak"),
        restore.path().join("state.db"),
    )
    .unwrap();
    let restored = State::open(restore.path()).await.unwrap();
    assert_eq!(restored.get::<u32>("key").await.unwrap(), Some(42));
    restored.close().await.unwrap();
}

#[tokio::test]
async fn closing_a_pool_stops_all_clones() {
    let dir = tempdir().unwrap();
    let state = State::open(dir.path()).await.unwrap();
    let cache = Cache::open(dir.path()).await.unwrap();
    state.clone().close().await.unwrap();
    assert!(matches!(state.get::<u32>("x").await, Err(Error::Closed)));
    cache.clone().close().await.unwrap();
    assert!(matches!(cache.get("x").await, Err(Error::Closed)));
}
