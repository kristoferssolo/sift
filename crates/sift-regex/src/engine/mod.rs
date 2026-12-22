mod bits;
mod cover;
mod fixed;
mod fragment;
mod number;
mod pair;
mod pool;
mod shorten;
mod syntax;

use sift_data::Tables;
use sift_game::Game;

use crate::{
    engine::{
        bits::Bits,
        cover::{Candidate, cheapest},
        fragment::{Fragment, fragments, prepare},
        pool::Catalog,
        shorten::too_long,
        syntax::{escape, term},
    },
    outcome::{Answer, Error, Outcome, SearchText},
    property::Property,
    request::{Mode, Request, Threshold},
    tool::Tool,
};

pub use crate::engine::pool::{Entry, EntryId};

/// Search generator for one tool of one game
///
/// Building one finds the fragments of the whole pool, so keep it around and
/// call [`search`](Self::search) on every change.
#[derive(Debug)]
pub struct Engine {
    game: Game,
    tool: Tool,
    limit: usize,
    entries: Vec<Entry>,
    documents: usize,
    /// Sorted by length, then text
    fragments: Vec<Fragment>,
    /// Regex source in front of each property's number
    labels: Vec<(Property, String)>,
}

/// Entries of a request
#[derive(Clone, Debug, Default)]
struct Selection<'e> {
    wanted: Vec<&'e Entry>,
    unwanted: Vec<&'e Entry>,
}

/// The parts of a request that are the same for every selection
#[derive(Debug)]
struct Frame {
    mode: Mode,
    /// Regex source of the phrases
    wanted: Vec<String>,
    unwanted: Vec<String>,
    /// Finished terms
    thresholds: Vec<String>,
}

impl Frame {
    const fn is_empty(&self) -> bool {
        self.wanted.is_empty() && self.unwanted.is_empty() && self.thresholds.is_empty()
    }
}

impl Engine {
    /// Prepare the searches of `tool`
    ///
    /// # Errors
    /// Returns an error when the game has no such tool or `tables` belong to
    /// the other game.
    pub fn new(game: Game, tool: Tool, tables: &Tables) -> Result<Self, Error> {
        if !tool.supports(game) {
            return Err(Error::UnsupportedTool { game, tool });
        }
        let catalog = match tool.pool() {
            None => Catalog::default(),
            Some(name) => tables
                .search
                .pools
                .iter()
                .find(|pool| tables.text(pool.name) == Some(name))
                .map(|pool| Catalog::new(tables, pool))
                .ok_or(Error::MissingPool(tool))?,
        };
        let labels = Property::labels(game, tool);
        let mut fixed: Vec<String> = fixed::lines(game, tool).map(str::to_owned).collect();
        fixed.extend(labels.iter().map(|(_, label)| format!("{label}#%")));
        fixed.extend(catalog.bases.iter().cloned());

        let texts: Vec<String> = catalog
            .documents
            .iter()
            .flat_map(|d| d.shown.iter().flatten().chain(&d.rewards).chain(&d.names))
            .chain(&fixed)
            .map(|text| prepare(text))
            .collect();
        Ok(Self {
            game,
            tool,
            limit: usize::from(tables.search.limit),
            labels: labels
                .iter()
                .map(|(property, label)| {
                    let label = label.to_ascii_lowercase();
                    let shown = if tool == Tool::Custom {
                        // Any item can match, so there is no pool to check
                        label.as_str()
                    } else {
                        shortest_label(&label, &texts)
                    };
                    (*property, escape(shown))
                })
                .collect(),
            fragments: fragments(&catalog, &fixed),
            documents: catalog.documents.len(),
            entries: catalog.entries,
        })
    }

    #[must_use]
    pub const fn game(&self) -> Game {
        self.game
    }

    #[must_use]
    pub const fn tool(&self) -> Tool {
        self.tool
    }

    /// Longest search the game accepts, in characters
    #[must_use]
    pub const fn limit(&self) -> usize {
        self.limit
    }

