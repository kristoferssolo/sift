//! Line classification, block structure and diagnostics

use sift_game::Game;

use crate::{
    diagnostic::{Diagnostic, DiagnosticKind, Severity},
    keyword::{Action, Keyword, Visibility},
    syntax::{
        BOM, BlockData, Document, ImportData, LineData, LineKind, RuleData, StatementData, Token,
        TokenKind,
        check::{self, Problem},
        lexer::{RawLine, lex},
        unquote,
    },
    value::Operator,
};

pub(super) fn parse(text: String, game: Game) -> Document {
    let bom = text.starts_with(BOM);
    let start = if bom { BOM.len() } else { 0 };
    let (raw, tokens) = lex(&text, start);
    let mut builder = Builder {
        game,
        text: &text,
        tokens: &tokens,
        lines: Vec::with_capacity(raw.len()),
        rules: Vec::with_capacity(raw.len()),
        statements: Vec::new(),
        diagnostics: Vec::new(),
        block: None,
    };
    for line in raw {
        builder.line(&line);
    }
    builder.close_block();
    let Builder {
        lines,
        rules,
        statements,
        diagnostics,
        ..
    } = builder;
    Document {
        game,
        text,
        load: 0,
        shape: 0,
        bom,
        lines,
        tokens,
        rules,
        statements,
        diagnostics,
    }
}

struct Builder<'t> {
    game: Game,
    text: &'t str,
    tokens: &'t [Token],
    lines: Vec<LineData>,
    rules: Vec<RuleData>,
    statements: Vec<StatementData>,
    diagnostics: Vec<Diagnostic>,
    block: Option<BlockData>,
}

