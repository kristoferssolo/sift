//! Property tests for coordinate conversions: covering, bounded growth and
//! round trips at integer and fractional scales across offset outputs
#![cfg(test)]

use proptest::prelude::*;
use sift_platform::coords::{OutputLayout, output_for_logical, to_logical, to_physical};
use sift_platform_api::{LogicalRect, Output, OutputId, PhysicalRect, Scale};

/// Common desktop scales: 100%, 125%, 150%, 175%, 200%, 250% and 300%
const COMMON: [u32; 7] = [120, 150, 180, 210, 240, 300, 360];

fn scale(units: u32) -> Scale {
    Scale::try_from(units).unwrap()
}

fn units() -> impl Strategy<Value = u32> {
    prop_oneof![
        proptest::sample::select(&COMMON[..]),
        Scale::DENOMINATOR..=480_u32
    ]
}

fn logical_rect() -> impl Strategy<Value = LogicalRect> {
    (
        -100_000..100_000_i32,
        -100_000..100_000_i32,
        0..20_000_u32,
        0..20_000_u32,
    )
        .prop_map(|(x, y, width, height)| LogicalRect {
            x,
            y,
            width,
            height,
        })
}

fn physical_rect() -> impl Strategy<Value = PhysicalRect> {
    logical_rect().prop_map(|r| PhysicalRect {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
    })
}

/// Start and end of a span, widened so edges never overflow
fn edges(start: i32, len: u32) -> (i128, i128) {
    let start = i128::from(start);
    (start, start.checked_add(i128::from(len)).unwrap())
}

/// Whether `outer` covers `inner` once both are measured in 120ths of an
/// outer pixel; `inner_units` is how many 120ths one inner pixel spans
///
/// An empty span covers an empty span: emptiness is kept, not covered.
fn covers(outer: (i32, u32), inner: (i32, u32), inner_units: u32) -> bool {
    if inner.1 == 0 {
        return outer.1 == 0;
    }
    let (outer_start, outer_end) = edges(outer.0, outer.1);
    let (inner_start, inner_end) = edges(inner.0, inner.1);
    let den = i128::from(Scale::DENOMINATOR);
    let num = i128::from(inner_units);
    outer_start.checked_mul(den).unwrap() <= inner_start.checked_mul(num).unwrap()
        && outer_end.checked_mul(den).unwrap() >= inner_end.checked_mul(num).unwrap()
}

