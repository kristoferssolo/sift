//! Linux Valgrind instruction-count benchmarks for `sift-platform`

#![cfg_attr(
    target_os = "linux",
    expect(
        clippy::significant_drop_tightening,
        reason = "gungraun #[library_benchmark] macro expansion holds an internal __lock temporary"
    )
)]

#[cfg(target_os = "linux")]
use std::{hint::black_box, num::NonZeroU32};

#[cfg(target_os = "linux")]
use gungraun::prelude::*;
#[cfg(target_os = "linux")]
use sift_platform::coords::to_physical;
#[cfg(target_os = "linux")]
use sift_platform_api::{LogicalRect, PhysicalRect, Scale};

#[cfg(target_os = "linux")]
const fn scale(units: u32) -> Scale {
    match NonZeroU32::new(units) {
        Some(value) => Scale(value),
        None => Scale(NonZeroU32::MIN),
    }
}

#[cfg(target_os = "linux")]
#[library_benchmark]
#[benches::scales(120, 150, 180, 240)]
fn logical_to_physical_standard(scale_units: u32) -> Option<PhysicalRect> {
    let rect = LogicalRect {
        x: 240,
        y: 120,
        width: 1920,
        height: 1080,
    };
    to_physical(black_box(rect), black_box(scale(scale_units)))
}

#[cfg(target_os = "linux")]
#[library_benchmark]
#[benches::scales(120, 150, 180, 240)]
fn logical_to_physical_negative_origin(scale_units: u32) -> Option<PhysicalRect> {
    let rect = LogicalRect {
        x: -1920,
        y: -120,
        width: 2560,
        height: 1440,
    };
    to_physical(black_box(rect), black_box(scale(scale_units)))
}

#[cfg(target_os = "linux")]
#[library_benchmark]
fn logical_to_physical_overflow() -> Option<PhysicalRect> {
    let rect = LogicalRect {
        x: i32::MIN,
        y: 0,
        width: u32::MAX,
        height: 1080,
    };
    to_physical(black_box(rect), black_box(scale(180)))
}

#[cfg(target_os = "linux")]
library_benchmark_group!(
    name = platform_geometry,
    benchmarks = [
        logical_to_physical_standard,
        logical_to_physical_negative_origin,
        logical_to_physical_overflow
    ]
);

#[cfg(target_os = "linux")]
main!(library_benchmark_groups = platform_geometry);

#[cfg(not(target_os = "linux"))]
fn main() {}
