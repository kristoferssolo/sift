//! Validation of condition and action lines
//!
//! The reference gives each condition a value type and one operator table.
//! Sift accepts ordering operators (`<`, `<=`, `>`, `>=`) only where values
//! have an order: numbers, rarities, socket specs and the count of
//! `HasExplicitMod` style conditions.

use crate::{
    FilterRarity, InfluenceValue, SocketSpec, boolean,
    diagnostic::DiagnosticKind,
    keyword::{Action, Condition, ValueKind},
    number,
    value::Operator,
};

/// A validation failure and the argument it points at, if any
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Problem {
    pub(super) kind: DiagnosticKind,
    pub(super) arg: Option<usize>,
}

impl Problem {
    const fn at(kind: DiagnosticKind, arg: Option<usize>) -> Self {
        Self { kind, arg }
    }
}

pub(super) fn condition<'a, I>(
    condition: Condition,
    operator: Option<Operator>,
    args: &I,
) -> Result<(), Problem>
where
    I: ExactSizeIterator<Item = &'a str> + Clone,
{
    let keyword = condition.name();
    if args.len() == 0 {
        return Err(Problem::at(
            DiagnosticKind::MissingValue(keyword.into()),
            None,
        ));
    }
    let ordering = operator.is_some_and(Operator::is_ordering);
    let single = args.len() == 1;
    let not_allowed = || {
        Problem::at(
            DiagnosticKind::OperatorNotAllowed {
                keyword: keyword.into(),
                operator: operator_text(operator),
            },
            None,
        )
    };
    let all = |valid: fn(&str) -> bool| {
        args.clone()
            .position(|arg| !valid(arg))
            .map_or(Ok(()), |index| Err(invalid(keyword, args.clone(), index)))
    };
    match condition.value_kind() {
        ValueKind::Number => {
            all(|arg| number(arg).is_some())?;
            if ordering && !single {
                return Err(arity(keyword, args.len()));
            }
        }
        ValueKind::Rarity => {
            all(|arg| FilterRarity::parse(arg).is_some())?;
            if ordering && !single {
                return Err(arity(keyword, args.len()));
            }
        }
        ValueKind::Sockets => {
            all(|arg| SocketSpec::parse(arg).is_some())?;
            if ordering && !single {
                return Err(arity(keyword, args.len()));
            }
        }
        ValueKind::Boolean => {
            if ordering {
                return Err(not_allowed());
            }
            if !single {
                return Err(arity(keyword, args.len()));
            }
            all(|arg| boolean(arg).is_some())?;
        }
        ValueKind::Influence => {
            if ordering {
                return Err(not_allowed());
            }
            all(|arg| InfluenceValue::parse(arg).is_some())?;
        }
        ValueKind::Names | ValueKind::BooleanOrNames => {
            if ordering {
                return Err(not_allowed());
            }
        }
        ValueKind::CountedNames => {
            let mut rest = args.clone();
            let counted = args.len() > 1 && rest.next().and_then(number).is_some();
            if ordering && !counted {
                return Err(not_allowed());
            }
        }
    }
    Ok(())
}

pub(super) fn action<'a, I>(
    action: Action,
    operator: Option<Operator>,
    args: &I,
) -> Result<(), Problem>
where
    I: ExactSizeIterator<Item = &'a str> + Clone,
{
    let keyword = action.name();
    if operator.is_some() {
        return Err(Problem::at(
            DiagnosticKind::UnexpectedOperator(keyword.into()),
            None,
        ));
    }
    let (min, max) = action.arity();
    let found = args.len();
    if found < min || found > max {
        return Err(Problem::at(
            DiagnosticKind::Arity {
                keyword: keyword.into(),
                min,
                max,
                found,
            },
            None,
        ));
    }
    let numeric = match action {
        Action::SetBackgroundColor | Action::SetBorderColor | Action::SetTextColor => {
            |arg: &str| number(arg).is_some_and(|n| n <= 255)
        }
        Action::SetFontSize => |arg: &str| number(arg).is_some(),
        _ => return Ok(()),
    };
    args.clone()
        .position(|arg| !numeric(arg))
        .map_or(Ok(()), |index| Err(invalid(keyword, args.clone(), index)))
}

fn invalid<'a>(keyword: &str, mut args: impl Iterator<Item = &'a str>, index: usize) -> Problem {
    Problem::at(
        DiagnosticKind::InvalidValue {
            keyword: keyword.into(),
            value: args.nth(index).unwrap_or_default().into(),
        },
        Some(index),
    )
}

/// Ordering operators compare against one value
fn arity(keyword: &str, found: usize) -> Problem {
    Problem::at(
        DiagnosticKind::Arity {
            keyword: keyword.into(),
            min: 1,
            max: 1,
            found,
        },
        None,
    )
}

fn operator_text(operator: Option<Operator>) -> String {
    match operator {
        None | Some(Operator::Equal) => "=",
        Some(Operator::Exact) => "==",
        Some(Operator::Not) => "!",
        Some(Operator::NotEqual) => "!=",
        Some(Operator::Less) => "<",
        Some(Operator::LessEqual) => "<=",
        Some(Operator::Greater) => ">",
        Some(Operator::GreaterEqual) => ">=",
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cond(c: Condition, op: Option<Operator>, args: &[&str]) -> Result<(), Problem> {
        condition(c, op, &args.iter().copied())
    }

    #[test]
    fn values_follow_the_condition_type() {
        assert!(cond(Condition::ItemLevel, Some(Operator::GreaterEqual), &["75"]).is_ok());
        assert!(cond(Condition::Rarity, Some(Operator::LessEqual), &["Rare"]).is_ok());
        assert!(cond(Condition::Sockets, Some(Operator::GreaterEqual), &["5GGG"]).is_ok());
        assert!(
            cond(
                Condition::HasExplicitMod,
                Some(Operator::GreaterEqual),
                &["2", "of Haast"]
            )
            .is_ok()
        );
        assert_eq!(
            cond(Condition::ItemLevel, None, &["75", "high"])
                .unwrap_err()
                .arg,
            Some(1)
        );
        assert!(cond(Condition::Corrupted, None, &["Maybe"]).is_err());
        assert!(cond(Condition::BaseType, Some(Operator::Less), &["Ring"]).is_err());
        assert!(cond(Condition::Quality, Some(Operator::Greater), &["1", "2"]).is_err());
        assert!(cond(Condition::Class, None, &[]).is_err());
    }

    fn act(a: Action, op: Option<Operator>, args: &[&str]) -> Result<(), Problem> {
        action(a, op, &args.iter().copied())
    }

    #[test]
    fn actions_check_arity_and_colours() {
        assert!(act(Action::SetTextColor, None, &["255", "0", "0"]).is_ok());
        assert!(act(Action::SetTextColor, None, &["256", "0", "0"]).is_err());
        assert!(act(Action::Continue, None, &["x"]).is_err());
        assert!(act(Action::MinimapIcon, None, &["-1"]).is_ok());
        assert!(act(Action::SetFontSize, Some(Operator::Equal), &["40"]).is_err());
    }
}