/// The largest distance either edge moved
fn growth(after: (i32, u32), before: (i32, u32)) -> u128 {
    let (after_start, after_end) = edges(after.0, after.1);
    let (before_start, before_end) = edges(before.0, before.1);
    before_start
        .abs_diff(after_start)
        .max(after_end.abs_diff(before_end))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn logical_to_physical_covers_the_exact_image(rect in logical_rect(), units in units()) {
        let physical = to_physical(rect, scale(units)).unwrap();
        prop_assert!(covers((physical.x, physical.width), (rect.x, rect.width), units));
        prop_assert!(covers((physical.y, physical.height), (rect.y, rect.height), units));
    }

    #[test]
    fn a_logical_round_trip_grows_each_edge_by_at_most_one_pixel(
        rect in logical_rect(),
        units in units(),
    ) {
        let back = to_logical(to_physical(rect, scale(units)).unwrap(), scale(units)).unwrap();
        let unit = Scale::DENOMINATOR;
        prop_assert!(covers((back.x, back.width), (rect.x, rect.width), unit));
        prop_assert!(covers((back.y, back.height), (rect.y, rect.height), unit));
        prop_assert!(growth((back.x, back.width), (rect.x, rect.width)) <= 1);
        prop_assert!(growth((back.y, back.height), (rect.y, rect.height)) <= 1);
    }

    #[test]
    fn a_physical_round_trip_grows_each_edge_by_at_most_one_scaled_pixel(
        rect in physical_rect(),
        units in units(),
    ) {
        let back = to_physical(to_logical(rect, scale(units)).unwrap(), scale(units)).unwrap();
        let limit = u128::from(units.div_ceil(Scale::DENOMINATOR));
        let unit = Scale::DENOMINATOR;
        prop_assert!(covers((back.x, back.width), (rect.x, rect.width), unit));
        prop_assert!(covers((back.y, back.height), (rect.y, rect.height), unit));
        prop_assert!(growth((back.x, back.width), (rect.x, rect.width)) <= limit);
        prop_assert!(growth((back.y, back.height), (rect.y, rect.height)) <= limit);
    }

    #[test]
    fn integer_scales_round_trip_exactly(rect in logical_rect(), factor in 1_u32..=4) {
        let units = Scale::DENOMINATOR.checked_mul(factor).unwrap();
        let physical = to_physical(rect, scale(units)).unwrap();
        prop_assert_eq!(to_logical(physical, scale(units)), Some(rect));
    }

    #[test]
    fn rects_on_eighth_pixel_grids_round_trip_exactly_at_125_and_150_percent(
        rect in logical_rect(),
        units in proptest::sample::select(&[150_u32, 180][..]),
    ) {
        // 4 logical pixels are 5 physical at 125% and 6 at 150%
        let grid = |n: i32| n.checked_sub(n.rem_euclid(4)).unwrap();
        let aligned = LogicalRect {
            x: grid(rect.x),
            y: grid(rect.y),
            width: rect.width.checked_next_multiple_of(4).unwrap(),
            height: rect.height.checked_next_multiple_of(4).unwrap(),
        };
        let physical = to_physical(aligned, scale(units)).unwrap();
        prop_assert_eq!(to_logical(physical, scale(units)), Some(aligned));
    }

    #[test]
    fn conversions_never_panic(
        x in any::<i32>(),
        y in any::<i32>(),
        width in any::<u32>(),
        height in any::<u32>(),
        units in 1_u32..=u32::MAX,
    ) {
        let logical = LogicalRect { x, y, width, height };
        let physical = PhysicalRect { x, y, width, height };
        let _ = to_physical(logical, scale(units));
        let _ = to_logical(physical, scale(units));
    }

    #[test]
    fn scales_are_recovered_from_mode_widths(units in units(), width in 640_u32..8_000) {
        let logical = LogicalRect { x: 0, y: 0, width, height: width };
        let layout = OutputLayout::from_logical(OutputId(1), logical, scale(units)).unwrap();
        let output = Output {
            id: OutputId(1),
            logical: layout.logical(),
            physical: layout.physical(),
        };
        prop_assert_eq!(OutputLayout::new(output).as_ref().map(OutputLayout::scale), Some(scale(units)));
    }

    #[test]
    fn rects_on_an_offset_output_round_trip_through_that_output(
        units in units(),
        offset in (0..400_i32, 0..400_i32),
        local in (0..2_000_i32, 0..1_000_i32, 1..600_u32, 1..400_u32),
    ) {
        let desk = desk(units, offset);
        let second = &desk[1];
        let origin = second.logical();
        let game = LogicalRect {
            x: origin.x.checked_add(local.0).unwrap(),
            y: origin.y.checked_add(local.1).unwrap(),
            width: local.2,
            height: local.3,
        };
        prop_assert_eq!(output_for_logical(&desk, game).map(OutputLayout::id), Some(OutputId(2)));
        let physical = second.to_physical(game).unwrap();
        // The physical rect sits inside the second output's physical span
        prop_assert!(physical.x >= second.physical().x);
        prop_assert!(physical.y >= second.physical().y);
        let back = second.to_logical(physical).unwrap();
        let unit = Scale::DENOMINATOR;
        prop_assert!(covers((back.x, back.width), (game.x, game.width), unit));
        prop_assert!(covers((back.y, back.height), (game.y, game.height), unit));
        prop_assert!(growth((back.x, back.width), (game.x, game.width)) <= 1);
        prop_assert!(growth((back.y, back.height), (game.y, game.height)) <= 1);
    }
}

/// A 1080p output at 100%, and a 4K-class output at `units` to its right,
/// offset vertically, whose physical origin follows the physical width of
/// the first, as on Windows
fn desk(units: u32, offset: (i32, i32)) -> Vec<OutputLayout> {
    let first = OutputLayout::from_logical(
        OutputId(1),
        LogicalRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        },
        Scale::IDENTITY,
    )
    .unwrap();
    let logical = LogicalRect {
        x: offset.0.checked_add(1920).unwrap(),
        y: offset.1,
        width: 2560,
        height: 1440,
    };
    let size = to_physical(logical, scale(units)).unwrap();
    let second = OutputLayout::new(Output {
        id: OutputId(2),
        logical,
        physical: PhysicalRect {
            x: offset.0.checked_add(1920).unwrap(),
            y: offset.1,
            width: size.width,
            height: size.height,
        },
    })
    .unwrap();
    vec![first, second]
}

#[test]
fn the_documented_fractional_examples_hold() {
    // 125%: a 1536x864 logical output is a 1920x1080 panel
    let at_125 = LogicalRect {
        x: 0,
        y: 0,
        width: 1536,
        height: 864,
    };
    assert_eq!(
        to_physical(at_125, scale(150)),
        Some(PhysicalRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080
        })
    );
    // 150%: one logical pixel at an odd origin covers two physical pixels
    let pixel = LogicalRect {
        x: 1,
        y: 1,
        width: 1,
        height: 1,
    };
    assert_eq!(
        to_physical(pixel, scale(180)),
        Some(PhysicalRect {
            x: 1,
            y: 1,
            width: 2,
            height: 2
        })
    );
    // An empty rect stays empty, at aligned and unaligned origins
    for (origin, physical) in [(2, 3), (1, 1)] {
        let empty = LogicalRect {
            x: origin,
            y: origin,
            width: 0,
            height: 0,
        };
        assert_eq!(
            to_physical(empty, scale(180)),
            Some(PhysicalRect {
                x: physical,
                y: physical,
                width: 0,
                height: 0
            })
        );
        let back = PhysicalRect {
            x: origin,
            y: origin,
            width: 0,
            height: 0,
        };
        assert_eq!(
            to_logical(back, scale(180)).map(|r| (r.width, r.height)),
            Some((0, 0))
        );
    }
}
