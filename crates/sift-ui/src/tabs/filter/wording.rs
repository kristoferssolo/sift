//! How the filter tab words a filter's keywords and what goes wrong

use sift_core::filter_editor::{ConditionView, TierChoice, Unreadable};
use sift_filter::{BaseLineError, EditError, Operator, TierError};

use crate::tabs::parts::Choice;

/// A keyword such as `ItemLevel` as words: `Item level`
pub(super) fn words(keyword: &str) -> String {
    let mut words = String::with_capacity(keyword.len());
    let mut last_was_lower = false;
    for c in keyword.chars() {
        if c.is_uppercase() && last_was_lower {
            words.push(' ');
            words.extend(c.to_lowercase());
        } else {
            words.push(c);
        }
        last_was_lower = c.is_lowercase();
    }
    words
}

/// What a condition asks for, such as `At least 82`
pub(super) fn condition(condition: &ConditionView) -> String {
    let values: Vec<&str> = condition
        .values
        .iter()
        .map(|value| match value.as_str() {
            "True" => "Yes",
            "False" => "No",
            value => value,
        })
        .collect();
    let values = values.join(", ");
    let relation = match condition.operator {
        None | Some(Operator::Equal | Operator::Exact) => return values,
        Some(Operator::Not | Operator::NotEqual) => "Not",
        Some(Operator::Less) => "Below",
        Some(Operator::LessEqual) => "At most",
        Some(Operator::Greater) => "Above",
        Some(Operator::GreaterEqual) => "At least",
    };
    format!("{relation} {values}")
}

/// The tiers under their names; equal names get their line in the file
pub(super) fn tiers(tiers: &[TierChoice]) -> Vec<Choice<sift_filter::BlockId>> {
    let label = |tier: &TierChoice| {
        let name = match tier.name.strip_prefix('t') {
            Some(number) if number.starts_with(|c: char| c.is_ascii_digit()) => {
                format!("T{number}")
            }
            _ => tier.name.clone(),
        };
        let twins = tiers.iter().filter(|other| other.name == tier.name);
        if twins.count() > 1 {
            format!("{name}, line {}", tier.line)
        } else {
            name
        }
    };
    tiers
        .iter()
        .map(|tier| Choice {
            value: tier.block,
            label: label(tier),
        })
        .collect()
}

/// Why the item's base type cannot change tiers
pub(super) const fn no_tiers(error: &TierError) -> &'static str {
    match error {
        TierError::UntaggedFilter => "This filter has no tier tags, so tiers cannot be switched",
        TierError::UntaggedBlock => "This rule has no tier",
        TierError::BaseLine(BaseLineError::Missing) => {
            "This rule lists no base types to move to another tier"
        }
        _ => "This rule's base types cannot move to another tier",
    }
}

/// Why an edit was refused
pub(super) fn refusal(error: &EditError) -> String {
    match error {
        EditError::LastBase(base) => format!("{base} is the last base type of this rule"),
        EditError::HideInRuthless => "A Ruthless filter uses Minimal instead of Hide".to_owned(),
        EditError::MinimalOutsideRuthless => "Minimal works only in Ruthless filters".to_owned(),
        EditError::NotListed(base) => format!("This rule does not list {base}"),
        EditError::Tier(error) => no_tiers(error).to_owned(),
        _ => "This rule cannot take that change".to_owned(),
    }
}

pub(super) const fn unreadable(error: Unreadable) -> &'static str {
    match error {
        Unreadable::Missing => "The filter file is missing",
        Unreadable::NotText => "The filter file is not a text file",
        Unreadable::Refused => "The filter file could not be read",
    }
}

#[cfg(test)]
mod tests {
    use sift_filter::Document;
    use sift_game::Game;

    use super::*;

    #[test]
    fn keywords_read_as_words() {
        assert_eq!(words("Class"), "Class");
        assert_eq!(words("ItemLevel"), "Item level");
        assert_eq!(words("UpsideDownHouse"), "Upside down house");
    }

    #[test]
    fn conditions_read_as_sentences() {
        let of = |operator, values: &[&str]| {
            condition(&ConditionView {
                keyword: "ItemLevel".to_owned(),
                operator,
                values: values.iter().map(|&value| value.to_owned()).collect(),
            })
        };
        assert_eq!(of(None, &["Rare"]), "Rare");
        assert_eq!(
            of(Some(Operator::Exact), &["Rings", "Belts"]),
            "Rings, Belts"
        );
        assert_eq!(of(Some(Operator::GreaterEqual), &["82"]), "At least 82");
        assert_eq!(of(Some(Operator::Not), &["Rare"]), "Not Rare");
        assert_eq!(of(None, &["True"]), "Yes");
    }

    #[test]
    fn equal_tier_names_get_their_line() {
        let document = Document::parse("Show\nShow\nShow\n", Game::Poe1);
        let names = ["t1", "rest", "rest"];
        let choices: Vec<_> = document
            .blocks()
            .zip(names)
            .map(|(block, name)| TierChoice {
                block: block.id(),
                name: name.to_owned(),
                line: block.span().first,
            })
            .collect();
        let labels: Vec<_> = tiers(&choices)
            .into_iter()
            .map(|choice| choice.label)
            .collect();
        assert_eq!(labels, ["T1", "rest, line 2", "rest, line 3"]);
    }
}
