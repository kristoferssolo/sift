//! Which prices are good enough to judge a tier by

use sift_game::Game;
use sift_pricing::PriceLine;

/// Units the feed must have seen traded before a price counts
///
/// Fewer change hands for so little that one trader can set the price.
const MIN_TRADED: f64 = 10.0;

/// What a price line is good for
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Evidence {
    Known {
        price: f64,
        /// The usual price of the last week
        typical: f64,
    },
    /// A good price without a week behind it
    TooNew,
    /// Missing, of a variant, or from too few trades
    Poor,
}

/// Judge `line`
///
/// Both games need most of a week of prices. `PoE2`'s feed also reports the
/// volume; `PoE1`'s never does.
pub(super) fn evidence(line: &PriceLine, game: Game) -> Evidence {
    let traded = match (line.traded(), game) {
        (Some(units), _) => units >= MIN_TRADED,
        (None, Game::Poe1) => true,
        (None, Game::Poe2) => false,
    };
    if !traded || line.variant.is_some() {
        return Evidence::Poor;
    }
    line.typical
        .map_or(Evidence::TooNew, |typical| Evidence::Known {
            price: line.value,
            typical,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_needs_a_week_and_in_poe2_some_trade() {
        let line = |volume, typical, variant: Option<&str>| PriceLine {
            category: "Currency".to_owned(),
            name: "Vaal Orb".to_owned(),
            variant: variant.map(str::to_owned),
            value: 2.0,
            change: None,
            volume,
            typical,
        };
        let usual = Some(3.0);
        let (known, poor) = (
            Evidence::Known {
                price: 2.0,
                typical: 3.0,
            },
            Evidence::Poor,
        );
        for (line, poe1, poe2) in [
            (line(Some(20.0), usual, None), known, known),
            (line(Some(19.0), usual, None), poor, poor),
            (line(None, usual, None), known, poor),
            (
                line(Some(20.0), None, None),
                Evidence::TooNew,
                Evidence::TooNew,
            ),
            (line(Some(20.0), usual, Some("40")), poor, poor),
        ] {
            assert_eq!(evidence(&line, Game::Poe1), poe1, "{line:?}");
            assert_eq!(evidence(&line, Game::Poe2), poe2, "{line:?}");
        }
    }
}
