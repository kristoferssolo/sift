/// Set of small indices
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Bits(Vec<u64>);

const WORD: usize = 64;

/// Word index and mask of one bit
fn slot(index: usize) -> (usize, u64) {
    let shift = u32::try_from(index % WORD).unwrap_or(0);
    (index / WORD, 1_u64.rotate_left(shift))
}

impl Bits {
    /// Empty set with room for indices below `len`
    pub(super) fn new(len: usize) -> Self {
        Self(vec![0; len.div_ceil(WORD)])
    }

    /// Indices at or above the length are ignored
    pub(super) fn insert(&mut self, index: usize) {
        let (word, mask) = slot(index);
        if let Some(word) = self.0.get_mut(word) {
            *word |= mask;
        }
    }

    pub(super) fn contains(&self, index: usize) -> bool {
        let (word, mask) = slot(index);
        self.0.get(word).is_some_and(|word| word & mask != 0)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.iter().all(|word| *word == 0)
    }

    pub(super) fn count(&self) -> u32 {
        self.0.iter().map(|word| word.count_ones()).sum()
    }

    pub(super) fn union_with(&mut self, other: &Self) {
        for (a, b) in self.0.iter_mut().zip(&other.0) {
            *a |= b;
        }
    }

    pub(super) fn remove_all(&mut self, other: &Self) {
        for (a, b) in self.0.iter_mut().zip(&other.0) {
            *a &= !b;
        }
    }

    pub(super) fn intersection(&self, other: &Self) -> Self {
        Self(self.0.iter().zip(&other.0).map(|(a, b)| a & b).collect())
    }

    pub(super) fn intersects(&self, other: &Self) -> bool {
        self.0.iter().zip(&other.0).any(|(a, b)| a & b != 0)
    }

    pub(super) fn is_subset(&self, other: &Self) -> bool {
        self.0.iter().zip(&other.0).all(|(a, b)| a & !b == 0)
    }

    pub(super) fn first(&self) -> Option<usize> {
        self.iter().next()
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.0.len().saturating_mul(WORD)).filter(|index| self.contains(*index))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[usize]) -> Bits {
        let mut bits = Bits::new(130);
        for item in items {
            bits.insert(*item);
        }
        bits
    }

    #[test]
    fn set_operations_cross_word_boundaries() {
        let a = set(&[0, 63, 64, 129]);
        let b = set(&[63, 129]);
        assert!(b.is_subset(&a) && !a.is_subset(&b));
        assert_eq!(a.intersection(&b), b);
        let mut rest = a.clone();
        rest.remove_all(&b);
        assert_eq!(rest.iter().collect::<Vec<_>>(), [0, 64]);
        assert!(!rest.intersects(&b) && a.intersects(&b));
        rest.union_with(&b);
        assert_eq!(rest, a);
        assert_eq!(a.count(), 4);
    }
}
