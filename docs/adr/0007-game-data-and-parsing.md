# 0007. Game data pipeline, item parsing and stat matching

- Status: Accepted
- Date: 2026-12-21
- Deciders: coordinator

## Context

Price-check accuracy accounts for about 120 of Scalpel's 559 upstream issues; Scalpel fuzzy-matches English clipboard text against the live `/data/stats` endpoint at runtime and patches misses by hand. APT and EE2 (MIT) build stat indexes offline. Evidence: [R1](../research/01-scalpel-inventory.md), [R7](../research/07-poe-data-trade.md), [R8](../research/08-performance.md).

## Decision

1. **`sift-data` builds versioned game data bundles** per game and patch from repoe-fork exports joined with trade stat ids: postcard encoded, zstd compressed, with an English baseline embedded in the binary and signed updates delivered later from release assets. Sift never reads game files on user machines. bincode is rejected (unmaintained, RUSTSEC-2025-0141); rkyv only if profiling shows a need.
2. **The parser splits on section separators and runs small ordered section parsers**, each consuming at most one section, with labels from per-language data. Unknown sections are kept and reported, never fatal. Every parse takes an explicit `Game` and language.
3. **Stat matching normalizes numbers to `#` and uses a hash lookup** (measured about 0.2 to 0.25 µs per line against 12k stats, versus about 170 µs for a linear regex scan), with an Aho-Corasick prefilter for option stats and an explicit disambiguation step for the roughly 96 PoE2 and 650 PoE1 ambiguous keys.
4. **Hybrid freshness:** the runtime still fetches `/data/stats` to detect new ids after a patch and falls back gracefully.
5. **English first**, with a staged path to other client languages as data allows (repoe-fork's PoE2 stat descriptions are English only today).
6. **Fixtures:** self-captured item texts for both games plus EE2's MIT fixtures with attribution; snapshot tests, round-trip property tests and fuzzing.
7. **Filter documents are lossless concrete syntax trees** (comments, whitespace, encoding, unknown directives, rule order preserved) with atomic saves and a persisted undo journal. A read-only filter verdict joins the core loop before Gate 2.

## Consequences

- Sift owns a data pipeline from the start, with a CI job that diffs trade stats to catch patches.
- Patch days need a data release; the runtime fallback limits damage until then.

## Alternatives considered

- Runtime-only matching against `/data/stats` (Scalpel): always current, English-only, accuracy debt.
- Regex-per-stat matching: orders of magnitude slower and fragile with shared prefixes.

## References

- R7 summary and recommendations, R8 experiment 2, R1 recommendations R3 and R7
