//! Operators and condition values, shared by validation and matching

/// Comparison between an item's value and the values on a condition line
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Operator {
    /// `=`, the default when a line has no operator
    Equal,
    /// `==`, exact match
    Exact,
    /// `!`
    Not,
    /// `!=`
    NotEqual,
    /// `<`
    Less,
    /// `<=`
    LessEqual,
    /// `>`
    Greater,
    /// `>=`
    GreaterEqual,
}

impl Operator {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "=" => Self::Equal,
            "==" => Self::Exact,
            "!" => Self::Not,
            "!=" => Self::NotEqual,
            "<" => Self::Less,
            "<=" => Self::LessEqual,
            ">" => Self::Greater,
            ">=" => Self::GreaterEqual,
            _ => return None,
        })
    }

    /// Whether the operator orders values rather than testing membership
    #[must_use]
    pub const fn is_ordering(self) -> bool {
        matches!(
            self,
            Self::Less | Self::LessEqual | Self::Greater | Self::GreaterEqual
        )
    }

    #[must_use]
    pub const fn is_negation(self) -> bool {
        matches!(self, Self::Not | Self::NotEqual)
    }

    /// Compare an item value (left) with a line value (right)
    pub(super) fn compare<T: Ord>(self, item: &T, line: &T) -> bool {
        match self {
            Self::Equal | Self::Exact => item == line,
            Self::Not | Self::NotEqual => item != line,
            Self::Less => item < line,
            Self::LessEqual => item <= line,
            Self::Greater => item > line,
            Self::GreaterEqual => item >= line,
        }
    }
}
