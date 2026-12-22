//! Stand-in for the in-game search box, written from the documented syntax
//! and sharing no code with the generator

use std::{iter::Peekable, str::Chars};

/// A parsed search
pub(super) struct Search(Vec<Term>);

struct Term {
    inverted: bool,
    pattern: Pattern,
}

/// Item text as the search box sees it: lowercase lines
pub(super) struct Item(Vec<Vec<char>>);

impl Item {
    pub(super) fn new(text: &str) -> Self {
        Self(
            text.lines()
                .map(|line| line.to_lowercase().chars().collect())
                .collect(),
        )
    }
}

impl Search {
    pub(super) fn parse(search: &str) -> Self {
        let terms = terms(search)
            .iter()
            .map(|term| {
                let (inverted, source) = term
                    .strip_prefix('!')
                    .map_or((false, term.as_str()), |source| (true, source));
                Term {
                    inverted,
                    pattern: Pattern::parse(source),
                }
            })
            .collect();
        Self(terms)
    }

    /// Whether the search box would highlight the item
    pub(super) fn matches(&self, item: &Item) -> bool {
        self.0
            .iter()
            .all(|term| item.0.iter().any(|line| term.pattern.find(line)) != term.inverted)
    }
}

/// Split on spaces outside quotes
fn terms(search: &str) -> Vec<String> {
    let mut terms = vec![String::new()];
    let mut quoted = false;
    for c in search.chars() {
        match c {
            '"' => quoted = !quoted,
            ' ' if !quoted => terms.push(String::new()),
            _ => terms.last_mut().unwrap().push(c),
        }
    }
    assert!(!quoted, "unbalanced quotes in {search}");
    terms.retain(|term| !term.is_empty());
    terms
}

#[derive(Debug)]
enum Node {
    Char(char),
    Digit,
    /// Inclusive ranges
    Class(Vec<(char, char)>),
    Group(Pattern),
    Repeat(Box<Self>, usize),
    /// `.*`, which never crosses a line
    Gap,
    End,
}

/// Alternatives, each a sequence
#[derive(Debug)]
struct Pattern(Vec<Vec<Node>>);

impl Pattern {
    fn parse(source: &str) -> Self {
        let source = source.to_lowercase();
        let mut chars = source.chars().peekable();
        let pattern = Self::alternatives(&mut chars);
        assert_eq!(chars.next(), None, "unbalanced group in {source}");
        pattern
    }

    /// Read up to the end of the group or of the source
    fn alternatives(chars: &mut Peekable<Chars<'_>>) -> Self {
        let mut out = vec![Vec::new()];
        while let Some(c) = chars.next_if(|c| *c != ')') {
            let node = match c {
                '|' => {
                    out.push(Vec::new());
                    continue;
                }
                '(' => {
                    let group = Self::alternatives(chars);
                    assert_eq!(chars.next(), Some(')'), "open group");
                    Node::Group(group)
                }
                '\\' => match chars.next().unwrap() {
                    'd' => Node::Digit,
                    c if c.is_alphanumeric() => panic!("unsupported escape {c}"),
                    c => Node::Char(c),
                },
                '[' => {
                    let set: Vec<char> = chars.by_ref().take_while(|c| *c != ']').collect();
                    Node::Class(match *set {
                        [low, '-', high] => vec![(low, high)],
                        _ => set.iter().map(|c| (*c, *c)).collect(),
                    })
                }
                '{' => {
                    let count: String = chars.by_ref().take_while(|c| *c != '}').collect();
                    let node = out.last_mut().unwrap().pop().expect("nothing to repeat");
                    Node::Repeat(Box::new(node), count.parse().unwrap())
                }
                '$' => Node::End,
                '.' if chars.next_if_eq(&'*').is_some() => Node::Gap,
                '.' | '*' | '+' | '?' | '^' | ']' | '}' => panic!("unsupported syntax {c}"),
                c => Node::Char(c),
            };
            out.last_mut().unwrap().push(node);
        }
        Self(out)
    }

    fn find(&self, line: &[char]) -> bool {
        (0..=line.len()).any(|start| self.run(line, start, &|_| true))
    }

    /// Whether some alternative matches at `at` and `then` accepts where it
    /// ends
    fn run(&self, line: &[char], at: usize, then: &dyn Fn(usize) -> bool) -> bool {
        self.0.iter().any(|nodes| sequence(nodes, line, at, then))
    }
}

fn sequence(nodes: &[Node], line: &[char], at: usize, then: &dyn Fn(usize) -> bool) -> bool {
    nodes.split_first().map_or_else(
        || then(at),
        |(node, rest)| node.run(line, at, &|end| sequence(rest, line, end, then)),
    )
}

impl Node {
    fn run(&self, line: &[char], at: usize, then: &dyn Fn(usize) -> bool) -> bool {
        let one = |accepts: &dyn Fn(char) -> bool| {
            line.get(at).is_some_and(|c| accepts(*c)) && then(at.saturating_add(1))
        };
        match self {
            Self::Char(c) => one(&|other| other == *c),
            Self::Digit => one(&|c| c.is_ascii_digit()),
            Self::Class(ranges) => {
                one(&|c| ranges.iter().any(|(low, high)| (*low..=*high).contains(&c)))
            }
            Self::Group(pattern) => pattern.run(line, at, then),
            Self::Repeat(node, count) => repeat(node, *count, line, at, then),
            Self::Gap => (at..=line.len()).any(then),
            Self::End => at == line.len() && then(at),
        }
    }
}

fn repeat(
    node: &Node,
    count: usize,
    line: &[char],
    at: usize,
    then: &dyn Fn(usize) -> bool,
) -> bool {
    count.checked_sub(1).map_or_else(
        || then(at),
        |left| node.run(line, at, &|end| repeat(node, left, line, end, then)),
    )
}

#[test]
fn the_stand_in_follows_the_syntax() {
    let item = Item::new("Item Class: Maps\nAtlas Drops: +85% (augmented)\nMonsters Poison on Hit");
    for (search, expected) in [
        ("poison", true),
        ("poison maps", true),
        ("poison flasks", false),
        ("\"poison on\"", true),
        ("\"poison maps\"", false),
        ("!poison", false),
        ("!flasks|charms", true),
        ("\"!flasks|on hit\"", false),
        (r#""ps: \+([89]\d|\d{3})""#, true),
        (r#""ps: \+(9\d|\d{3})""#, false),
        ("atlas.*85", true),
        ("85.*atlas", false),
        ("maps.*poison", false),
        ("hit$", true),
        ("poison$", false),
    ] {
        assert_eq!(Search::parse(search).matches(&item), expected, "{search}");
    }
}
