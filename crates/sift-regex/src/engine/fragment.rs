//! Short pieces of modifier text and the documents each one matches
//!
//! Fragments are plain lowercase text without numbers, so they mean the same
//! whatever a modifier rolled and need no regex escapes. A fragment that ends
//! in `$` only matches at the end of a line, and a [`pair`](super::pair) has
//! `.*` in the middle.

use std::collections::{HashMap, HashSet};

use crate::engine::{bits::Bits, pair::pairs, pool::Catalog};

/// Shorter text matches too many names the pool cannot know, such as the
/// random names of rare maps
///
/// Measured with 15 excluded modifiers against 1,709 unique item names, as a
/// stand-in for random ones: three letters hit 1.5% (maps) and 1.7%
/// (waystones) of the names, four hit 0.7% and 0.4% for 9 more characters.
pub(super) const MIN_LEN: usize = 4;
const MAX_LEN: usize = 24;

#[derive(Clone, Debug)]
pub(super) struct Fragment {
    pub(super) text: String,
    /// Documents this always matches, whatever they rolled
    pub(super) covers: Bits,
    /// Documents this can match, counting reward lines and affix names
    pub(super) touches: Bits,
}

impl Fragment {
    pub(super) fn is_anchored(&self) -> bool {
        self.text.ends_with('$')
    }

    /// Whether the fragment needs quotes
    pub(super) fn is_spaced(&self) -> bool {
        self.text.contains(' ')
    }
}

struct Matches {
    covers: Bits,
    touches: Bits,
}

/// Every fragment worth using
///
/// Of the fragments that match the same documents, only the shortest one of
/// each kind (with or without spaces, anchored or not) is kept.
pub(super) fn fragments(catalog: &Catalog, fixed: &[String]) -> Vec<Fragment> {
    let mut found = covered(catalog);
    touch(catalog, &mut found);

    for line in fixed.iter().map(|line| prepare(line)) {
        for text in pieces(&line) {
            found.remove(text);
        }
    }
    let names = Boundaries::new(catalog);
    let mut best: HashMap<(Bits, Bits, bool, bool), String> = HashMap::new();
    for (
        text,
        Matches {
            covers,
            mut touches,
        },
    ) in found
    {
        names.touch(&text, &mut touches);
        let fragment = (text.contains(' '), text.ends_with('$'));
        let key = (covers, touches, fragment.0, fragment.1);
        let kept = best.entry(key).or_insert_with(|| text.clone());
        // The text itself breaks ties, so results never depend on map order
        if (text.len(), &text) < (kept.len(), kept) {
            *kept = text;
        }
    }
    let mut out: Vec<Fragment> = best
        .into_iter()
        .map(|((covers, touches, ..), text)| Fragment {
            text,
            covers,
            touches,
        })
        .collect();
    out.extend(pairs(catalog, fixed, &names, &out));
    out.sort_by(|a, b| (a.text.len(), &a.text).cmp(&(b.text.len(), &b.text)));
    out
}

/// Pieces of shown lines with the documents that always show them
fn covered(catalog: &Catalog) -> HashMap<String, Matches> {
    let len = catalog.documents.len();
    let mut found: HashMap<String, Matches> = HashMap::new();
    for (at, document) in catalog.documents.iter().enumerate() {
        for wordings in &document.shown {
            let wordings: Vec<String> = wordings.iter().map(|text| prepare(text)).collect();
            let Some((first, others)) = wordings.split_first() else {
                continue;
            };
            let others: Vec<HashSet<&str>> =
                others.iter().map(|text| pieces(text).collect()).collect();
            for text in pieces(first).filter(|text| others.iter().all(|o| o.contains(text))) {
                if let Some(matches) = found.get_mut(text) {
                    matches.covers.insert(at);
                } else {
                    let mut covers = Bits::new(len);
                    covers.insert(at);
                    found.insert(
                        text.to_owned(),
                        Matches {
                            covers,
                            touches: Bits::new(len),
                        },
                    );
                }
            }
        }
    }
    found
}

