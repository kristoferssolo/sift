use std::fmt;

/// `Sockets: R-G-B W`: groups split by spaces, links within a group by `-`
///
/// `PoE2` prints unlinked rune sockets (`S S`) and gem sockets on meta gems
/// (`G G G G`), so every `PoE2` group holds one socket.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Sockets {
    groups: Vec<Vec<Socket>>,
}

/// One socket, named by its clipboard letter
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Socket {
    /// `R`
    Red,
    /// `G`
    Green,
    /// `B`
    Blue,
    /// `W`
    White,
    /// `A`, `PoE1` abyssal socket
    Abyss,
    /// `D`, `PoE1` resonator socket
    Delve,
    /// `S`, `PoE2` rune or soul core socket
    Rune,
}

const LETTERS: [(char, Socket); 7] = [
    ('R', Socket::Red),
    ('G', Socket::Green),
    ('B', Socket::Blue),
    ('W', Socket::White),
    ('A', Socket::Abyss),
    ('D', Socket::Delve),
    ('S', Socket::Rune),
];

impl Socket {
    fn from_letter(letter: &str) -> Option<Self> {
        let mut chars = letter.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            return None;
        };
        LETTERS
            .iter()
            .find_map(|(l, socket)| (*l == c).then_some(*socket))
    }

    const fn letter(self) -> char {
        match self {
            Self::Red => 'R',
            Self::Green => 'G',
            Self::Blue => 'B',
            Self::White => 'W',
            Self::Abyss => 'A',
            Self::Delve => 'D',
            Self::Rune => 'S',
        }
    }
}

impl Sockets {
    /// Parse the text after `Sockets: `; any empty group or unknown letter fails
    pub(crate) fn parse(text: &str) -> Option<Self> {
        text.split(' ')
            .map(|group| group.split('-').map(Socket::from_letter).collect())
            .collect::<Option<Vec<Vec<_>>>>()
            .map(|groups| Self { groups })
    }

    /// Linked groups, in clipboard order
    #[must_use]
    pub fn groups(&self) -> &[Vec<Socket>] {
        &self.groups
    }

    #[must_use]
    pub fn count(&self) -> usize {
        self.groups.iter().map(Vec::len).sum()
    }

    /// Size of the largest linked group
    #[must_use]
    pub fn max_links(&self) -> usize {
        self.groups.iter().map(Vec::len).max().unwrap_or_default()
    }
}

impl fmt::Display for Sockets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, group) in self.groups.iter().enumerate() {
            if i > 0 {
                f.write_str(" ")?;
            }
            for (j, socket) in group.iter().enumerate() {
                if j > 0 {
                    f.write_str("-")?;
                }
                write!(f, "{}", socket.letter())?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_groups_round_trip() {
        let sockets = Sockets::parse("R-G-B W-A S").unwrap();
        assert_eq!(sockets.count(), 6);
        assert_eq!(sockets.max_links(), 3);
        assert_eq!(sockets.to_string(), "R-G-B W-A S");
    }

    #[test]
    fn malformed_socket_text_is_rejected() {
        for text in ["", "R--G", "R  G", "X", "RG", "R-"] {
            assert_eq!(Sockets::parse(text), None, "{text:?}");
        }
    }
}
