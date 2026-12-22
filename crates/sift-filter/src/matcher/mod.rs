//! Read-only verdict: which block decides how the game shows an item

mod eval;
mod facts;

use sift_game::Game;
use sift_item::Item;
use thiserror::Error;

pub use crate::matcher::facts::BaseTypes;
use crate::{
    keyword::{Keyword, Visibility},
    matcher::{eval::Truth, facts::Facts},
    syntax::{Block, Document, Import, LineSpan, Rule, Statement},
};

/// What the matcher knows beyond the item
#[derive(Clone, Copy, Debug)]
pub struct Context<'a> {
    game: Game,
    area_level: Option<u32>,
    bases: Option<&'a BaseTypes>,
}

impl<'a> Context<'a> {
    #[must_use]
    pub const fn new(game: Game) -> Self {
        Self {
            game,
            area_level: None,
            bases: None,
        }
    }

    /// Level of the area the item dropped in, when the client log tells it
    #[must_use]
    pub const fn with_area_level(mut self, level: u32) -> Self {
        self.area_level = Some(level);
        self
    }

    /// Base names that resolve the base type of magic items
    #[must_use]
    pub const fn with_base_types(mut self, bases: &'a BaseTypes) -> Self {
        self.bases = Some(bases);
        self
    }

    #[must_use]
    pub const fn game(&self) -> Game {
        self.game
    }

    /// Base type a filter sees for the item; `None` when the clipboard text
    /// and the known base names do not settle it
    #[must_use]
    pub fn base_type<'i>(&self, item: &'i Item) -> Option<&'i str> {
        Facts::new(item, self.area_level, self.bases).base_type
    }
}

/// The document, item and context name different games
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("filter is for {filter}, item is from {item}, context is {context}")]
pub struct GameMismatch {
    pub filter: Game,
    pub item: Game,
    pub context: Game,
}

/// How the filter treats an item
#[derive(Clone, Debug)]
pub enum Verdict<'d> {
    /// The last block that matched decides visibility; `continued` lists the
    /// earlier matching blocks with `Continue`, in order
    Matched {
        block: Block<'d>,
        continued: Vec<Block<'d>>,
    },
    /// No block matched, so the game shows the item with default style
    Unmatched,
    /// Matching stopped where the item cannot settle the outcome
    Unknown {
        at: Undecided<'d>,
        continued: Vec<Block<'d>>,
    },
}

/// Why a verdict is unknown
#[derive(Clone, Debug)]
pub enum Undecided<'d> {
    /// Conditions the clipboard item cannot answer, or lines that failed to
    /// parse, in a block whose other conditions all match; `rules` is empty
    /// when only the header line failed validation
    Block {
        block: Block<'d>,
        rules: Vec<Rule<'d>>,
    },
    /// The matcher does not load imported files
    Import(Import<'d>),
}

impl Verdict<'_> {
    /// Visibility the game applies; `None` when the verdict is unknown
    #[must_use]
    pub const fn visibility(&self) -> Option<Visibility> {
        match self {
            Self::Matched { block, .. } => Some(block.visibility()),
            Self::Unmatched => Some(Visibility::Show),
            Self::Unknown { .. } => None,
        }
    }

    /// Lines of the deciding block, or of the block or import that stopped
    /// matching
    #[must_use]
    pub const fn span(&self) -> Option<LineSpan> {
        match self {
            Self::Matched { block, .. }
            | Self::Unknown {
                at: Undecided::Block { block, .. },
                ..
            } => Some(block.span()),
            Self::Unknown {
                at: Undecided::Import(import),
                ..
            } => {
                let line = import.line().number();
                Some(LineSpan {
                    first: line,
                    last: line,
                })
            }
            Self::Unmatched => None,
        }
    }
}

impl Document {
    /// Find the block that decides how the game shows `item`
    ///
    /// Blocks are tried in order. A block matches when every condition does;
    /// a matching block with `Continue` lets later blocks override it. The
    /// first block whose outcome the item cannot settle, and any `Import`,
    /// stops matching with [`Verdict::Unknown`]: the matcher never guesses.
    ///
    /// # Errors
    /// Returns [`GameMismatch`] unless the document, the item and the context
    /// name the same game.
    pub fn verdict<'d>(
        &'d self,
        item: &Item,
        context: &Context<'_>,
    ) -> Result<Verdict<'d>, GameMismatch> {
        if self.game() != context.game || item.game() != context.game {
            return Err(GameMismatch {
                filter: self.game(),
                item: item.game(),
                context: context.game,
            });
        }
        let facts = Facts::new(item, context.area_level, context.bases);
        let mut continued = Vec::new();
        for statement in self.statements() {
            let block = match statement {
                Statement::Block(block) => block,
                Statement::Import(import) => {
                    return Ok(Verdict::Unknown {
                        at: Undecided::Import(import),
                        continued,
                    });
                }
            };
            match evaluate(block, &facts) {
                Outcome::No => {}
                Outcome::Unknown(rules) => {
                    return Ok(Verdict::Unknown {
                        at: Undecided::Block { block, rules },
                        continued,
                    });
                }
                Outcome::Yes if block.continues() => continued.push(block),
                Outcome::Yes => return Ok(Verdict::Matched { block, continued }),
            }
        }
        let last = continued.pop();
        Ok(last.map_or(Verdict::Unmatched, |block| Verdict::Matched {
            block,
            continued,
        }))
    }
}

enum Outcome<'d> {
    Yes,
    No,
    Unknown(Vec<Rule<'d>>),
}

/// A false condition settles the block; otherwise unknown lines make it
/// unknown
fn evaluate<'d>(block: Block<'d>, facts: &Facts<'_>) -> Outcome<'d> {
    let mut unknown = Vec::new();
    for rule in block.rules() {
        let truth = match rule.keyword() {
            Keyword::Action(_) if rule.is_valid() => continue,
            Keyword::Condition(condition) if rule.is_valid() => {
                eval::condition(condition, rule.operator(), rule.args(), facts)
            }
            _ => Truth::Unknown,
        };
        match truth {
            Truth::Yes => {}
            Truth::No => return Outcome::No,
            Truth::Unknown => unknown.push(rule),
        }
    }
    if unknown.is_empty() && block.is_valid() {
        Outcome::Yes
    } else {
        Outcome::Unknown(unknown)
    }
}