impl<'t> Builder<'t> {
    fn slice(&self, token: &Token) -> &'t str {
        self.text
            .get(token.span.start..token.span.end)
            .unwrap_or_default()
    }

    /// Token text with quotes removed
    fn value(&self, token: &Token) -> &'t str {
        unquote(self.slice(token), token.kind)
    }

    fn report(&mut self, line: usize, offset: usize, severity: Severity, kind: DiagnosticKind) {
        let start = self.lines.get(line).map_or(0, |l| l.span.start);
        let column = self
            .text
            .get(start..offset)
            .map_or(0, |prefix| prefix.chars().count());
        self.diagnostics.push(Diagnostic {
            line: line.saturating_add(1),
            column: column.saturating_add(1),
            severity,
            kind,
        });
    }

    fn line(&mut self, raw: &RawLine) {
        let index = self.lines.len();
        let (first, end) = (raw.tokens.start, raw.tokens.end);
        self.lines.push(LineData {
            span: raw.span,
            ending: raw.ending,
            tokens: (first, end),
            kind: LineKind::Blank,
        });
        let tokens = self.tokens;
        let all = tokens.get(first..end).unwrap_or_default();
        for token in all.iter().filter(|t| t.kind == TokenKind::Unterminated) {
            self.report(
                index,
                token.span.start,
                Severity::Error,
                DiagnosticKind::UnterminatedQuote,
            );
        }
        // Code tokens end where a comment starts
        let code_end = all
            .iter()
            .position(|t| t.kind == TokenKind::Comment)
            .map_or(end, |i| first.saturating_add(i));
        let kind = self.classify(index, first, code_end, all.first());
        if let Some(line) = self.lines.last_mut() {
            line.kind = kind;
        }
    }

    fn classify(
        &mut self,
        index: usize,
        first: usize,
        code_end: usize,
        head: Option<&Token>,
    ) -> LineKind {
        let Some(head) = head else {
            return LineKind::Blank;
        };
        if head.kind == TokenKind::Comment {
            return LineKind::Comment;
        }
        let word = (head.kind == TokenKind::Word).then(|| self.slice(head));
        let rest = first.saturating_add(1)..code_end;
        if let Some(visibility) = word.and_then(Visibility::from_keyword) {
            self.header(index, visibility, rest);
            return LineKind::Header(visibility);
        }
        if word.is_some_and(|w| w.eq_ignore_ascii_case("Import")) {
            self.import(index, rest);
            return LineKind::Import;
        }
        let Some(block) = self.block.as_mut() else {
            self.report(
                index,
                head.span.start,
                Severity::Error,
                DiagnosticKind::OutsideBlock,
            );
            return LineKind::Orphan;
        };
        block.last = index;
        self.rule(index, word, head, rest);
        LineKind::Rule
    }

    fn header(&mut self, index: usize, visibility: Visibility, rest: std::ops::Range<usize>) {
        self.close_block();
        let tokens = self.tokens;
        let extra = tokens.get(rest).and_then(<[Token]>::first);
        if let Some(extra) = extra {
            self.report(
                index,
                extra.span.start,
                Severity::Error,
                DiagnosticKind::TrailingText(visibility.name().into()),
            );
        }
        let at = self.rules.len();
        self.block = Some(BlockData {
            index: self.statements.len(),
            visibility,
            header: index,
            last: index,
            rules: (at, at),
            continues: false,
            valid: extra.is_none(),
        });
    }

    fn import(&mut self, index: usize, rest: std::ops::Range<usize>) {
        self.close_block();
        let start = rest.start;
        let tokens = self.tokens;
        let args = tokens.get(rest).unwrap_or_default();
        let (path, optional) = match args {
            [path] if path.kind == TokenKind::Quoted => (Some(start), false),
            [path, flag]
                if path.kind == TokenKind::Quoted
                    && flag.kind == TokenKind::Word
                    && self.slice(flag).eq_ignore_ascii_case("Optional") =>
            {
                (Some(start), true)
            }
            _ => {
                let offset = self.lines.get(index).map_or(0, |l| l.span.start);
                let offset = args.first().map_or(offset, |t| t.span.start);
                self.report(
                    index,
                    offset,
                    Severity::Error,
                    DiagnosticKind::InvalidImport,
                );
                (None, false)
            }
        };
        self.statements.push(StatementData::Import(ImportData {
            line: index,
            path,
            optional,
        }));
    }

    fn rule(
        &mut self,
        index: usize,
        word: Option<&str>,
        head: &Token,
        rest: std::ops::Range<usize>,
    ) {
        let keyword = word.map_or(Keyword::Unknown, |w| Keyword::lookup(w, self.game));
        if keyword == Keyword::Unknown {
            let severity = if word.is_some() {
                Severity::Warning
            } else {
                Severity::Error
            };
            self.report(
                index,
                head.span.start,
                severity,
                DiagnosticKind::UnknownKeyword(self.slice(head).into()),
            );
        }
        let mut args = rest.clone();
        let mut operator = None;
        let mut valid = keyword != Keyword::Unknown;
        let tokens = self.tokens;
        let head_token = tokens.get(rest).and_then(<[Token]>::first);
        if let Some(token) = head_token.filter(|t| t.kind == TokenKind::Operator) {
            let text = self.slice(token);
            operator = Operator::parse(text);
            if operator.is_none() {
                valid = false;
                self.report(
                    index,
                    token.span.start,
                    Severity::Error,
                    DiagnosticKind::UnknownOperator(text.into()),
                );
            }
            args.start = args.start.saturating_add(1);
        }
        let arg_tokens = tokens.get(args.clone()).unwrap_or_default();
        if arg_tokens.iter().any(|t| t.kind == TokenKind::Unterminated) {
            valid = false;
        }
        let values = arg_tokens.iter().map(|t| self.value(t));
        let checked = match keyword {
            Keyword::Condition(condition) if valid => {
                check::condition(condition, operator, &values)
            }
            Keyword::Action(action) if valid => check::action(action, operator, &values),
            _ => Ok(()),
        };
        if let Err(Problem { kind, arg }) = checked {
            valid = false;
            let offset = arg
                .and_then(|i| arg_tokens.get(i))
                .map_or(head.span.start, |t| t.span.start);
            self.report(index, offset, Severity::Error, kind);
        }
        self.rules.push(RuleData {
            line: index,
            keyword,
            operator,
            args: (args.start, args.end),
            valid,
        });
        if let Some(block) = self.block.as_mut() {
            block.rules.1 = self.rules.len();
            block.continues |= keyword == Keyword::Action(Action::Continue);
        }
    }

    fn close_block(&mut self) {
        if let Some(block) = self.block.take() {
            self.statements.push(StatementData::Block(block));
        }
    }
}
