use std::fmt;

use thiserror::Error;

/// A problem found while parsing, at a 1-based line and column
///
/// Columns count Unicode scalar values from the start of the line, after the
/// byte order mark on line 1. The document keeps the offending text
/// verbatim, so a diagnostic never loses input.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Diagnostic {
    pub line: usize,
    pub column: usize,
    pub severity: Severity,
    pub kind: DiagnosticKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Severity {
    /// The game would likely reject the line
    Error,
    /// The line may be valid in another game or a newer client
    Warning,
}

/// What a [`Diagnostic`] reports
#[derive(Clone, Debug, PartialEq, Eq, Hash, Error)]
#[non_exhaustive]
pub enum DiagnosticKind {
    #[error("quoted string has no closing quote")]
    UnterminatedQuote,
    #[error("unknown operator `{0}`")]
    UnknownOperator(String),
    #[error("`{0}` takes no operator")]
    UnexpectedOperator(String),
    #[error("operator `{operator}` does not apply to `{keyword}`")]
    OperatorNotAllowed { keyword: String, operator: String },
    #[error("condition or action outside a block")]
    OutsideBlock,
    #[error("unexpected text after `{0}`")]
    TrailingText(String),
    #[error("`{0}` needs a value")]
    MissingValue(String),
    #[error("invalid value `{value}` for `{keyword}`")]
    InvalidValue { keyword: String, value: String },
    #[error("`{keyword}` takes {min} to {max} arguments, found {found}")]
    Arity {
        keyword: String,
        min: usize,
        max: usize,
        found: usize,
    },
    #[error("unknown keyword `{0}`")]
    UnknownKeyword(String),
    #[error("`Import` needs a quoted file name and an optional `Optional`")]
    InvalidImport,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let severity = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(
            f,
            "{}:{}: {severity}: {}",
            self.line, self.column, self.kind
        )
    }
}

/// Why bytes could not be read as filter text
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum EncodingError {
    /// Filters are UTF-8; this byte sequence is not
    #[error("invalid UTF-8 at line {line}, column {column}")]
    InvalidUtf8 { line: usize, column: usize },
}