/// Record everything a document can show that contains a piece
fn touch(catalog: &Catalog, found: &mut HashMap<String, Matches>) {
    // Many documents share their reward lines, so look each text up once
    let mut texts: HashMap<&String, Bits> = HashMap::new();
    for (at, document) in catalog.documents.iter().enumerate() {
        for text in document
            .shown
            .iter()
            .flatten()
            .chain(&document.rewards)
            .chain(&document.names)
        {
            texts
                .entry(text)
                .or_insert_with(|| Bits::new(catalog.documents.len()))
                .insert(at);
        }
    }
    for (text, documents) in texts {
        for piece in pieces(&prepare(text)) {
            if let Some(matches) = found.get_mut(piece) {
                matches.touches.union_with(&documents);
            }
        }
    }
}

/// Lowercase text with a `$` where the line ends
pub(super) fn prepare(line: &str) -> String {
    let mut line = line.to_ascii_lowercase();
    line.push('$');
    line
}

/// Every usable fragment of a prepared line
fn pieces(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| !(c.is_ascii_alphanumeric() || " '%,-$".contains(c)))
        .flat_map(|run| {
            (0..run.len()).flat_map(move |start| {
                let end = run.len().min(start.saturating_add(MAX_LEN));
                (start.saturating_add(MIN_LEN)..=end).filter_map(move |end| run.get(start..end))
            })
        })
        // The game may trim a search, and a bare word is easier to read
        .filter(|text| !text.starts_with(' ') && !text.ends_with(' ') && !text.contains(" $"))
}

/// Text across the seams of a magic item's name, such as `map of ex` in
/// "Strand Map of Exposure"
pub(super) struct Boundaries {
    /// Ends of affix names that come first, with their documents
    prefix_ends: HashMap<String, Bits>,
    /// Starts of affix names that come last, with their documents
    suffix_starts: HashMap<String, Bits>,
    base_starts: HashSet<String>,
    base_ends: HashSet<String>,
}

impl Boundaries {
    fn new(catalog: &Catalog) -> Self {
        let mut out = Self {
            prefix_ends: HashMap::new(),
            suffix_starts: HashMap::new(),
            base_starts: HashSet::new(),
            base_ends: HashSet::new(),
        };
        for (at, document) in catalog.documents.iter().enumerate() {
            for name in &document.names {
                let name = name.to_ascii_lowercase();
                let (map, parts) = if name.starts_with("of ") {
                    (&mut out.suffix_starts, starts(&name))
                } else {
                    (&mut out.prefix_ends, ends(&name))
                };
                for part in parts {
                    map.entry(part)
                        .or_insert_with(|| Bits::new(catalog.documents.len()))
                        .insert(at);
                }
            }
        }
        for base in &catalog.bases {
            let base = base.to_ascii_lowercase();
            out.base_starts.extend(starts(&base));
            out.base_ends.extend(ends(&base));
        }
        out
    }

    pub(super) fn touch(&self, text: &str, touches: &mut Bits) {
        for (at, _) in text.match_indices(' ') {
            let Some((before, after)) = text.split_at_checked(at) else {
                continue;
            };
            let after = after.trim_start_matches(' ');
            if self.base_starts.contains(after)
                && let Some(documents) = self.prefix_ends.get(before)
            {
                touches.union_with(documents);
            }
            if self.base_ends.contains(before)
                && let Some(documents) = self.suffix_starts.get(after)
            {
                touches.union_with(documents);
            }
        }
    }
}

fn starts(text: &str) -> Vec<String> {
    (1..=text.len())
        .filter_map(|end| text.get(..end).map(str::to_owned))
        .collect()
}

fn ends(text: &str) -> Vec<String> {
    (0..text.len())
        .filter_map(|start| text.get(start..).map(str::to_owned))
        .collect()
}
