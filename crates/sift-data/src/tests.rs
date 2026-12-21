use super::*;

fn check(test: impl FnOnce() -> Result<(), Error>) {
    let result = test();
    assert!(result.is_ok(), "{result:?}");
}

fn fixture() -> Tables {
    Tables {
        patch: "test-1".into(),
        sources: vec![Source {
            name: "synthetic".into(),
            revision: "v1".into(),
        }],
        strings: [
            "Tool",
            "base/1",
            "Chisel",
            "precision",
            "+# precision",
            "trade.1",
            "mod/1",
            "prefix",
        ]
        .map(String::from)
        .into(),
        classes: vec![Text(0)],
        bases: vec![Base {
            id: Text(1),
            name: Text(2),
            class: 0,
        }],
        descriptions: vec![Description {
            stats: vec![Text(3)],
            template: Text(4),
            trade_ids: vec![Text(5)],
        }],
        modifiers: vec![Modifier {
            id: Text(6),
            name: None,
            generation_type: Text(7),
            level: 1,
            stats: vec![Text(3)],
        }],
    }
}

#[test]
fn round_trip_is_deterministic_for_each_game() {
    check(|| {
        for game in [Game::Poe1, Game::Poe2] {
            let bytes = fixture().encode(game)?;
            let decoded = Tables::load(game, &bytes)?;
            assert_eq!(decoded, fixture());
            assert_eq!(decoded.encode(game)?, bytes);
        }
        Ok(())
    });
}

#[test]
fn rejects_incompatible_headers_and_trailing_bytes() {
    check(|| {
        let mut bytes = fixture().encode(Game::Poe1)?;
        assert!(matches!(
            Tables::load(Game::Poe2, &bytes),
            Err(Error::Game(1))
        ));
        bytes.push(0);
        assert!(matches!(
            Tables::load(Game::Poe1, &bytes),
            Err(Error::Trailing)
        ));
        let future = zstd::bulk::compress(&[2, 1], 1)?;
        assert!(matches!(
            Tables::load(Game::Poe1, &future),
            Err(Error::Schema(2))
        ));
        assert!(matches!(
            Tables::load(Game::Poe1, b"bad"),
            Err(Error::Frame(_))
        ));
        Ok(())
    });
}

#[test]
fn validates_references_after_decoding() {
    check(|| {
        let mut tables = fixture();
        tables.classes = vec![Text(u32::MAX)];
        let raw = postcard::to_stdvec(&(SCHEMA, 1_u8, tables))?;
        let bytes = zstd::bulk::compress(&raw, 1)?;
        assert!(matches!(
            Tables::load(Game::Poe1, &bytes),
            Err(Error::Reference)
        ));
        Ok(())
    });
}

#[test]
fn rejects_missing_provenance_and_trade_joins() {
    let mut tables = fixture();
    tables.sources.clear();
    assert!(matches!(tables.encode(Game::Poe1), Err(Error::Metadata)));
    let mut tables = fixture();
    tables.descriptions.clear();
    assert!(matches!(tables.encode(Game::Poe2), Err(Error::Incomplete)));
}
