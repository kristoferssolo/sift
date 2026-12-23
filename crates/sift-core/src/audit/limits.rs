//! The price limits between the tiers of one category
//!
//! The limits come from the filter itself. For two neighbouring tiers, every
//! gap between two neighbouring prices is a possible limit, and the one that
//! leaves the fewest items on the wrong side wins: items of the upper tiers
//! priced below it, and items of the lower tiers priced above it. Of equally
//! good gaps the lowest wins, because then items move up, which cannot hide
//! them. The limit is the geometric middle of the gap.
//!
//! What follows from that:
//!
//! - A filter whose tiers are in price order already gets no suggestions,
//!   however wide its tiers are.
//! - A move that crosses a limit takes one item off that limit's wrong side,
//!   and no other gap gains more than that. So applying some suggestions
//!   changes neither the limits nor the other suggestions.
//! - An item moves only once it is [`MARGIN`] times beyond the limit, so its
//!   price has to change by the square of that before it moves back.

/// How far beyond a limit a price is before its item changes tiers
pub(super) const MARGIN: f64 = 1.5;

/// What an item cost lately
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Priced {
    /// Position of the item's tier, 0 for the most valuable
    pub(super) tier: usize,
    pub(super) price: f64,
    /// The usual price of the last week
    pub(super) typical: f64,
}

/// The lowest price of every tier but the last, most valuable tier first
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Limits(Vec<f64>);

impl Limits {
    /// The limits that fit `items` in `tiers` tiers best; `None` when the
    /// prices have no gap to put a limit in
    pub(super) fn fit(tiers: usize, items: &[Priced]) -> Option<Self> {
        let mut prices: Vec<f64> = items.iter().map(|item| item.price).collect();
        prices.sort_by(f64::total_cmp);
        prices.dedup();
        let gaps: Vec<(f64, f64)> = prices
            .iter()
            .zip(prices.iter().skip(1))
            .map(|(low, high)| (*low, *high))
            .collect();
        let limits = (1..tiers).map(|upper| {
            let misplaced = |(low, high): &(f64, f64)| {
                items
                    .iter()
                    .filter(|item| {
                        if item.tier < upper {
                            item.price <= *low
                        } else {
                            item.price >= *high
                        }
                    })
                    .count()
            };
            // The first of equal minimums, so the lowest gap
            let (low, high) = gaps.iter().min_by_key(|gap| misplaced(gap))?;
            Some((low * high).sqrt())
        });
        limits.collect::<Option<_>>().map(Self)
    }

    /// The lowest price of `tier`; `None` for the last tier, which takes
    /// everything below the others
    pub(super) fn floor(&self, tier: usize) -> Option<f64> {
        self.0.get(tier).copied()
    }

    /// Whether some price belongs in `tier`
    pub(super) fn has_room(&self, tier: usize) -> bool {
        let above = tier.checked_sub(1).and_then(|above| self.floor(above));
        above.is_none_or(|above| self.floor(tier).is_none_or(|floor| floor < above))
    }

    /// The tier `item` should move to; `None` while its price today or its
    /// usual price still fits where it is
    pub(super) fn target(&self, item: &Priced) -> Option<usize> {
        let least = item.price.min(item.typical);
        let most = item.price.max(item.typical);
        let (above, below) = self.0.split_at_checked(item.tier).unwrap_or((&self.0, &[]));
        let raised = above.iter().position(|limit| least >= limit * MARGIN);
        raised.or_else(|| {
            let passed = below.iter().take_while(|limit| most * MARGIN <= **limit);
            let passed = passed.count();
            (passed > 0).then(|| item.tier.saturating_add(passed))
        })
    }
}

#[cfg(test)]
mod tests {
    use proptest::{collection::vec, prelude::*};

    use super::*;

    fn steady(tier: usize, price: f64) -> Priced {
        Priced {
            tier,
            price,
            typical: price,
        }
    }

    fn tiers(tiers: &[&[f64]]) -> Vec<Priced> {
        let items = tiers.iter().enumerate();
        items
            .flat_map(|(tier, prices)| prices.iter().map(move |price| steady(tier, *price)))
            .collect()
    }

    fn moves(count: usize, items: &[Priced]) -> Vec<(f64, usize, usize)> {
        let limits = Limits::fit(count, items).unwrap();
        let moves = items.iter().filter_map(|item| {
            let to = limits.target(item)?;
            Some((item.price, item.tier, to))
        });
        moves.collect()
    }

    #[test]
    fn limits_sit_in_the_gaps_between_ordered_tiers() {
        let items = tiers(&[&[300_000.0, 200.0], &[50.0, 8.0], &[2.0, 0.1]]);
        let limits = Limits::fit(3, &items).unwrap();
        assert_eq!(limits, Limits(vec![100.0, 4.0]));
        assert_eq!(moves(3, &items), []);
    }

