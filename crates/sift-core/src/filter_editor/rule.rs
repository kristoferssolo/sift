//! One rule of the filter as plain values for the view

use sift_filter::{
    Block, BlockId, Context, Document, Keyword, LabelStyle, Operator, Rule, TierError, Undecided,
    Verdict, Visibility,
};
use sift_item::Item;

/// The rule the editor shows
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleView {
    /// Names the rule in edits
    pub id: BlockId,
    pub fit: Fit,
    pub visibility: Visibility,
    /// What this kind of filter lets a rule do
    pub choices: Vec<Visibility>,
    /// The tiers the item's base type can move between, this rule included,
    /// or why there are none
    pub tiers: Result<Vec<TierChoice>, TierError>,
    /// The name in the rule's list that matches the item; it moves when the
    /// tier changes
    pub listed: Option<String>,
    /// Every condition except the base types below
    pub conditions: Vec<ConditionView>,
    /// The rule's base types; empty when it has no single list of them
    pub bases: Vec<BaseChoice>,
    /// The label the rule gives the item
    pub style: LabelStyle,
}

/// Whether the shown rule is the one that decides about the item
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fit {
    Decides,
    /// Matching stopped at this rule: a copied item does not show what these
    /// keywords ask for
    Undecided(Vec<String>),
    /// An edit or undo led here, and something else decides about the item
    Misses,
}

/// A tier to move the item's base type to
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TierChoice {
    pub block: BlockId,
    /// Tier name from the filter's tags, such as `t2`
    pub name: String,
    /// Line of the rule, which tells equal names apart
    pub line: usize,
}

/// A condition line
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionView {
    /// Keyword such as `ItemLevel`; unknown ones as the file spells them
    pub keyword: String,
    pub operator: Option<Operator>,
    pub values: Vec<String>,
}

/// A base type of the rule
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseChoice {
    pub name: String,
    /// `false` once the user took it out, so one click brings it back
    pub on: bool,
    /// Whether it names the item
    pub own: bool,
}

/// What decides about an item
pub(super) enum Decision<'d> {
    Rule(Block<'d>, Fit, LabelStyle),
    Unmatched,
    Import { line: usize, file: Option<String> },
}

impl<'d> Decision<'d> {
    /// The rule for `item`, or `None` when item and filter are of different
    /// games
    pub(super) fn of(document: &'d Document, item: &Item, context: &Context<'_>) -> Option<Self> {
        let verdict = document.verdict(item, context).ok()?;
        let style = verdict.label();
        Some(match verdict {
            Verdict::Matched { block, .. } => {
                let style = style.unwrap_or_else(|| block.label());
                Self::Rule(block, Fit::Decides, style)
            }
            Verdict::Unmatched => Self::Unmatched,
            Verdict::Unknown {
                at: Undecided::Block { block, rules },
                ..
            } => {
                let keywords = rules.into_iter().map(keyword).collect();
                Self::Rule(block, Fit::Undecided(keywords), block.label())
            }
            Verdict::Unknown {
                at: Undecided::Import(import),
                ..
            } => Self::Import {
                line: import.line().number(),
                file: import.path().map(str::to_owned),
            },
        })
    }
}

/// The keyword of a line, spelled as the reference does when it knows it
fn keyword(rule: Rule<'_>) -> String {
    match rule.keyword() {
        Keyword::Condition(condition) => condition.name().to_owned(),
        Keyword::Action(action) => action.name().to_owned(),
        Keyword::Unknown => {
            let line = rule.line();
            let word = line.tokens().first().map(|token| line.token_text(token));
            word.unwrap_or_default().to_owned()
        }
    }
}

/// The conditions of `block` other than its list of base types
pub(super) fn conditions(block: Block<'_>) -> Vec<ConditionView> {
    let bases = block.base_line().ok().map(|rule| rule.line().number());
    block
        .rules()
        .filter(|rule| !matches!(rule.keyword(), Keyword::Action(_)))
        .filter(|rule| Some(rule.line().number()) != bases)
        .map(|rule| ConditionView {
            keyword: keyword(rule),
            operator: rule.operator(),
            values: rule.args().map(str::to_owned).collect(),
        })
        .collect()
}

/// The names `block` lists, in file order; empty without one list
pub(super) fn listed_bases(block: Block<'_>) -> Vec<String> {
    let line = block.base_line().ok();
    line.into_iter()
        .flat_map(|line| line.args().map(str::to_owned))
        .collect()
}

/// `offered` base types of `block`, marked by whether it lists them and
/// whether they match an item of `base`
pub(super) fn bases(block: Block<'_>, offered: &[String], base: Option<&str>) -> Vec<BaseChoice> {
    let listed = listed_bases(block);
    let exact = block
        .base_line()
        .is_ok_and(|line| line.operator() == Some(Operator::Exact));
    let names_item = |name: &str| {
        base.is_some_and(|base| {
            if exact {
                base == name
            } else {
                base.contains(name)
            }
        })
    };
    offered
        .iter()
        .map(|name| BaseChoice {
            name: name.clone(),
            on: listed.contains(name),
            own: names_item(name),
        })
        .collect()
}

/// The listed name that says most about the item
pub(super) fn listed(bases: &[BaseChoice]) -> Option<String> {
    bases
        .iter()
        .filter(|base| base.on && base.own)
        .max_by_key(|base| base.name.len())
        .map(|base| base.name.clone())
}

pub(super) fn tiers(block: Block<'_>) -> Result<Vec<TierChoice>, TierError> {
    let tiers = block.tiers()?;
    Ok(tiers
        .into_iter()
        .map(|tier| TierChoice {
            block: tier.block.id(),
            name: tier.tag.tier.to_owned(),
            line: tier.block.span().first,
        })
        .collect())
}

/// Which of `Hide` and `Minimal` the game takes in a filter: `Minimal` only
/// in Ruthless ones and `Hide` only in the others
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Kind {
    #[default]
    Normal,
    Ruthless,
    /// The filter uses both, so it does not tell
    Mixed,
}

impl Kind {
    /// The kind of `document` by its own rules, the only sign of it; `None`
    /// when they all show their items
    pub(super) fn of(document: &Document) -> Option<Self> {
        let uses = |visibility| {
            document
                .blocks()
                .any(|block| block.visibility() == visibility)
        };
        match (uses(Visibility::Hide), uses(Visibility::Minimal)) {
            (true, false) => Some(Self::Normal),
            (false, true) => Some(Self::Ruthless),
            (true, true) => Some(Self::Mixed),
            (false, false) => None,
        }
    }

    /// How a note kept with the file names the kind
    pub(super) const fn note(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Ruthless => "ruthless",
            Self::Mixed => "mixed",
        }
    }

    /// The kind a [`Kind::note`] names
    pub(super) fn noted(note: &str) -> Option<Self> {
        [Self::Normal, Self::Ruthless, Self::Mixed]
            .into_iter()
            .find(|kind| kind.note() == note)
    }

    /// What a rule can do in such a filter
    pub(super) fn choices(self) -> Vec<Visibility> {
        match self {
            Self::Normal => vec![Visibility::Show, Visibility::Hide],
            Self::Ruthless => vec![Visibility::Show, Visibility::Minimal],
            Self::Mixed => vec![Visibility::Show, Visibility::Hide, Visibility::Minimal],
        }
    }
}
