//! Tiers a filter declares in its block comments
//!
//! `FilterBlade` and `NeverSink` filters tag each block's header line:
//! `Show # $type->currency->oil $tier->t2 !currency_b`. Blocks with the same
//! `$type` path sort the same kind of item into tiers, and the `$tier` name
//! tells them apart. Names are free text (`t1`, `restex`, `exhide`), so Sift
//! keeps the file order instead of ranking them.

use thiserror::Error;

use crate::{
    keyword::{Condition, Keyword},
    syntax::{Block, Rule},
    value::Operator,
};

const TYPE: &str = "$type->";
const TIER: &str = "$tier->";

/// `$type->currency->oil $tier->t2` on a block's header line
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TierTag<'d> {
    /// Full path after `$type->`, such as `currency->oil`
    pub kind: &'d str,
    /// Name after `$tier->`, such as `t2`
    pub tier: &'d str,
}

/// A tagged block that can trade base types with its siblings
#[derive(Clone, Copy, Debug)]
pub struct Tier<'d> {
    pub tag: TierTag<'d>,
    pub block: Block<'d>,
}

/// Why a block has no tiers to offer
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum TierError {
    #[error("the filter has no `$type->` and `$tier->` tags")]
    UntaggedFilter,
    #[error("the block has no `$type->` and `$tier->` tag")]
    UntaggedBlock,
    #[error(transparent)]
    BaseLine(#[from] BaseLineError),
}

/// Why a block has no list of base types to edit
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum BaseLineError {
    #[error("the block has no `BaseType` line")]
    Missing,
    /// An item must pass each line, so no single line is the list
    #[error("the block has several `BaseType` lines")]
    Several,
    #[error("the `BaseType` line lists what the block excludes")]
    Negated,
    #[error("the `BaseType` line is malformed")]
    Malformed,
}

impl<'d> Block<'d> {
    /// Tier tag on the header line
    #[must_use]
    pub fn tier_tag(&self) -> Option<TierTag<'d>> {
        let find = |prefix| {
            self.header()
                .comment()?
                .split_whitespace()
                .find_map(|word| word.trim_start_matches('#').strip_prefix(prefix))
                .filter(|value| !value.is_empty())
        };
        Some(TierTag {
            kind: find(TYPE)?,
            tier: find(TIER)?,
        })
    }

    /// The block's one `BaseType` line, when it lists what the block matches
    ///
    /// # Errors
    /// Returns [`BaseLineError`] when the block has no such line.
    pub fn base_line(&self) -> Result<Rule<'d>, BaseLineError> {
        let mut lines = self
            .rules()
            .filter(|rule| rule.keyword() == Keyword::Condition(Condition::BaseType));
        let line = lines.next().ok_or(BaseLineError::Missing)?;
        if lines.next().is_some() {
            Err(BaseLineError::Several)
        } else if !line.is_valid() {
            Err(BaseLineError::Malformed)
        } else if line.operator().is_some_and(Operator::is_negation) {
            Err(BaseLineError::Negated)
        } else {
            Ok(line)
        }
    }

    /// The tiers a base type of this block can move between, this block
    /// included, in file order
    ///
    /// These are the blocks with the same `$type` that list base types the
    /// same way: exact (`==`) or as substrings, and with or without
    /// `Continue`. A name means something else in the other kind of list, and
    /// a `Continue` block only decorates what a later block decides.
    ///
    /// # Errors
    /// Returns [`TierError`] when the filter or this block carries no tier
    /// tag, or this block has no list of base types.
    pub fn tiers(&self) -> Result<Vec<Tier<'d>>, TierError> {
        let doc = self.document();
        let Some(own) = self.tier_tag() else {
            let tagged = doc.blocks().any(|block| block.tier_tag().is_some());
            return Err(if tagged {
                TierError::UntaggedBlock
            } else {
                TierError::UntaggedFilter
            });
        };
        let exact = is_exact(self.base_line()?);
        Ok(doc
            .blocks()
            .filter(|block| block.continues() == self.continues())
            .filter_map(|block| {
                let tag = block.tier_tag().filter(|tag| tag.kind == own.kind)?;
                Some(Tier { tag, block })
            })
            .filter(|tier| {
                tier.block
                    .base_line()
                    .is_ok_and(|line| is_exact(line) == exact)
            })
            .collect())
    }
}

fn is_exact(line: Rule<'_>) -> bool {
    line.operator() == Some(Operator::Exact)
}
