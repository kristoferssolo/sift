//! Lossless concrete syntax tree
//!
//! A [`Document`] owns the input text and indexes it as lines, tokens, blocks
//! and rules by byte span. Whitespace, comments and line endings are the gaps
//! between tokens, so every input byte belongs to exactly one line piece and
//! [`Document`]'s `Display` writes the input back byte for byte.

mod check;
mod lexer;
mod parser;
mod view;

use std::fmt;

use sift_game::Game;

pub use crate::syntax::view::{Block, BlockId, Import, Line, LineSpan, Rule, Statement};
use crate::{
    diagnostic::{Diagnostic, EncodingError},
    keyword::{Keyword, Visibility},
    value::Operator,
};

const BOM: &str = "\u{FEFF}";

/// Byte range into the document text
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    /// A run of characters without whitespace, quotes, `#` or operator symbols
    Word,
    /// `"..."`, quotes included
    Quoted,
    /// A quote without its closing quote, running to the end of the line
    Unterminated,
    /// A run of `<`, `>`, `=` and `!`
    Operator,
    /// `#` to the end of the line
    Comment,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

/// How a line ends; the last line may have no ending
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineEnding {
    None,
    Lf,
    CrLf,
    /// A lone carriage return, as classic Mac OS wrote
    Cr,
}

impl LineEnding {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
            Self::Cr => "\r",
        }
    }
}

/// Value text of a token: quotes removed from quoted strings
fn unquote(text: &str, kind: TokenKind) -> &str {
    match kind {
        TokenKind::Quoted => text
            .strip_prefix('"')
            .and_then(|t| t.strip_suffix('"'))
            .unwrap_or(text),
        TokenKind::Unterminated => text.strip_prefix('"').unwrap_or(text),
        TokenKind::Word | TokenKind::Operator | TokenKind::Comment => text,
    }
}

/// What a line holds
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineKind {
    /// Only whitespace
    Blank,
    /// Only a comment, possibly indented
    Comment,
    /// `Show`, `Hide` or `Minimal`
    Header(Visibility),
    /// `Import "file" Optional`
    Import,
    /// A condition, action or unknown keyword line inside a block
    Rule,
    /// A condition, action or other text before the first block
    Orphan,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LineData {
    span: Span,
    ending: LineEnding,
    /// Start and end indices into the token list
    tokens: (usize, usize),
    kind: LineKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RuleData {
    line: usize,
    keyword: Keyword,
    operator: Option<Operator>,
    /// Value tokens, without the keyword, operator or comment
    args: (usize, usize),
    /// Whether the line passed validation
    valid: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BlockData {
    /// Position in the statement list
    index: usize,
    visibility: Visibility,
    header: usize,
    /// Last condition or action line; trailing comments and blank lines are
    /// left between blocks
    last: usize,
    rules: (usize, usize),
    continues: bool,
    /// Whether the header line passed validation
    valid: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ImportData {
    line: usize,
    path: Option<usize>,
    optional: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum StatementData {
    Block(BlockData),
    Import(ImportData),
}

/// A parsed loot filter for one game
///
/// Parsing never fails: malformed lines stay in the document verbatim and are
/// reported through [`Document::diagnostics`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    game: Game,
    text: String,
    /// Tells block ids apart across files; see [`Document::with_load`]
    load: u32,
    /// Tells block ids apart across versions with other blocks; see
    /// [`Document::with_shape`]
    shape: u32,
    bom: bool,
    lines: Vec<LineData>,
    tokens: Vec<Token>,
    rules: Vec<RuleData>,
    statements: Vec<StatementData>,
    diagnostics: Vec<Diagnostic>,
}

impl Document {
    /// Parse filter text for one game
    #[must_use]
    pub fn parse(text: impl Into<String>, game: Game) -> Self {
        parser::parse(text.into(), game)
    }

    /// Parse the bytes of a `.filter` file: UTF-8, with or without a byte
    /// order mark
    ///
    /// # Errors
    /// Returns [`EncodingError::InvalidUtf8`] with the position of the first
    /// invalid byte.
    pub fn from_bytes(bytes: Vec<u8>, game: Game) -> Result<Self, EncodingError> {
        match String::from_utf8(bytes) {
            Ok(text) => Ok(Self::parse(text, game)),
            Err(error) => {
                let bytes = error.as_bytes();
                let valid = error.utf8_error().valid_up_to();
                let prefix = bytes.get(..valid).unwrap_or_default();
                let prefix = std::str::from_utf8(prefix).unwrap_or_default();
                let prefix = prefix.strip_prefix(BOM).unwrap_or(prefix);
                let (line, column) = lexer::end_position(prefix);
                Err(EncodingError::InvalidUtf8 { line, column })
            }
        }
    }

    /// Number the document among those a program loads one after another
    ///
    /// Block ids work only in documents with the same number, so an edit
    /// meant for one filter never changes the next. A parsed document has
    /// number 0.
    #[must_use]
    pub const fn with_load(mut self, load: u32) -> Self {
        self.load = load;
        self
    }

    /// Mark which set of blocks this version of an edited document has
    ///
    /// Block ids work only between versions with the same shape. A parsed
    /// document has shape 0.
    pub(crate) const fn with_shape(mut self, shape: u32) -> Self {
        self.shape = shape;
        self
    }

    pub(crate) const fn load(&self) -> u32 {
        self.load
    }

    pub(crate) const fn shape(&self) -> u32 {
        self.shape
    }

    #[must_use]
    pub const fn game(&self) -> Game {
        self.game
    }

    /// The whole input, byte order mark included
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    #[must_use]
    pub const fn has_bom(&self) -> bool {
        self.bom
    }

    /// Problems found while parsing, in line order
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Every physical line, in order
    pub fn lines(&self) -> impl ExactSizeIterator<Item = Line<'_>> {
        (0..self.lines.len()).map(|index| Line::new(self, index))
    }

    /// Line by 1-based number
    #[must_use]
    pub fn line(&self, number: usize) -> Option<Line<'_>> {
        let index = number.checked_sub(1)?;
        (index < self.lines.len()).then(|| Line::new(self, index))
    }

    /// Blocks and imports, in file order
    pub fn statements(&self) -> impl ExactSizeIterator<Item = Statement<'_>> {
        self.statements
            .iter()
            .map(|data| Statement::new(self, data))
    }

    pub fn blocks(&self) -> impl Iterator<Item = Block<'_>> {
        self.statements().filter_map(|statement| match statement {
            Statement::Block(block) => Some(block),
            Statement::Import(_) => None,
        })
    }

    /// The block an id names; `None` once blocks were added or removed since
    /// the id was taken
    #[must_use]
    pub fn block(&self, id: BlockId) -> Option<Block<'_>> {
        id.find(self)
    }

    fn slice(&self, span: Span) -> &str {
        self.text.get(span.start..span.end).unwrap_or_default()
    }
}

/// The serializer: writes each line as indentation, tokens and the gaps
/// between them, then its line ending
impl fmt::Display for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.bom {
            f.write_str(BOM)?;
        }
        for line in &self.lines {
            let mut cursor = line.span.start;
            let tokens = self
                .tokens
                .get(line.tokens.0..line.tokens.1)
                .unwrap_or_default();
            for token in tokens {
                f.write_str(self.slice(Span::new(cursor, token.span.start)))?;
                f.write_str(self.slice(token.span))?;
                cursor = token.span.end;
            }
            f.write_str(self.slice(Span::new(cursor, line.span.end)))?;
            f.write_str(line.ending.as_str())?;
        }
        Ok(())
    }
}
