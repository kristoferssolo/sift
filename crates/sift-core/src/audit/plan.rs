//! Compares the tiers of a filter with current prices
//!
//! A category is one `$type` of the filter whose exact base type lists form
//! ranked tiers: `t1`, `t2` and on, or `s`, `a`, `b` and on. Everything that
//! could mean something else stays out of it, both of the suggestions and of
//! the limits:
//!
//! - an item without exactly one price for its plain form, or whose price
//!   the feed gives too little evidence for
//! - an item that another rule may decide about by area level or anything
//!   else its name does not tell
//! - a move after which the target tier would not decide about the item
//!
//! Rules for bigger stacks are the exception: the item moves as a single
//! drop, and every stack that such a rule decides about must stay with it.

use std::{collections::BTreeSet, sync::Arc};

use sift_filter::{
    BaseMove, BaseTypes, BlockId, Context, Document, Edit, Editor, LastBase, Verdict, Visibility,
};
use sift_game::Game;
use sift_item::{Item, Language};
use sift_pricing::{CHAOS_ORB, DIVINE_ORB, EXALTED_ORB, Price, PriceBook};

use crate::audit::{
    evidence::{Evidence, evidence},
    ladder::{Ladder, ladders},
    limits::{Limits, Priced},
};

/// Classes whose items only stack
///
/// The price of anything else depends on how it rolled, which its base type
/// does not tell.
const PLAIN_CLASSES: [&str; 10] = [
    "Augment",
    "Delve Socketable Currency",
    "Delve Stackable Socketable Currency",
    "Divination Cards",
    "Incubators",
    "Map Fragments",
    "Omen",
    "Pinnacle Keys",
    "Stackable Currency",
    "Vault Keys",
];

/// The tiers of one kind of item and what should change in them
#[derive(Clone, Debug, PartialEq)]
pub struct Category {
    /// The filter's `$type`, such as `currency->oil`
    pub kind: String,
    /// The tiers some price belongs in, most valuable first
    pub tiers: Vec<TierLimit>,
    /// Raises, then lowers, each by falling price
    pub changes: Vec<Change>,
    /// Whether most prices are too new to judge, as in a league's first days
    pub too_new: bool,
}

/// A tier and the prices it is for
#[derive(Clone, Debug, PartialEq)]
pub struct TierLimit {
    /// The tier's rank, such as `T2` or `S`
    pub name: String,
    /// The lowest price of the tier; `None` for the last one
    pub from: Option<f64>,
}

/// An item that should move to another tier
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub base: String,
    pub price: f64,
    pub from: String,
    pub to: String,
    pub direction: Direction,
    pub hides: Hides,
    /// The rules it leaves and joins
    pub route: (BlockId, BlockId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    Raise,
    Lower,
}

/// What a move hides that the filter shows now
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hides {
    Nothing,
    /// Single drops, while a rule for bigger stacks still shows those
    SingleDrops,
    Everything,
}

impl Change {
    /// Whether it is about divine orbs, whose price in themselves says nothing
    #[must_use]
    pub fn is_divine_orb(&self) -> bool {
        self.base == DIVINE_ORB
    }

    pub(super) fn step(&self) -> BaseMove {
        let (from, to) = self.route;
        BaseMove {
            from,
            to,
            base: self.base.clone(),
        }
    }
}

/// The currency the audit of `game` shows prices in
#[must_use]
pub const fn unit(game: Game) -> &'static str {
    match game {
        Game::Poe1 => CHAOS_ORB,
        Game::Poe2 => EXALTED_ORB,
    }
}

/// The categories of `document` that `book` has prices for, in file order
///
/// Applying any of the changes leaves the others as they are. Stops with
/// `None` once nobody has `wanted` the result any more.
pub(super) fn categories(
    document: &Arc<Document>,
    bases: &BaseTypes,
    book: &PriceBook,
    wanted: impl Fn() -> bool,
) -> Option<Vec<Category>> {
    let audited = Audited {
        document,
        bases,
        book,
        context: Context::new(document.game())
            .with_base_types(bases)
            .with_plain_item(),
    };
    let mut categories = Vec::new();
    for ladder in ladders(document) {
        if !wanted() {
            return None;
        }
        categories.extend(audited.category(ladder));
    }
    audited.keep_what_works(&mut categories);
    Some(categories)
}

