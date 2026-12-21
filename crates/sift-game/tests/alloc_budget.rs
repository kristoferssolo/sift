//! Allocation-budget integration test using `dhat`
//!
//! Kept in a single integration test function so neither `cargo test` nor
//! `cargo nextest` spawns sibling threads that could interfere with the global
//! `dhat::Profiler` state

use std::{fmt, hint::black_box};

use sift_game::{Game, UnknownGame};

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AllocationBudget {
    max_blocks: u64,
    max_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AllocationUsage {
    blocks: u64,
    bytes: u64,
    retained_blocks: usize,
    retained_bytes: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BudgetExceeded {
    label: &'static str,
    budget: AllocationBudget,
    actual: AllocationUsage,
}

impl fmt::Display for BudgetExceeded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: allocated {} blocks / {} bytes (budget: <= {} blocks / <= {} bytes)",
            self.label,
            self.actual.blocks,
            self.actual.bytes,
            self.budget.max_blocks,
            self.budget.max_bytes
        )
    }
}

struct AllocationHarness {
    _profiler: dhat::Profiler,
}

impl AllocationHarness {
    fn start() -> Self {
        Self {
            _profiler: dhat::Profiler::builder().testing().build(),
        }
    }

    #[expect(
        clippy::unused_self,
        reason = "borrowing the harness guarantees the dhat profiler stays active during measurement"
    )]
    fn measure<T>(&self, op: impl FnOnce() -> T) -> (T, AllocationUsage) {
        let before = dhat::HeapStats::get();
        let output = op();
        let after = dhat::HeapStats::get();
        let usage = AllocationUsage {
            blocks: after.total_blocks.saturating_sub(before.total_blocks),
            bytes: after.total_bytes.saturating_sub(before.total_bytes),
            retained_blocks: after.curr_blocks.saturating_sub(before.curr_blocks),
            retained_bytes: after.curr_bytes.saturating_sub(before.curr_bytes),
        };
        (output, usage)
    }

    fn check<T>(
        &self,
        label: &'static str,
        budget: AllocationBudget,
        op: impl FnOnce() -> T,
    ) -> Result<(T, AllocationUsage), BudgetExceeded> {
        let (output, actual) = self.measure(op);
        if actual.blocks > budget.max_blocks || actual.bytes > budget.max_bytes {
            return Err(BudgetExceeded {
                label,
                budget,
                actual,
            });
        }
        Ok((output, actual))
    }

    fn assert_within<T>(
        &self,
        label: &'static str,
        budget: AllocationBudget,
        op: impl FnOnce() -> T,
    ) -> T {
        let (output, actual) = self.measure(op);
        dhat::assert!(
            actual.blocks <= budget.max_blocks && actual.bytes <= budget.max_bytes,
            "{}",
            BudgetExceeded {
                label,
                budget,
                actual,
            }
        );
        output
    }
}

#[test]
fn game_conversion_allocation_budgets() {
    let harness = AllocationHarness::start();

    // Parsing known and unknown game names must perform zero heap allocations
    let parsed = harness.assert_within(
        "Game::from_str",
        AllocationBudget {
            max_blocks: 0,
            max_bytes: 0,
        },
        || {
            let results: [Result<Game, UnknownGame>; 5] = [
                black_box("poe1").parse(),
                black_box("poe2").parse(),
                black_box("Path of Exile").parse(),
                black_box("Path of Exile 2").parse(),
                black_box("poe3").parse(),
            ];
            black_box(results)
        },
    );
    assert_eq!(parsed[0], Ok(Game::Poe1));
    assert_eq!(parsed[1], Ok(Game::Poe2));
    assert_eq!(parsed[2], Ok(Game::Poe1));
    assert_eq!(parsed[3], Ok(Game::Poe2));
    assert_eq!(parsed[4], Err(UnknownGame));

    // Formatting a game name allocates at most one small string buffer
    let formatted_poe1 = harness.assert_within(
        "Game::Poe1::to_string",
        AllocationBudget {
            max_blocks: 1,
            max_bytes: 16,
        },
        || black_box(Game::Poe1).to_string(),
    );
    assert_eq!(formatted_poe1, "Path of Exile");

    let formatted_poe2 = harness.assert_within(
        "Game::Poe2::to_string",
        AllocationBudget {
            max_blocks: 1,
            max_bytes: 16,
        },
        || black_box(Game::Poe2).to_string(),
    );
    assert_eq!(formatted_poe2, "Path of Exile 2");

    // Verify the harness catches both block-count and byte-count budget overruns
    let block_overrun = harness.check(
        "block_overrun_probe",
        AllocationBudget {
            max_blocks: 0,
            max_bytes: 64,
        },
        || {
            let s = black_box(Game::Poe2).to_string();
            black_box(s.len())
        },
    );
    let exceeded = block_overrun.expect_err("allocating a String must exceed a zero-block budget");
    assert!(exceeded.actual.blocks >= 1);
    assert!(exceeded.actual.bytes >= 15);
    assert_eq!(exceeded.actual.retained_blocks, 0);
    assert_eq!(exceeded.actual.retained_bytes, 0);

    let byte_overrun = harness.check(
        "byte_overrun_probe",
        AllocationBudget {
            max_blocks: 4,
            max_bytes: 8,
        },
        || black_box(Game::Poe2).to_string(),
    );
    let exceeded = byte_overrun.expect_err("15-byte String must exceed an 8-byte budget");
    assert!(exceeded.actual.bytes >= 15);
    assert!(exceeded.actual.retained_blocks >= 1);
}
