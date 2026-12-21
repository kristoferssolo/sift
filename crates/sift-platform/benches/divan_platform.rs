//! Local wall-clock benchmarks for `sift-platform` geometry conversions

use std::num::NonZeroU32;

use divan::black_box;
use sift_platform::coords::to_physical;
use sift_platform_api::{LogicalRect, PhysicalRect, Scale};

fn main() {
    divan::main();
}

const fn scale(units: u32) -> Scale {
    match NonZeroU32::new(units) {
        Some(value) => Scale(value),
        None => Scale(NonZeroU32::MIN),
    }
}

#[divan::bench(args = [120, 150, 180, 240])]
fn logical_to_physical_standard(scale_units: u32) -> Option<PhysicalRect> {
    let rect = LogicalRect {
        x: 240,
        y: 120,
        width: 1920,
        height: 1080,
    };
    to_physical(black_box(rect), black_box(scale(scale_units)))
}

#[divan::bench(args = [120, 150, 180, 240])]
fn logical_to_physical_negative_origin(scale_units: u32) -> Option<PhysicalRect> {
    let rect = LogicalRect {
        x: -1920,
        y: -120,
        width: 2560,
        height: 1440,
    };
    to_physical(black_box(rect), black_box(scale(scale_units)))
}

#[divan::bench]
fn logical_to_physical_overflow() -> Option<PhysicalRect> {
    let rect = LogicalRect {
        x: i32::MIN,
        y: 0,
        width: u32::MAX,
        height: 1080,
    };
    to_physical(black_box(rect), black_box(scale(180)))
}
