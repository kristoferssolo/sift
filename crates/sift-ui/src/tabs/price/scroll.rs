//! How far the user got through a search's listings, which decides when to
//! fetch more

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Scroll {
    offset: f32,
    /// How many listings there were when scrolling last asked for more
    asked_at: Option<usize>,
}

impl Scroll {
    /// The user scrolled to `offset` in `listed` listings; returns whether
    /// that asks for more, which it does once for the same listings
    pub(super) fn to(&mut self, offset: f32, near_end: bool, listed: usize) -> bool {
        let down = offset > self.offset;
        self.offset = offset;
        let asks = down && near_end && self.asked_at != Some(listed);
        if asks {
            self.asked_at = Some(listed);
        }
        asks
    }
}
