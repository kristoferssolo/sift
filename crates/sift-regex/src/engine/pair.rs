//! Two pieces of one line joined by `.*`, for modifiers whose every piece
//! some other modifier shows too
//!
//! "Monsters have #% increased Area of Effect" is the usual case: other
//! modifiers start or end the same way, but only this one does both.

use std::collections::BTreeMap;

use crate::engine::{
    bits::Bits,
    fragment::{Boundaries, Fragment, MIN_LEN},
    pool::{Catalog, Document, Entry},
};

const MAX_LEN: usize = 16;

/// Pairs for the entries that `fragments` cannot tell apart
pub(super) fn pairs(
    catalog: &Catalog,
    fixed: &[String],
    names: &Boundaries,
    fragments: &[Fragment],
) -> Vec<Fragment> {
    let mut texts: Option<Texts<'_>> = None;
    let mut out = Vec::new();
    for entry in &catalog.entries {
        let mut rest = entry.documents.clone();
        for fragment in fragments
            .iter()
            .filter(|f| f.touches.is_subset(&entry.documents))
        {
            rest.remove_all(&fragment.covers);
        }
        while let Some(document) = rest.first() {
            let texts = texts.get_or_insert_with(|| Texts::new(catalog, fixed, names));
            let pair = catalog
                .documents
                .get(document)
                .into_iter()
                .flat_map(|d| own_lines(d, entry))
                .filter_map(|line| texts.shortest(line, document, &entry.documents))
                .min_by(|a, b| (a.text.len(), &a.text).cmp(&(b.text.len(), &b.text)));
            let Some(pair) = pair else { break };
            rest.remove_all(&pair.covers);
            out.push(pair);
        }
    }
    out
}

/// One wording of each line the document shows for `entry`
fn own_lines<'d>(document: &'d Document, entry: &Entry) -> impl Iterator<Item = &'d String> {
    document
        .shown
        .iter()
        .filter(|wordings| wordings.iter().any(|text| entry.lines().contains(text)))
        .filter_map(|wordings| wordings.first())
}

/// Everything the pool can show
struct Texts<'c> {
    catalog: &'c Catalog,
    /// Modifier lines with the documents that can show them
    lines: BTreeMap<&'c str, (String, Bits)>,
    /// Text that shares lines with names, or that every item can show
    loose: Vec<String>,
    names: &'c Boundaries,
}

struct Piece<'t> {
    text: &'t str,
    /// Where the first occurrence in each modifier line ends and the last
    /// one starts
    spans: Vec<Option<(usize, usize)>>,
    /// Whether an item can show it outside its modifiers
    loose: bool,
}

impl<'c> Texts<'c> {
    fn new(catalog: &'c Catalog, fixed: &[String], names: &'c Boundaries) -> Self {
        let mut lines = BTreeMap::new();
        for (at, document) in catalog.documents.iter().enumerate() {
            for text in document.shown.iter().flatten().chain(&document.rewards) {
                lines
                    .entry(text.as_str())
                    .or_insert_with(|| {
                        let documents = Bits::new(catalog.documents.len());
                        (text.to_ascii_lowercase(), documents)
                    })
                    .1
                    .insert(at);
            }
        }
        let loose = catalog
            .documents
            .iter()
            .flat_map(|document| &document.names)
            .chain(&catalog.bases)
            .chain(fixed)
            .map(|text| text.to_ascii_lowercase())
            .collect();
        Self {
            catalog,
            lines,
            loose,
            names,
        }
    }

    /// Shortest pair from `line` that always matches `document` and nothing
    /// outside `allowed`
    fn shortest(&self, line: &str, document: usize, allowed: &Bits) -> Option<Fragment> {
        let line = line.to_ascii_lowercase();
        let pieces = self.pieces(&line);
        let mut best: Option<Fragment> = None;
        for first in pieces.iter().filter(|p| !p.text.starts_with(' ')) {
            for last in pieces.iter().filter(|p| !p.text.ends_with(' ')) {
                let text = format!("{}.*{}", first.text, last.text);
                // Pieces are sorted, so the rest are no better
                if best
                    .as_ref()
                    .is_some_and(|b| (text.len(), &text) >= (b.text.len(), &b.text))
                {
                    break;
                }
                if let Some(touches) = self.touches(first, last, allowed) {
                    let covers = self.covers(first, last, &touches);
                    if covers.contains(document) {
                        best = Some(Fragment {
                            text,
                            covers,
                            touches,
                        });
                        break;
                    }
                }
            }
        }
        best
    }

    /// Pieces of a lowercase line, sorted by length, then text
    fn pieces<'t>(&self, line: &'t str) -> Vec<Piece<'t>> {
        let mut texts: Vec<&str> = line
            .split(|c: char| !(c.is_ascii_alphabetic() || " '%,-".contains(c)))
            .flat_map(|run| {
                (0..run.len()).flat_map(move |start| {
                    let end = run.len().min(start.saturating_add(MAX_LEN));
                    (start.saturating_add(MIN_LEN)..=end).filter_map(move |end| run.get(start..end))
                })
            })
            .collect();
        texts.sort_by_key(|text| (text.len(), *text));
        texts.dedup();
        texts
            .into_iter()
            .map(|text| Piece {
                text,
                spans: self
                    .lines
                    .values()
                    .map(|(line, _)| {
                        let first_end = line.find(text)?.saturating_add(text.len());
                        Some((first_end, line.rfind(text)?))
                    })
                    .collect(),
                loose: self.is_loose(text),
            })
            .collect()
    }

    fn is_loose(&self, text: &str) -> bool {
        let text = text.trim();
        let mut across = Bits::new(self.catalog.documents.len());
        self.names.touch(text, &mut across);
        !across.is_empty() || self.loose.iter().any(|loose| loose.contains(text))
    }

    /// Documents that can match, or `None` when others than `allowed` can
    fn touches(&self, first: &Piece<'_>, last: &Piece<'_>, allowed: &Bits) -> Option<Bits> {
        // Names and headers put any two loose texts on one line
        if first.loose && last.loose {
            return None;
        }
        let mut touches = Bits::new(self.catalog.documents.len());
        for ((a, b), (_, documents)) in first.spans.iter().zip(&last.spans).zip(self.lines.values())
        {
            if !joins(*a, *b) {
                continue;
            }
            if !documents.is_subset(allowed) {
                return None;
            }
            touches.union_with(documents);
        }
        Some(touches)
    }

    /// Documents of `touches` that match whatever wording they rolled
    fn covers(&self, first: &Piece<'_>, last: &Piece<'_>, touches: &Bits) -> Bits {
        let matching: Vec<&str> = first
            .spans
            .iter()
            .zip(&last.spans)
            .zip(self.lines.keys())
            .filter(|((a, b), _)| joins(**a, **b))
            .map(|(_, line)| *line)
            .collect();
        let mut covers = Bits::new(self.catalog.documents.len());
        for at in touches.iter() {
            let always = self.catalog.documents.get(at).is_some_and(|document| {
                document.shown.iter().any(|wordings| {
                    wordings
                        .iter()
                        .all(|text| matching.binary_search(&text.as_str()).is_ok())
                })
            });
            if always {
                covers.insert(at);
            }
        }
        covers
    }
}

/// Whether the first piece can end before the last one starts
fn joins(first: Option<(usize, usize)>, last: Option<(usize, usize)>) -> bool {
    first
        .zip(last)
        .is_some_and(|((end, _), (_, start))| end <= start)
}
