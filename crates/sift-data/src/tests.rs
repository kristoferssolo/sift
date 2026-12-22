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
            "#",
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
            stats: vec![Roll {
                id: Text(3),
                condition: Condition {
                    min: None,
                    max: None,
                    negated: false,
                },
                format: Text(8),
                handlers: vec![],
            }],
            template: Text(4),
            trades: vec![Trade {
                id: Text(5),
                text: Text(4),
            }],
        }],
        modifiers: vec![Modifier {
            id: Text(6),
            name: None,
            generation_type: Text(7),
            level: 1,
            stats: vec![Text(3)],
        }],
        search: Search {
            limit: 250,
            pools: vec![Pool {
                name: Text(0),
                classes: vec![0],
                mods: vec![PoolMod {
                    modifier: 0,
                    lines: vec![PoolLine {
                        texts: vec![Text(4)],
                        stat: Some(Text(3)),
                    }],
                }],
            }],
        },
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
        let future = zstd::bulk::compress(&[3, 1], 1)?;
        assert!(matches!(
            Tables::load(Game::Poe1, &future),
            Err(Error::Schema(3))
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
fn rejects_pool_rows_outside_their_tables() {
    let mut class = fixture();
    class.search.pools[0].classes = vec![1];
    let mut modifier = fixture();
    modifier.search.pools[0].mods[0].modifier = 1;
    let mut text = fixture();
    text.search.pools[0].mods[0].lines[0].texts.clear();
    for tables in [class, modifier, text] {
        assert!(matches!(tables.encode(Game::Poe1), Err(Error::Reference)));
    }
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

#[test]
fn embedded_baselines_cover_both_games() {
    check(|| {
        for game in [Game::Poe1, Game::Poe2] {
            let tables = baseline(game)?;
            if game == Game::Poe2 {
                assert!(
                    tables
                        .bases
                        .iter()
                        .any(|b| tables.text(b.name) == Some("Blasphemy"))
                );
            }
            assert!(tables.bases.len() > 1000);
            assert!(tables.modifiers.len() > 10000);
            assert!(
                tables
                    .descriptions
                    .iter()
                    .filter(|d| !d.trades.is_empty())
                    .count()
                    > 1000
            );
        }
        Ok(())
    });
}
