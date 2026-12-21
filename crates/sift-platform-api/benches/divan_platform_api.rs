//! Local wall-clock benchmarks for `sift-platform-api` geometry types

use std::num::TryFromIntError;

use divan::black_box;
use sift_platform_api::Scale;

fn main() {
    divan::main();
}

#[divan::bench(args = [0, 120, 150, 180, 240])]
fn scale_try_from(units: u32) -> Result<Scale, TryFromIntError> {
    Scale::try_from(black_box(units))
}