    /// Everything a request can want or avoid, sorted by text
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Entry that `id` names, if the game data still has it
    #[must_use]
    pub fn entry(&self, id: &EntryId) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.is_named(id))
    }

    /// Properties that thresholds can use, in display order
    pub fn properties(&self) -> impl Iterator<Item = Property> + '_ {
        self.labels.iter().map(|(property, _)| *property)
    }

    /// Build the shortest search for `request`
    ///
    /// # Errors
    /// Returns an error when the request contradicts itself or asks for
    /// something the search box cannot express.
    pub fn search(&self, request: &Request) -> Result<Answer, Error> {
        let mut missing = Vec::new();
        let mut find = |ids: &[EntryId]| {
            let mut found: Vec<&Entry> = Vec::new();
            for id in ids {
                match self.entry(id) {
                    Some(entry) if !found.contains(&entry) => found.push(entry),
                    Some(_) => {}
                    None if missing.contains(id) => {}
                    None => missing.push(id.clone()),
                }
            }
            found
        };
        let selection = Selection {
            wanted: find(&request.wanted),
            unwanted: find(&request.unwanted),
        };
        let frame = self.frame(request)?;
        let lost = !request.wanted.is_empty() && selection.wanted.is_empty();
        let search = if lost && frame.wanted.is_empty() {
            // The rest alone would find items the player did not ask for
            None
        } else {
            self.compose(&frame, &selection)?
        };
        let outcome = match search {
            None => Outcome::Empty,
            Some(search) if search.length() <= self.limit => Outcome::Fits(search),
            Some(search) => Outcome::TooLong(too_long(self, &frame, &selection, search)?),
        };
        Ok(Answer { missing, outcome })
    }

    fn frame(&self, request: &Request) -> Result<Frame, Error> {
        let mut frame = Frame {
            mode: request.mode,
            wanted: Vec::new(),
            unwanted: Vec::new(),
            thresholds: Vec::new(),
        };
        for phrase in &request.phrases {
            let text = phrase.text.trim();
            if text.is_empty() || text.contains(|c: char| c == '"' || c.is_control()) {
                return Err(Error::UnsearchablePhrase(phrase.text.clone()));
            }
            let side = if phrase.wanted {
                &mut frame.wanted
            } else {
                &mut frame.unwanted
            };
            let text = escape(text);
            if !side.contains(&text) {
                side.push(text);
            }
        }
        for Threshold { property, min } in &request.thresholds {
            let (_, label) = self
                .labels
                .iter()
                .find(|(known, _)| known == property)
                .ok_or(Error::UnsupportedProperty(*property))?;
            if *min > number::MAX {
                return Err(Error::ThresholdTooHigh(*min));
            }
            if *min == 0 {
                continue;
            }
            let number = number::at_least(*min);
            let pattern = match number.as_slice() {
                [only] => format!("{label}{only}"),
                several => format!("{label}({})", several.join("|")),
            };
            let term = term(false, &[&pattern]);
            if !frame.thresholds.contains(&term) {
                frame.thresholds.push(term);
            }
        }
        Ok(frame)
    }

    /// Shortest search for a selection, or `None` when it asks for nothing
    fn compose(
        &self,
        frame: &Frame,
        selection: &Selection<'_>,
    ) -> Result<Option<SearchText>, Error> {
        let mut terms = Vec::new();
        match frame.mode {
            Mode::Any => {
                let fragments = self.wanted(selection, &selection.wanted, &frame.wanted)?;
                terms.extend(alternatives(false, &fragments, &frame.wanted));
            }
            Mode::All => {
                for entry in &selection.wanted {
                    let fragments = self.wanted(selection, &[*entry], &[])?;
                    terms.extend(alternatives(false, &fragments, &[]));
                }
                terms.extend(frame.wanted.iter().map(|phrase| term(false, &[phrase])));
            }
        }
        terms.extend(self.fixed_terms(frame, selection)?);
        Ok((!terms.is_empty()).then(|| SearchText::new(terms.join(" "))))
    }

    /// Terms every part of a split search repeats: exclusions and thresholds
    fn fixed_terms(&self, frame: &Frame, selection: &Selection<'_>) -> Result<Vec<String>, Error> {
        let fragments = self.unwanted(selection, &frame.unwanted)?;
        let mut terms = Vec::new();
        terms.extend(alternatives(true, &fragments, &frame.unwanted));
        terms.extend(frame.thresholds.iter().cloned());
        Ok(terms)
    }

    /// Searches that each find some of what `selection` wants and together
    /// find all of it, each within the limit
    fn split(
        &self,
        frame: &Frame,
        selection: &Selection<'_>,
    ) -> Result<Option<Vec<SearchText>>, Error> {
        if frame.mode == Mode::All {
            return Ok(None);
        }
        let fixed = self.fixed_terms(frame, selection)?;
        let build = |parts: &[&str]| {
            let terms: Vec<String> = std::iter::once(term(false, parts))
                .chain(fixed.iter().cloned())
                .collect();
            SearchText::new(terms.join(" "))
        };
        let wanted = self.wanted(selection, &selection.wanted, &frame.wanted)?;
        let mut parts: Vec<&str> = wanted
            .into_iter()
            .chain(frame.wanted.iter().map(String::as_str))
            .collect();
        parts.sort_by_key(|part| std::cmp::Reverse(part.len()));
        // Longest first into the first search with room
        let mut searches: Vec<Vec<&str>> = Vec::new();
        for part in parts {
            let room = searches.iter_mut().find(|search| {
                let mut longer = (*search).clone();
                longer.push(part);
                build(&longer).length() <= self.limit
            });
            if let Some(search) = room {
                search.push(part);
            } else if build(&[part]).length() <= self.limit {
                searches.push(vec![part]);
            } else {
                return Ok(None);
            }
        }
        Ok((searches.len() > 1).then(|| searches.iter().map(|parts| build(parts)).collect()))
    }

    /// Fragments that find `entries` on items without unwanted modifiers
    fn wanted(
        &self,
        selection: &Selection<'_>,
        entries: &[&Entry],
        phrases: &[String],
    ) -> Result<Vec<&str>, Error> {
        // The search hides items with unwanted modifiers either way, so
        // matching those too does no harm and can be shorter
        let hidden = self.documents(&selection.unwanted);
        for entry in entries {
            if entry.documents.is_subset(&hidden) {
                return Err(Error::Conflict(entry.id().clone()));
            }
        }
        let mut target = self.documents(entries);
        let mut allowed = target.clone();
        allowed.union_with(&hidden);
        target.remove_all(&hidden);
        self.fragments(&target, &allowed, phrases)
            .ok_or_else(|| self.indistinct(entries, &hidden))
    }

    /// Fragments that find any unwanted entry and nothing else
    fn unwanted(&self, selection: &Selection<'_>, phrases: &[String]) -> Result<Vec<&str>, Error> {
        let target = self.documents(&selection.unwanted);
        self.fragments(&target, &target, phrases)
            .ok_or_else(|| self.indistinct(&selection.unwanted, &Bits::new(self.documents)))
    }

    fn documents(&self, entries: &[&Entry]) -> Bits {
        let mut out = Bits::new(self.documents);
        for entry in entries {
            out.union_with(&entry.documents);
        }
        out
    }

    /// Shortest fragments that match all of `target` and nothing outside
    /// `allowed`, given the phrases that share their term
    fn fragments(&self, target: &Bits, allowed: &Bits, phrases: &[String]) -> Option<Vec<&str>> {
        if target.is_empty() {
            return Some(Vec::new());
        }
        let usable = |anchored| {
            self.fragments
                .iter()
                .filter(move |f| f.is_anchored() == anchored)
                .filter(|f| f.covers.intersects(target) && f.touches.is_subset(allowed))
        };
        let mut free: Vec<&Fragment> = usable(false).collect();
        // Line ends are the least certain part of the game's syntax, so they
        // are only used for what nothing else can tell apart
        let mut rest = target.clone();
        for fragment in &free {
            rest.remove_all(&fragment.covers);
        }
        if !rest.is_empty() {
            free.extend(usable(true).filter(|f| f.covers.intersects(&rest)));
        }
        let solve = |spaced: bool| {
            let candidates = free
                .iter()
                .filter(|f| spaced || !f.is_spaced())
                .map(|f| Candidate {
                    text: &f.text,
                    covers: f.covers.intersection(target),
                })
                .collect();
            cheapest(candidates, target)
        };
        let length = |texts: &Vec<&str>| alternatives(false, texts, phrases).map_or(0, |t| t.len());
        // Avoiding every space saves the quotes
        [solve(true), solve(false)]
            .into_iter()
            .flatten()
            .min_by_key(length)
    }

    fn indistinct(&self, entries: &[&Entry], hidden: &Bits) -> Error {
        let alone = |entry: &&&Entry| {
            let mut target = entry.documents.clone();
            let mut allowed = target.clone();
            allowed.union_with(hidden);
            target.remove_all(hidden);
            self.fragments(&target, &allowed, &[]).is_none()
        };
        let entry = entries.iter().find(alone).or_else(|| entries.first());
        Error::Indistinct(entry.map_or_else(|| EntryId::new(""), |entry| entry.id().clone()))
    }

    /// How much of a term's length each entry is responsible for
    fn weight(&self, fragments: &[&str], entries: &[&Entry]) -> Vec<usize> {
        let mut weights = vec![0_usize; entries.len()];
        for text in fragments {
            let Ok(at) = self
                .fragments
                .binary_search_by(|f| (f.text.len(), f.text.as_str()).cmp(&(text.len(), *text)))
            else {
                continue;
            };
            let Some(fragment) = self.fragments.get(at) else {
                continue;
            };
            let users = || {
                entries
                    .iter()
                    .map(|e| e.documents.intersects(&fragment.covers))
            };
            let share = text
                .len()
                .saturating_mul(100)
                .checked_div(users().filter(|uses| *uses).count())
                .unwrap_or(0);
            for (weight, _) in weights.iter_mut().zip(users()).filter(|(_, uses)| *uses) {
                *weight = weight.saturating_add(share);
            }
        }
        weights
    }
}

/// Term that matches any fragment or phrase, or `None` without either
fn alternatives(negated: bool, fragments: &[&str], phrases: &[String]) -> Option<String> {
    let all: Vec<&str> = fragments
        .iter()
        .copied()
        .chain(phrases.iter().map(String::as_str))
        .collect();
    (!all.is_empty()).then(|| term(negated, &all))
}

/// Shortest end of `label` that no other text has in front of a number
fn shortest_label<'l>(label: &'l str, texts: &[String]) -> &'l str {
    let own = format!("{label}#");
    label
        .char_indices()
        .rev()
        .filter_map(|(at, _)| label.get(at..))
        .filter(|end| !end.starts_with(' '))
        .find(|end| {
            let end = format!("{end}#");
            texts
                .iter()
                .all(|text| !text.contains(&end) || text.contains(&own))
        })
        .unwrap_or(label)
}
