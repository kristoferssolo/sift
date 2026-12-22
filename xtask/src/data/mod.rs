//! Rebuild from pinned exports with curl. Verification stays offline.
use color_eyre::eyre::{ContextCompat, Result, WrapErr, ensure};
use serde::{Deserialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use sift_data::{
    Base, Condition, Description, Modifier, Roll, Search, Source, Tables, Text, Trade,
};
use sift_game::Game;
use std::{collections::BTreeMap, fs, path::Path, process::Command};

mod local;
mod pools;

const REPOE: &str = "https://repoe-fork.github.io/";

#[derive(Deserialize)]
struct Manifest {
    poe1: Pins,
    poe2: Pins,
}
#[derive(Deserialize)]
struct Pins {
    patch: String,
    /// Characters the in-game item search accepts
    search_limit: u16,
    bundle: String,
    bases: Pin,
    classes: Pin,
    mods: Pin,
    stats: Pin,
    /// Exiled Exchange 2 stat records with the local trade ids repoe-fork
    /// lacks; only `PoE2` needs them
    local_trades: Option<Pin>,
}
#[derive(Deserialize)]
struct Pin {
    /// Path under the repoe-fork exports, or a full `https://` URL
    path: String,
    etag: String,
    sha256: String,
}

/// Lowercase hex SHA-256 of `bytes`
fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .flat_map(|byte| [byte >> 4, byte & 0x0f])
        .filter_map(|nibble| char::from_digit(u32::from(nibble), 16))
        .collect()
}

impl Pin {
    fn url(&self) -> String {
        if self.path.starts_with("https://") {
            self.path.clone()
        } else {
            format!("{REPOE}{}", self.path)
        }
    }

    fn fetch<T: DeserializeOwned>(&self) -> Result<T> {
        let url = self.url();
        serde_json::from_slice(&self.bytes(&url)?).wrap_err_with(|| format!("reading {url}"))
    }

