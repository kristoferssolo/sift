//! Linux Valgrind instruction-count benchmarks for `sift-platform-api`

#![cfg_attr(
    target_os = "linux",
    expect(
        clippy::significant_drop_tightening,
        reason = "gungraun #[library_benchmark] macro expansion holds an internal __lock temporary"
    )
)]

#[cfg(target_os = "linux")]
use std::{hint::black_box, num::TryFromIntError};

#[cfg(target_os = "linux")]
use gungraun::prelude::*;
#[cfg(target_os = "linux")]
use sift_platform_api::Scale;

#[cfg(target_os = "linux")]
#[library_benchmark]
#[benches::scales(0, 120, 150, 180, 240)]
fn scale_try_from(units: u32) -> Result<Scale, TryFromIntError> {
    Scale::try_from(black_box(units))
}

#[cfg(target_os = "linux")]
library_benchmark_group!(name = platform_api_geometry, benchmarks = [scale_try_from]);

#[cfg(target_os = "linux")]
main!(library_benchmark_groups = platform_api_geometry);

#[cfg(not(target_os = "linux"))]
fn main() {}
