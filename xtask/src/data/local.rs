//! Local trade stat ids that the repoe-fork `PoE2` export drops
//!
//! repoe-fork joins trade stats to stat translations by text. `PoE2` trade
//! texts of local stats end in ` (Local)`, as `# to Evasion Rating (Local)`
//! does, so they never join, and a local translation gets the trade ids of
//! the global stat with the same text. Exiled Exchange 2 records each game
//! stat id with its trade ids, local ones included. `PoE1` exports already
//! carry the local ids.

use std::collections::{BTreeMap, BTreeSet};

use color_eyre::eyre::{Result, ensure};
use serde::Deserialize;

use crate::data::{TradeStat, Translation};

/// Exiled Exchange 2 stat record; `resolve` records nest their variants
/// under `stats`
#[derive(Deserialize)]
struct Record {
    id: Option<String>,
    trade: Option<RecordTrade>,
    #[serde(default)]
    stats: Vec<Self>,
}

#[derive(Deserialize)]
struct RecordTrade {
    /// Modifier source to trade ids; null for stats the trade site lacks
    ids: Option<BTreeMap<String, Vec<String>>>,
}

impl Record {
    fn collect(self, out: &mut BTreeMap<String, BTreeSet<String>>) {
        if let Some(id) = self.id {
            let trades = self.trade.and_then(|t| t.ids).into_iter().flat_map(|ids| {
                ids.into_values()
                    .flatten()
                    .filter(|id| number(id).is_some())
            });
            out.entry(id).or_default().extend(trades);
        }
        for nested in self.stats {
            nested.collect(out);
        }
    }
}

/// Game stat id to the trade stat ids of every record for it, read from
/// Exiled Exchange 2 `stats.ndjson`; pseudo ids are skipped
pub(super) fn records(ndjson: &[u8]) -> Result<BTreeMap<String, BTreeSet<String>>> {
    let mut ids = BTreeMap::new();
    for line in ndjson.split(|b| *b == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        serde_json::from_slice::<Record>(line)?.collect(&mut ids);
    }
    Ok(ids)
}

/// Number of a trade stat id, without the option suffix of `stat_1|2`
fn number(id: &str) -> Option<&str> {
    let (_, number) = id.split_once("stat_")?;
    Some(number.split_once('|').map_or(number, |(number, _)| number))
}

/// Give local stats the local trade ids the export drops
///
/// A translation is corrected when `records` names trade ids for one of its
/// `local_` stats and none of those ids appears anywhere in the export. Its
/// trades become those ids, with its trade text plus ` (Local)` as the trade
/// site shows it. Returns the number of corrected translations.
pub(super) fn localize(
    rows: &mut [Translation],
    records: &BTreeMap<String, BTreeSet<String>>,
) -> Result<usize> {
    let present: BTreeSet<String> = rows
        .iter()
        .flat_map(|row| &row.trade_stats)
        .filter_map(|trade| number(&trade.id).map(str::to_owned))
        .collect();
    let fixed = rows
        .iter_mut()
        .map(|row| restore(row, &present, records))
        .collect::<Result<Vec<bool>>>()?;
    Ok(fixed.into_iter().filter(|fixed| *fixed).count())
}

/// Replace the trades of one translation when its local trade ids were
/// dropped; returns whether it did
fn restore(
    row: &mut Translation,
    present: &BTreeSet<String>,
    records: &BTreeMap<String, BTreeSet<String>>,
) -> Result<bool> {
    let ids: BTreeSet<&String> = row
        .ids
        .iter()
        .filter(|stat| stat.starts_with("local_"))
        .filter_map(|stat| records.get(stat))
        .flatten()
        .collect();
    let dropped = !ids.is_empty()
        && ids
            .iter()
            .all(|id| number(id).is_some_and(|n| !present.contains(n)));
    let Some(first) = row.trade_stats.first().filter(|_| dropped) else {
        return Ok(false);
    };
    ensure!(
        row.trade_stats.iter().all(|t| t.text == first.text),
        "local stats {:?} join several trade texts",
        row.ids
    );
    let text = format!("{} (Local)", first.text);
    row.trade_stats = ids
        .into_iter()
        .map(|id| TradeStat {
            id: id.clone(),
            text: text.clone(),
        })
        .collect();
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORDS: &str = concat!(
        r##"{"ref":"# to Spirit","trade":{"ids":{"explicit":["explicit.stat_9"]}},"id":"local_spirit"}"##,
        "\n",
        r##"{"ref":"# Crafted Modifiers","trade":{"ids":{"pseudo":["pseudo.pseudo_crafted"]}}}"##,
        "\n",
        r##"{"resolve":{"strat":"select"},"stats":["##,
        r##"{"trade":{"ids":{"explicit":["explicit.stat_3"],"rune":["rune.stat_3"]}},"id":"local_energy_shield"},"##,
        r##"{"trade":{"ids":{"explicit":["explicit.stat_2"]}},"id":"base_maximum_energy_shield"}]}"##,
        "\n",
        r##"{"trade":{"ids":null},"id":"local_attack_speed_+%"}"##,
        "\n",
    );

    const ROWS: &str = r##"[
        {"ids":["local_energy_shield"],"trade_stats":[
            {"id":"explicit.stat_2","text":"# to maximum Energy Shield"},
            {"id":"implicit.stat_2","text":"# to maximum Energy Shield"}]},
        {"ids":["base_maximum_energy_shield"],"trade_stats":[
            {"id":"explicit.stat_2","text":"# to maximum Energy Shield"}]},
        {"ids":["local_spirit"],"trade_stats":[
            {"id":"explicit.stat_9","text":"# to Spirit"}]},
        {"ids":["local_attack_speed_+%"],"trade_stats":[
            {"id":"explicit.stat_5","text":"#% increased Attack Speed"}]}
    ]"##;

    fn trades(row: &Translation) -> Vec<(&str, &str)> {
        row.trade_stats
            .iter()
            .map(|t| (t.id.as_str(), t.text.as_str()))
            .collect()
    }

    #[test]
    fn records_read_nested_variants_and_skip_pseudo_ids() {
        let records = records(RECORDS.as_bytes()).unwrap();
        let ids = |stat: &str| records[stat].iter().map(String::as_str).collect::<Vec<_>>();
        assert_eq!(
            ids("local_energy_shield"),
            ["explicit.stat_3", "rune.stat_3"]
        );
        assert_eq!(ids("base_maximum_energy_shield"), ["explicit.stat_2"]);
        assert_eq!(ids("local_attack_speed_+%"), Vec::<&str>::new());
        assert_eq!(records.len(), 4);
    }

    #[test]
    fn local_rows_get_the_dropped_local_ids() {
        let records = records(RECORDS.as_bytes()).unwrap();
        let mut rows: Vec<Translation> = serde_json::from_str(ROWS).unwrap();
        assert_eq!(localize(&mut rows, &records).unwrap(), 1);
        assert_eq!(
            trades(&rows[0]),
            [
                ("explicit.stat_3", "# to maximum Energy Shield (Local)"),
                ("rune.stat_3", "# to maximum Energy Shield (Local)"),
            ]
        );
        // The global row, a local row whose id already joined and a local
        // stat without trade ids keep their trades
        assert_eq!(
            trades(&rows[1]),
            [("explicit.stat_2", "# to maximum Energy Shield")]
        );
        assert_eq!(trades(&rows[2]), [("explicit.stat_9", "# to Spirit")]);
        assert_eq!(
            trades(&rows[3]),
            [("explicit.stat_5", "#% increased Attack Speed")]
        );
    }
}