    fn bytes(&self, url: &str) -> Result<Vec<u8>> {
        let output = Command::new("curl")
            .args([
                "-q",
                "-fsS",
                "--max-time",
                "120",
                "--write-out",
                concat!("\n%header", "{", "etag", "}"),
                "--url",
                url,
            ])
            .output()
            .wrap_err("starting curl")?;
        ensure!(
            output.status.success(),
            "fetching {url}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let pos = output
            .stdout
            .iter()
            .rposition(|b| *b == b'\n')
            .ok_or_else(|| color_eyre::eyre::eyre!("missing ETag for {url}"))?;
        let (bytes, etag) = output.stdout.split_at(pos);
        ensure!(digest(bytes) == self.sha256, "source changed: {url}");
        // GitHub Pages CDN nodes report different ETags for identical bytes,
        // so the SHA-256 pins the content and the ETag only hints at a new export
        if etag != format!("\n\"{}\"", self.etag).as_bytes() {
            eprintln!(
                "warning: {url} ETag {} differs from the pin; SHA-256 matches",
                String::from_utf8_lossy(etag).trim()
            );
        }
        Ok(bytes.to_vec())
    }
}
impl Pins {
    fn sources(&self) -> Vec<Source> {
        [&self.bases, &self.classes, &self.mods, &self.stats]
            .into_iter()
            .chain(&self.local_trades)
            .map(|p| Source {
                name: p.url(),
                revision: format!("{}:{}", p.etag, p.sha256),
            })
            .collect()
    }
}

#[derive(Deserialize)]
struct Named {
    name: String,
}
#[derive(Deserialize)]
struct Item {
    name: String,
    item_class: String,
}
#[derive(Deserialize)]
struct Mod {
    name: String,
    domain: String,
    generation_type: String,
    required_level: u32,
    spawn_weights: Vec<SpawnWeight>,
    stats: Vec<Stat>,
    text: Option<String>,
}
#[derive(Deserialize)]
struct SpawnWeight {
    tag: String,
    weight: u32,
}
#[derive(Deserialize)]
struct Stat {
    id: String,
    min: i64,
    max: i64,
}
#[derive(Deserialize)]
struct Translation {
    ids: Vec<String>,
    #[serde(rename = "English", default)]
    english: Vec<Line>,
    #[serde(default)]
    trade_stats: Vec<TradeStat>,
}
#[derive(Deserialize)]
struct Line {
    string: String,
    condition: Vec<Condition>,
    format: Vec<String>,
    index_handlers: Vec<Vec<String>>,
}
#[derive(Deserialize)]
struct TradeStat {
    id: String,
    text: String,
}

#[derive(Default)]
struct Strings {
    strings: Vec<String>,
    ids: BTreeMap<String, Text>,
}
impl Strings {
    fn intern(&mut self, value: &str) -> Result<Text> {
        if let Some(id) = self.ids.get(value) {
            return Ok(*id);
        }
        let id = Text(u32::try_from(self.strings.len())?);
        self.strings.push(value.into());
        self.ids.insert(value.into(), id);
        Ok(id)
    }
}

fn build(game: Game, pins: &Pins) -> Result<Tables> {
    let mut strings = Strings::default();
    let mut classes = Vec::new();
    let mut indices = BTreeMap::new();
    for (id, class) in pins.classes.fetch::<BTreeMap<String, Named>>()? {
        // Some released classes, including PoE2 Meta Skill Gem, have no display name.
        let name = if class.name.trim().is_empty() {
            &id
        } else {
            &class.name
        };
        let text = strings.intern(name)?;
        indices.insert(id, u32::try_from(classes.len())?);
        classes.push(text);
    }
    let mut bases = Vec::new();
    for (id, item) in pins.bases.fetch::<BTreeMap<String, Item>>()? {
        if item.name.trim().is_empty() {
            continue;
        }
        let &class = indices
            .get(&item.item_class)
            .wrap_err_with(|| format!("unknown class for {id}"))?;
        bases.push(Base {
            id: strings.intern(&id)?,
            name: strings.intern(&item.name)?,
            class,
        });
    }
    let mut modifiers = Vec::new();
    let mods: BTreeMap<String, Mod> = pins.mods.fetch()?;
    for (id, m) in &mods {
        modifiers.push(Modifier {
            id: strings.intern(id)?,
            name: (!m.name.trim().is_empty())
                .then(|| strings.intern(&m.name))
                .transpose()?,
            generation_type: strings.intern(&m.generation_type)?,
            level: m.required_level,
            stats: m
                .stats
                .iter()
                .map(|s| strings.intern(&s.id))
                .collect::<Result<_>>()?,
        });
    }
    let mut rows: Vec<Translation> = pins.stats.fetch()?;
    if let Some(pin) = &pins.local_trades {
        let url = pin.url();
        let records =
            local::records(&pin.bytes(&url)?).wrap_err_with(|| format!("reading {url}"))?;
        let count = local::localize(&mut rows, &records)?;
        ensure!(count > 0, "no local trade ids to restore from {url}");
        println!("restored local trade ids on {count} translations");
    }
    let search = Search {
        limit: pins.search_limit,
        pools: pools::build(game, &mut strings, &indices, &mods, &rows)?,
    };
    let descriptions = translate(&mut strings, rows)?;
    Ok(Tables {
        patch: pins.patch.clone(),
        sources: pins.sources(),
        strings: strings.strings,
        classes,
        bases,
        modifiers,
        descriptions,
        search,
    })
}

/// Verify committed bundles offline or rebuild both from pinned exports.
///
/// # Errors
/// Returns an error on I/O failure, invalid data, pin drift or oversize bundles.
pub fn run(check: bool) -> Result<()> {
    let manifest: Manifest = toml::from_str(include_str!("../../data.toml"))?;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/sift-data/bundles");
    let mut pending = Vec::new();
    for (game, name, pins) in [
        (Game::Poe1, "poe1", manifest.poe1),
        (Game::Poe2, "poe2", manifest.poe2),
    ] {
        let path = dir.join(format!("{name}.zst"));
        let bytes = if check {
            fs::read(&path)?
        } else {
            build(game, &pins)?.encode(game)?
        };
        let hash = digest(&bytes);
        println!("{name}: {} bytes, sha256 {hash}", bytes.len());
        ensure!(bytes.len() <= 3 * 1024 * 1024, "{name} exceeds 3 MiB");
        let tables = Tables::load(game, &bytes)?;
        ensure!(
            tables.patch == pins.patch && tables.sources == pins.sources(),
            "{name} provenance mismatch"
        );
        if check {
            ensure!(hash == pins.bundle, "{name} checksum mismatch");
        } else {
            pending.push((path, bytes));
        }
    }
    for (path, bytes) in pending {
        fs::write(path, bytes)?;
    }
    Ok(())
}

fn translate(strings: &mut Strings, rows: Vec<Translation>) -> Result<Vec<Description>> {
    let mut descriptions = Vec::new();
    for row in rows {
        for line in row.english {
            if line.string.trim().is_empty() {
                continue;
            }
            let count = row.ids.len();
            ensure!(
                line.condition.len() == count
                    && line.format.len() == count
                    && line.index_handlers.len() == count,
                "inconsistent translation metadata for {}",
                line.string
            );
            descriptions.push(Description {
                template: strings.intern(&line.string)?,
                stats: row
                    .ids
                    .iter()
                    .zip(line.condition)
                    .zip(line.format)
                    .zip(line.index_handlers)
                    .map(|(((id, condition), format), handlers)| {
                        Ok(Roll {
                            id: strings.intern(id)?,
                            condition,
                            format: strings.intern(&format)?,
                            handlers: handlers
                                .iter()
                                .map(|h| strings.intern(h))
                                .collect::<Result<_>>()?,
                        })
                    })
                    .collect::<Result<_>>()?,
                trades: row
                    .trade_stats
                    .iter()
                    .map(|t| {
                        Ok(Trade {
                            id: strings.intern(&t.id)?,
                            text: strings.intern(&t.text)?,
                        })
                    })
                    .collect::<Result<_>>()?,
            });
        }
    }
    Ok(descriptions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_is_lowercase_hex_sha256() {
        assert_eq!(
            digest(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn translation_preserves_signed_variants() {
        let rows = serde_json::from_str(r##"[{"ids":["precision"],"English":[
            {"string":"{0}% increased precision","condition":[{"min":1}],"format":["+#"],"index_handlers":[[]]},
            {"string":"{0}% reduced precision","condition":[{"max":-1}],"format":["#"],"index_handlers":[["negate"]]}
        ],"trade_stats":[{"id":"trade.1","text":"#% increased precision"}]}]"##).unwrap();
        let mut tables = sift_data::baseline(Game::Poe1).unwrap();
        let mut strings = Strings {
            strings: tables.strings,
            ..Strings::default()
        };
        tables.descriptions = translate(&mut strings, rows).unwrap();
        tables.strings = strings.strings;
        let bytes = tables.encode(Game::Poe1).unwrap();
        let decoded = Tables::load(Game::Poe1, &bytes).unwrap();
        let up = &decoded.descriptions[0].stats[0];
        let down = &decoded.descriptions[1].stats[0];
        assert_eq!(up.condition.min, Some(1));
        assert_eq!(decoded.text(up.format), Some("+#"));
        assert_eq!(up.handlers, Vec::<Text>::new());
        assert_eq!(down.condition.max, Some(-1));
        assert_eq!(decoded.text(down.handlers[0]), Some("negate"));
    }
}