    #[test]
    fn only_items_clearly_out_of_place_move() {
        let items = tiers(&[
            &[400.0, 250.0, 200.0, 1.0],
            &[600.0, 60.0, 40.0, 20.0],
            &[5.0, 3.0, 2.0, 45.0],
        ]);
        assert_eq!(moves(3, &items), [(1.0, 0, 2), (600.0, 1, 0), (45.0, 2, 1)]);
    }

    #[test]
    fn equally_good_limits_prefer_raising() {
        // Either 235 is too cheap for the first tier or 5000 too dear for
        // the second
        let items = tiers(&[&[310_908.0, 235.0], &[5000.0, 11.0]]);
        assert_eq!(moves(2, &items), [(5000.0, 1, 0)]);
    }

    #[test]
    fn an_item_near_a_limit_stays_on_either_side() {
        for near in [140.0, 100.0, 70.0] {
            for tier in [0, 1] {
                let mut items = tiers(&[&[900.0, 500.0, 200.0], &[50.0, 20.0, 10.0]]);
                items.push(steady(tier, near));
                assert_eq!(moves(2, &items), [], "{near} in {tier}");
            }
        }
    }

    #[test]
    fn a_price_that_only_spiked_today_moves_nothing() {
        let mut items = tiers(&[&[900.0, 500.0, 200.0], &[50.0, 20.0, 10.0]]);
        let spike = Priced {
            tier: 1,
            price: 800.0,
            typical: 15.0,
        };
        items.push(spike);
        assert_eq!(moves(2, &items), []);
        items.pop();
        items.push(Priced {
            typical: 600.0,
            ..spike
        });
        assert_eq!(moves(2, &items), [(800.0, 1, 0)]);
    }

    #[test]
    fn a_tier_whose_items_all_belong_elsewhere_has_no_room() {
        let items = tiers(&[&[200.0, 100.0], &[2.0], &[20.0, 15.0, 10.0, 5.0, 1.0]]);
        let limits = Limits::fit(3, &items).unwrap();
        assert_eq!([0, 1, 2].map(|t| limits.has_room(t)), [true, false, true]);
        assert_eq!(moves(3, &items), [(2.0, 1, 2)]);
    }

    #[test]
    fn equal_prices_have_no_limits() {
        assert_eq!(Limits::fit(2, &tiers(&[&[5.0], &[5.0]])), None);
        assert_eq!(Limits::fit(2, &[]), None);
    }

    const TIERS: usize = 4;

    fn items() -> impl Strategy<Value = Vec<Priced>> {
        // Prices from 0.01 to a million, which often repeat
        let price = (0_i32..60).prop_map(|step| 1.36_f64.powi(step) / 100.0);
        let item = (0..TIERS, price, 0.3_f64..3.0).prop_map(|(tier, price, usual)| Priced {
            tier,
            price,
            typical: price * usual,
        });
        vec(item, 2..60)
    }

    proptest! {
        #[test]
        fn limits_never_rise_from_tier_to_tier(items in items()) {
            let Some(limits) = Limits::fit(TIERS, &items) else { return Ok(()) };
            prop_assert!(limits.0.is_sorted_by(|above, below| above >= below));
        }

        #[test]
        fn applied_suggestions_change_nothing_else(
            items in items(),
            picks in vec(any::<bool>(), 60),
        ) {
            let Some(limits) = Limits::fit(TIERS, &items) else { return Ok(()) };
            let targets: Vec<_> = items.iter().map(|item| limits.target(item)).collect();
            let mut applied = items;
            let mut left = targets.clone();
            for (index, target) in targets.iter().enumerate() {
                if let Some(target) = target.filter(|_| picks[index]) {
                    applied[index].tier = target;
                    left[index] = None;
                }
            }
            prop_assert_eq!(Limits::fit(TIERS, &applied), Some(limits.clone()));
            let after: Vec<_> = applied.iter().map(|item| limits.target(item)).collect();
            prop_assert_eq!(after, left);
        }

        #[test]
        fn a_moved_item_stays_when_two_prices_swap(items in items(), at in 0_usize..60) {
            let Some(limits) = Limits::fit(TIERS, &items) else { return Ok(()) };
            let mut applied = items;
            for item in &mut applied {
                item.typical = item.price;
            }
            let moved = applied.iter().position(|item| limits.target(item).is_some());
            let Some(moved) = moved else { return Ok(()) };
            let from = applied[moved].tier;
            applied[moved].tier = limits.target(&applied[moved]).unwrap();
            let mut order: Vec<usize> = (0..applied.len()).collect();
            order.sort_by(|a, b| applied[*a].price.total_cmp(&applied[*b].price));
            let at = at.checked_rem(order.len().saturating_sub(1)).unwrap_or(0);
            let (low, high) = (order[at], order[at.saturating_add(1)]);
            if low == moved || high == moved {
                return Ok(());
            }
            let price = applied[low].price;
            applied[low].price = applied[high].price;
            applied[high].price = price;
            for item in &mut applied {
                item.typical = item.price;
            }
            if let Some(limits) = Limits::fit(TIERS, &applied) {
                prop_assert_ne!(limits.target(&applied[moved]), Some(from));
            }
        }
    }
}
