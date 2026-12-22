//! Ways to get a search below the game's length limit

use std::cmp::Reverse;

use crate::{
    engine::{Engine, Frame, Selection, pool::Entry},
    outcome::{Error, Reduced, SearchText, TooLong},
    request::Mode,
};

pub(super) fn too_long(
    engine: &Engine,
    frame: &Frame,
    selection: &Selection<'_>,
    search: SearchText,
) -> Result<TooLong, Error> {
    Ok(TooLong {
        search,
        limit: engine.limit(),
        reduced: reduce(engine, frame, selection)?,
        split: engine.split(frame, selection)?,
    })
}

#[derive(Clone, Copy)]
struct Droppable<'e> {
    entry: &'e Entry,
    wanted: bool,
    weight: usize,
}

/// Drop as few entries as possible, the ones that cost most text first
fn reduce(
    engine: &Engine,
    frame: &Frame,
    selection: &Selection<'_>,
) -> Result<Option<Reduced>, Error> {
    let ranked = rank(engine, frame, selection)?;
    let without = |dropped: &[Droppable<'_>]| {
        let mut rest = selection.clone();
        for entries in [&mut rest.wanted, &mut rest.unwanted] {
            entries.retain(|entry| !dropped.iter().any(|d| d.entry.id() == entry.id()));
        }
        let search = engine.compose(frame, &rest)?;
        Ok(search.filter(|search| search.length() <= engine.limit()))
    };

    // Smallest number of leading entries whose loss is enough
    let (mut low, mut high) = (1, ranked.len());
    let Some(mut search) = without(&ranked)? else {
        return Ok(None);
    };
    while low < high {
        let middle = low.midpoint(high);
        if let Some(shorter) = without(ranked.get(..middle).unwrap_or_default())? {
            search = shorter;
            high = middle;
        } else {
            low = middle.saturating_add(1);
        }
    }
    let mut dropped: Vec<Droppable<'_>> = ranked.into_iter().take(high).collect();
    // Dropping one entry can make room for others
    let mut at = dropped.len();
    while let Some(previous) = at.checked_sub(1) {
        at = previous;
        let mut fewer = dropped.clone();
        fewer.remove(at);
        if fewer.is_empty() {
            break;
        }
        if let Some(longer) = without(&fewer)? {
            search = longer;
            dropped = fewer;
        }
    }
    Ok(Some(Reduced {
        drop: dropped.iter().map(|d| d.entry.id().clone()).collect(),
        search,
    }))
}

/// Entries that may be dropped, most expensive first
///
/// Keeps one wanted entry, because a search without any finds other items, or
/// one unwanted entry when the search would otherwise be empty.
fn rank<'e>(
    engine: &Engine,
    frame: &Frame,
    selection: &Selection<'e>,
) -> Result<Vec<Droppable<'e>>, Error> {
    let wanted = match frame.mode {
        Mode::Any => {
            let fragments = engine.wanted(selection, &selection.wanted, &[])?;
            engine.weight(&fragments, &selection.wanted)
        }
        Mode::All => selection
            .wanted
            .iter()
            .map(|entry| {
                let fragments = engine.wanted(selection, &[*entry], &[])?;
                Ok(engine.weight(&fragments, &[*entry]).iter().sum())
            })
            .collect::<Result<_, Error>>()?,
    };
    let unwanted = engine.weight(&engine.unwanted(selection, &[])?, &selection.unwanted);
    let side = |entries: &[&'e Entry], weights: Vec<usize>, wanted| -> Vec<Droppable<'e>> {
        entries
            .iter()
            .zip(weights)
            .map(|(entry, weight)| Droppable {
                entry,
                wanted,
                weight,
            })
            .collect()
    };
    let mut ranked = side(&selection.wanted, wanted, true);
    ranked.extend(side(&selection.unwanted, unwanted, false));
    ranked.sort_by_key(|d| (Reverse(d.weight), d.entry.id()));
    let cheapest_wanted = ranked.iter().rposition(|d| d.wanted);
    if let Some(kept) = cheapest_wanted {
        ranked.remove(kept);
    } else if frame.is_empty() {
        ranked.pop();
    }
    Ok(ranked)
}