/// The edit that makes `changes`
pub(super) fn edit<'a>(changes: impl IntoIterator<Item = &'a Change>) -> Edit {
    Edit::MoveBases {
        moves: changes.into_iter().map(Change::step).collect(),
        // As the filter editor does, once its user agreed: a tier without
        // names would match everything
        last: LastBase::CommentOut,
    }
}

struct Audited<'a> {
    document: &'a Arc<Document>,
    bases: &'a BaseTypes,
    book: &'a PriceBook,
    context: Context<'a>,
}

impl Audited<'_> {
    fn category(&self, mut ladder: Ladder<'_>) -> Option<Category> {
        let mut too_new = 0_usize;
        for rung in &mut ladder.rungs {
            let block = rung.block;
            rung.bases.retain(|base| {
                let known = match self.evidence(base) {
                    Evidence::Known { .. } => true,
                    Evidence::TooNew => false,
                    Evidence::Poor => return false,
                };
                let single = self.item(base).and_then(|item| self.single_drop(&item));
                let decided = single.is_some_and(|fate| fate.block == Some(block));
                too_new = too_new.saturating_add(usize::from(decided && !known));
                decided && known
            });
        }
        // Nothing tells what a tier without a known price is worth
        ladder.rungs.retain(|rung| !rung.bases.is_empty());
        let rungs = ladder.rungs;
        let (names, items): (Vec<&str>, Vec<Priced>) = rungs
            .iter()
            .enumerate()
            .flat_map(|(tier, rung)| rung.bases.iter().map(move |base| (tier, *base)))
            .filter_map(|(tier, base)| {
                let Evidence::Known { price, typical } = self.evidence(base) else {
                    return None;
                };
                let item = Priced {
                    tier,
                    price,
                    typical,
                };
                Some((base, item))
            })
            .unzip();
        let kind = ladder.kind.to_owned();
        let Some(limits) = Limits::fit(rungs.len(), &items).filter(|_| rungs.len() > 1) else {
            return (too_new > 0).then_some(Category {
                kind,
                tiers: Vec::new(),
                changes: Vec::new(),
                too_new: true,
            });
        };
        let mut changes: Vec<Change> = names
            .iter()
            .zip(&items)
            .filter_map(|(base, item)| {
                let to = limits.target(item)?;
                let (source, target) = (rungs.get(item.tier)?, rungs.get(to)?);
                Some(Change {
                    base: (*base).to_owned(),
                    price: item.price,
                    from: source.rank.label(),
                    to: target.rank.label(),
                    direction: if to < item.tier {
                        Direction::Raise
                    } else {
                        Direction::Lower
                    },
                    hides: Hides::Nothing,
                    route: (source.block, target.block),
                })
            })
            .collect();
        changes.sort_by(|a, b| {
            let lower = |change: &Change| change.direction == Direction::Lower;
            let by_price = b.price.total_cmp(&a.price);
            lower(a)
                .cmp(&lower(b))
                .then(by_price)
                .then_with(|| a.base.cmp(&b.base))
        });
        let tiers = rungs.iter().enumerate();
        let tiers = tiers.filter(|(tier, _)| limits.has_room(*tier));
        Some(Category {
            kind,
            tiers: tiers
                .map(|(tier, rung)| TierLimit {
                    name: rung.rank.label(),
                    from: limits.floor(tier),
                })
                .collect(),
            changes,
            too_new: too_new > items.len(),
        })
    }

    /// Drop the changes that would not do what they say, and note what the
    /// others hide
    ///
    /// The lists are exact, so moves do not affect each other, and one
    /// filter with every change tells for each of them.
    fn keep_what_works(&self, categories: &mut [Category]) {
        let changes = || categories.iter().flat_map(|category| &category.changes);
        if changes().next().is_none() {
            return;
        }
        let mut editor = Editor::new(Arc::clone(self.document));
        let moved = editor.apply(&edit(changes())).inspect_err(|error| {
            tracing::warn!(%error, "the filter refused its own tier moves");
        });
        for change in categories
            .iter_mut()
            .flat_map(|category| &mut category.changes)
        {
            let after = moved.as_ref().ok().map(|_| editor.document());
            match after.and_then(|after| self.outcome(change, after)) {
                Some(hides) => change.hides = hides,
                // Moves nothing, which marks it for removal
                None => change.route.1 = change.route.0,
            }
        }
        for category in categories {
            category
                .changes
                .retain(|change| change.route.0 != change.route.1);
        }
    }

    /// What `change` hides, when it only moves what its old tier decides
    /// about to its new tier; `after` is the filter with the change
    fn outcome(&self, change: &Change, after: &Document) -> Option<Hides> {
        let (from, to) = change.route;
        // Moves rewrite lines in place, so a rule keeps its line where it
        // may lose its id
        let line = |id| Some(self.document.block(id)?.header().number());
        let (from, to) = (line(from)?, line(to)?);
        let item = self.item(&change.base)?;
        // The new tier may tell stacks apart that the old one did not
        let sizes: BTreeSet<u32> = [self.document, after]
            .into_iter()
            .flat_map(|document| document.stack_sizes(&item, &self.context))
            .collect();
        let mut hidden = false;
        let mut shown = false;
        for size in sizes {
            let old = self.fate(self.document, &item, size)?;
            let new = self.fate(after, &item, size)?;
            let expected = if old.line == Some(from) {
                Some(to)
            } else {
                old.line
            };
            if new.line != expected {
                return None;
            }
            hidden |= old.visible && !new.visible;
            shown |= new.visible;
        }
        Some(match (hidden, shown) {
            (false, _) => Hides::Nothing,
            (true, true) => Hides::SingleDrops,
            (true, false) => Hides::Everything,
        })
    }

    /// What the filter does with a single drop of `item`; `None` when that,
    /// or what it does with a bigger stack, depends on more than the name
    /// and the stack
    fn single_drop(&self, item: &Item) -> Option<Fate> {
        let fates: Option<Vec<Fate>> = self
            .document
            .stack_sizes(item, &self.context)
            .into_iter()
            .map(|size| self.fate(self.document, item, size))
            .collect();
        fates?.first().copied()
    }

    fn fate(&self, document: &Document, item: &Item, size: u32) -> Option<Fate> {
        let context = self.context.with_stack_size(size);
        match document.verdict(item, &context).ok()? {
            Verdict::Matched { block, .. } => Some(Fate {
                block: Some(block.id()),
                line: Some(block.header().number()),
                // `Minimal` still shows a small label
                visible: block.visibility() != Visibility::Hide,
            }),
            Verdict::Unmatched => Some(Fate {
                block: None,
                line: None,
                visible: true,
            }),
            Verdict::Unknown { .. } => None,
        }
    }

    /// A plain drop of `base`, without the values its name does not tell
    fn item(&self, base: &str) -> Option<Item> {
        let class = self.bases.class(base)?;
        if !PLAIN_CLASSES.contains(&class) {
            return None;
        }
        let text = format!("Item Class: {class}\nRarity: Normal\n{base}\n");
        sift_item::parse(&text, self.document.game(), Language::English).ok()
    }

    /// The price of `base`, in the game's [`unit()`]
    fn evidence(&self, base: &str) -> Evidence {
        let mut lines = self.book.named(base);
        let Some(line) = lines.next().filter(|_| lines.next().is_none()) else {
            return Evidence::Poor;
        };
        let convert = |value| {
            let price = Price::new(value, self.book.base().clone());
            let price = self.book.rates().convert(&price, unit(self.book.game()))?;
            Some(price.amount)
        };
        match evidence(line, self.book.game()) {
            Evidence::Known { price, typical } => {
                convert(price)
                    .zip(convert(typical))
                    .map_or(Evidence::Poor, |(price, typical)| Evidence::Known {
                        price,
                        typical,
                    })
            }
            other => other,
        }
    }
}

/// What the filter does with one stack size of an item
#[derive(Clone, Copy, Debug)]
struct Fate {
    /// The rule that decides, unless none matches
    block: Option<BlockId>,
    line: Option<usize>,
    visible: bool,
}
