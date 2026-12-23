//! Borrowed views over a [`Document`]

use crate::{
    keyword::{Action, Keyword, Visibility},
    syntax::{
        BlockData, Document, ImportData, LineData, LineEnding, LineKind, RuleData, Span,
        StatementData, Token, TokenKind, unquote,
    },
    value::Operator,
};

/// Inclusive range of 1-based line numbers
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LineSpan {
    pub first: usize,
    pub last: usize,
}

impl LineSpan {
    const fn from_indices(first: usize, last: usize) -> Self {
        Self {
            first: first.saturating_add(1),
            last: last.saturating_add(1),
        }
    }
}

/// One physical line
#[derive(Clone, Copy, Debug)]
pub struct Line<'d> {
    doc: &'d Document,
    index: usize,
}

impl<'d> Line<'d> {
    pub(super) const fn new(doc: &'d Document, index: usize) -> Self {
        Self { doc, index }
    }

    fn data(&self) -> Option<&'d LineData> {
        self.doc.lines.get(self.index)
    }

    /// 1-based line number
    #[must_use]
    pub const fn number(&self) -> usize {
        self.index.saturating_add(1)
    }

    /// Line content without its ending
    #[must_use]
    pub fn text(&self) -> &'d str {
        self.data().map_or("", |line| self.doc.slice(line.span))
    }

    /// Bytes of [`Line::text`] in the document text
    #[must_use]
    pub fn span(&self) -> Span {
        self.data().map_or(Span::new(0, 0), |line| line.span)
    }

    /// The line with its ending
    pub(crate) fn full_span(&self) -> Span {
        let Span { start, end } = self.span();
        Span::new(start, end.saturating_add(self.ending().as_str().len()))
    }

    #[must_use]
    pub fn ending(&self) -> LineEnding {
        self.data().map_or(LineEnding::None, |line| line.ending)
    }

    #[must_use]
    pub fn kind(&self) -> LineKind {
        self.data().map_or(LineKind::Blank, |line| line.kind)
    }

    /// Tokens in line order; whitespace is the text between them
    #[must_use]
    pub fn tokens(&self) -> &'d [Token] {
        self.data()
            .and_then(|line| self.doc.tokens.get(line.tokens.0..line.tokens.1))
            .unwrap_or_default()
    }

    /// Text of one of this document's tokens
    #[must_use]
    pub fn token_text(&self, token: &Token) -> &'d str {
        self.doc.slice(token.span)
    }

    /// Trailing `# ...` comment text, if any
    #[must_use]
    pub fn comment(&self) -> Option<&'d str> {
        self.tokens()
            .iter()
            .find(|t| t.kind == TokenKind::Comment)
            .map(|t| self.doc.slice(t.span))
    }
}

/// A block or an import, in file order
#[derive(Clone, Copy, Debug)]
pub enum Statement<'d> {
    Block(Block<'d>),
    Import(Import<'d>),
}

impl<'d> Statement<'d> {
    pub(super) const fn new(doc: &'d Document, data: &'d StatementData) -> Self {
        match data {
            StatementData::Block(data) => Self::Block(Block { doc, data }),
            StatementData::Import(data) => Self::Import(Import { doc, data }),
        }
    }
}

/// Names a block across edits, when a borrowed [`Block`] cannot be kept
///
/// An id works for the document it came from and, in an
/// [`Editor`](crate::Editor), for every version with the same blocks. Only
/// an edit that comments a block out changes them: ids from before it name
/// nothing until it is undone, and ids from after it nothing once it is.
/// Documents of different files need numbers of their own
/// ([`Document::with_load`]) to refuse each other's ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlockId {
    index: usize,
    load: u32,
    shape: u32,
}

impl BlockId {
    pub(super) fn find(self, doc: &Document) -> Option<Block<'_>> {
        let same_blocks = self.load == doc.load && self.shape == doc.shape;
        match doc.statements.get(self.index).filter(|_| same_blocks)? {
            StatementData::Block(data) => Some(Block { doc, data }),
            StatementData::Import(_) => None,
        }
    }
}

