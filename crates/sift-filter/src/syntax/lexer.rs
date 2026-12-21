//! Line splitting and tokens
//!
//! Every delimiter is ASCII, so byte offsets taken at delimiters always fall on
//! UTF-8 character boundaries.

use std::ops::Range;

use crate::syntax::{LineEnding, Span, Token, TokenKind};

/// One physical line before classification
pub(super) struct RawLine {
    /// Content without the line ending
    pub(super) span: Span,
    pub(super) ending: LineEnding,
    /// Indices into the token list
    pub(super) tokens: Range<usize>,
}

/// Split `text[start..]` into lines and tokens
pub(super) fn lex(text: &str, start: usize) -> (Vec<RawLine>, Vec<Token>) {
    let bytes = text.as_bytes();
    // A filter line averages around 25 bytes and 3 tokens
    let mut lines = Vec::with_capacity(bytes.len() / 24);
    let mut tokens = Vec::with_capacity(bytes.len() / 8);
    let mut pos = start;
    while pos < bytes.len() {
        let rest = bytes.get(pos..).unwrap_or_default();
        let (content_end, ending, next) = rest
            .iter()
            .position(|&b| matches!(b, b'\n' | b'\r'))
            .map_or((bytes.len(), LineEnding::None, bytes.len()), |offset| {
                let at = pos.saturating_add(offset);
                let after = at.saturating_add(1);
                match (bytes.get(at), bytes.get(after)) {
                    (Some(b'\r'), Some(b'\n')) => (at, LineEnding::CrLf, after.saturating_add(1)),
                    (Some(b'\r'), _) => (at, LineEnding::Cr, after),
                    _ => (at, LineEnding::Lf, after),
                }
            });
        let first = tokens.len();
        tokenize(bytes, pos, content_end, &mut tokens);
        lines.push(RawLine {
            span: Span::new(pos, content_end),
            ending,
            tokens: first..tokens.len(),
        });
        pos = next;
    }
    (lines, tokens)
}

const fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | 0x0B | 0x0C)
}

/// 1-based line and column just past `text`, counting characters
pub(super) fn end_position(text: &str) -> (usize, usize) {
    let (lines, _) = lex(text, 0);
    match lines.last() {
        None => (1, 1),
        Some(line) if line.ending != LineEnding::None => (lines.len().saturating_add(1), 1),
        Some(line) => {
            let content = text.get(line.span.start..line.span.end).unwrap_or_default();
            (lines.len(), content.chars().count().saturating_add(1))
        }
    }
}

const fn is_operator(b: u8) -> bool {
    matches!(b, b'<' | b'>' | b'=' | b'!')
}

const fn is_word(b: u8) -> bool {
    !is_space(b) && !is_operator(b) && !matches!(b, b'#' | b'"')
}

/// First offset at or after `from` and before `end` whose byte fails `keep`
fn scan(bytes: &[u8], from: usize, end: usize, keep: impl Fn(u8) -> bool) -> usize {
    bytes
        .get(from..end)
        .and_then(|run| run.iter().position(|&b| !keep(b)))
        .map_or(end, |offset| from.saturating_add(offset))
}

fn tokenize(bytes: &[u8], start: usize, end: usize, tokens: &mut Vec<Token>) {
    let mut pos = scan(bytes, start, end, is_space);
    while let Some(&b) = bytes.get(pos).filter(|_| pos < end) {
        let (kind, stop) = match b {
            b'#' => (TokenKind::Comment, end),
            b'"' => {
                let body = pos.saturating_add(1);
                let close = scan(bytes, body, end, |b| b != b'"');
                if close < end {
                    (TokenKind::Quoted, close.saturating_add(1))
                } else {
                    (TokenKind::Unterminated, end)
                }
            }
            b if is_operator(b) => (TokenKind::Operator, scan(bytes, pos, end, is_operator)),
            _ => (TokenKind::Word, scan(bytes, pos, end, is_word)),
        };
        tokens.push(Token {
            kind,
            span: Span::new(pos, stop),
        });
        pos = scan(bytes, stop, end, is_space);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(TokenKind, &str)> {
        let (_, tokens) = lex(text, 0);
        tokens
            .iter()
            .map(|t| (t.kind, text.get(t.span.start..t.span.end).unwrap()))
            .collect()
    }

    #[test]
    fn operators_split_from_attached_values() {
        assert_eq!(
            kinds("HasExplicitMod >=2 \"of Haast\" # note"),
            [
                (TokenKind::Word, "HasExplicitMod"),
                (TokenKind::Operator, ">="),
                (TokenKind::Word, "2"),
                (TokenKind::Quoted, "\"of Haast\""),
                (TokenKind::Comment, "# note"),
            ]
        );
    }

    #[test]
    fn hash_inside_quotes_is_text_and_open_quotes_run_to_the_end() {
        assert_eq!(
            kinds("BaseType \"A # B\" \"open # x"),
            [
                (TokenKind::Word, "BaseType"),
                (TokenKind::Quoted, "\"A # B\""),
                (TokenKind::Unterminated, "\"open # x"),
            ]
        );
    }

    #[test]
    fn line_endings_and_lone_carriage_returns() {
        let text = "a\r\nb\rc\nd";
        let (lines, _) = lex(text, 0);
        let endings: Vec<_> = lines.iter().map(|l| l.ending).collect();
        assert_eq!(
            endings,
            [
                LineEnding::CrLf,
                LineEnding::Cr,
                LineEnding::Lf,
                LineEnding::None
            ]
        );
        assert_eq!(text.get(lines[1].span.start..lines[1].span.end), Some("b"));
        assert_eq!(end_position("ab\r\ncé"), (2, 3));
        assert_eq!(end_position("ab\r"), (2, 1));
    }
}