/// `Show`, `Hide` or `Minimal` and the lines under it
#[derive(Clone, Copy, Debug)]
pub struct Block<'d> {
    doc: &'d Document,
    data: &'d BlockData,
}

impl<'d> Block<'d> {
    #[must_use]
    pub const fn id(&self) -> BlockId {
        BlockId {
            index: self.data.index,
            load: self.doc.load,
            shape: self.doc.shape,
        }
    }

    pub(crate) const fn document(&self) -> &'d Document {
        self.doc
    }

    #[must_use]
    pub const fn visibility(&self) -> Visibility {
        self.data.visibility
    }

    /// Header through the last condition or action line
    #[must_use]
    pub const fn span(&self) -> LineSpan {
        LineSpan::from_indices(self.data.header, self.data.last)
    }

    #[must_use]
    pub const fn header(&self) -> Line<'d> {
        Line::new(self.doc, self.data.header)
    }

    /// Whether the header line passed validation
    #[must_use]
    pub const fn is_valid(&self) -> bool {
        self.data.valid
    }

    /// Whether the block has a `Continue` action
    #[must_use]
    pub const fn continues(&self) -> bool {
        self.data.continues
    }

    /// Condition, action and unknown lines, in order
    pub fn rules(&self) -> impl ExactSizeIterator<Item = Rule<'d>> + use<'d> {
        let doc = self.doc;
        doc.rules
            .get(self.data.rules.0..self.data.rules.1)
            .unwrap_or_default()
            .iter()
            .map(move |data| Rule { doc, data })
    }

    /// Every line of the block span, comments included
    pub fn lines(&self) -> impl Iterator<Item = Line<'d>> + use<'d> {
        let doc = self.doc;
        (self.data.header..=self.data.last).map(move |index| Line::new(doc, index))
    }
}

/// A condition, action or unknown keyword line inside a block
#[derive(Clone, Copy, Debug)]
pub struct Rule<'d> {
    doc: &'d Document,
    data: &'d RuleData,
}

impl<'d> Rule<'d> {
    #[must_use]
    pub const fn keyword(&self) -> Keyword {
        self.data.keyword
    }

    /// The operator as written; `None` reads as `=`
    #[must_use]
    pub const fn operator(&self) -> Option<Operator> {
        self.data.operator
    }

    /// Whether the line passed validation; diagnostics explain failures
    #[must_use]
    pub const fn is_valid(&self) -> bool {
        self.data.valid
    }

    #[must_use]
    pub const fn line(&self) -> Line<'d> {
        Line::new(self.doc, self.data.line)
    }

    #[must_use]
    pub fn is_continue(&self) -> bool {
        self.data.keyword == Keyword::Action(Action::Continue)
    }

    /// Value tokens after the keyword and operator
    #[must_use]
    pub fn arg_tokens(&self) -> &'d [Token] {
        self.doc
            .tokens
            .get(self.data.args.0..self.data.args.1)
            .unwrap_or_default()
    }

    /// Values with surrounding quotes removed
    pub fn args(&self) -> impl ExactSizeIterator<Item = &'d str> + Clone + use<'d> {
        let doc = self.doc;
        self.arg_tokens()
            .iter()
            .map(move |token| unquote(doc.slice(token.span), token.kind))
    }
}

/// `Import "file.filter" Optional`
#[derive(Clone, Copy, Debug)]
pub struct Import<'d> {
    doc: &'d Document,
    data: &'d ImportData,
}

impl<'d> Import<'d> {
    #[must_use]
    pub const fn line(&self) -> Line<'d> {
        Line::new(self.doc, self.data.line)
    }

    /// File name without quotes; `None` when the line is malformed
    #[must_use]
    pub fn path(&self) -> Option<&'d str> {
        let token = self.doc.tokens.get(self.data.path?)?;
        let text = self.doc.slice(token.span);
        text.strip_prefix('"')?.strip_suffix('"')
    }

    /// Whether a missing file is skipped
    #[must_use]
    pub const fn is_optional(&self) -> bool {
        self.data.optional
    }
}
