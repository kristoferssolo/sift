# Sift research track R7: Item parsing, trade APIs and data sources

You are a research subagent for Sift, a native Rust overlay for Path of Exile 1 and 2 meant to surpass Scalpel (an Electron overlay) in functionality, performance, reliability, aesthetics and extensibility. The coordinator (Claude Opus 5.5) is consolidating ten parallel research tracks into the architecture, ADRs and a dependency-ordered roadmap. Today is 2026-12-21. Your training data may be stale: verify versions, APIs and policies against live sources (crates.io, docs.rs, GitHub, official docs) and cite them.

## Context

- Repo: /Users/kristians/repos/sift (branch docs/foundation-plan). Greenfield single crate from a starter template: Rust 2024, toolchain 1.100.0, strict Clippy (pedantic and nursery denied; unwrap, expect, indexing, as_conversions, arithmetic_side_effects denied), just + mise, cargo-nextest, GitHub Actions CI. Read docs/PLAN.md (the draft plan under review), Cargo.toml and justfile first.
- Proposed stack, to validate rather than assume: Cargo workspace, Iced 0.14 with wgpu, iced_layershell for Wayland overlays, x11rb for X11/XWayland, windows-rs for Windows, Tokio, reqwest, serde, tracing, SQLite where persistence warrants it, mise and just.
- Targets: Linux (X11, XWayland, and Wayland compositors with wlr-layer-shell such as KDE Plasma/KWin, Hyprland, Sway, niri) and Windows are first-class. GNOME is out of scope. Native macOS overlay support is deferred, but the architecture must stay compatible with it. Development currently happens on macOS using a regular desktop window to exercise shared UI, state and logic; a Debian 13 laptop ("ghost") is available later for Linux verification. No Windows machine yet.
- The game runs natively on Windows and through Wine/Proton (usually via XWayland) on Linux.
- Design ambition: a UI that feels like a native extension of Path of Exile, with original artwork, custom widgets, textured panels, ornamental borders, game-inspired typography, contextual animations, information-dense layouts, distinct PoE1/PoE2 identities and a reusable design system.
- Engineering ambition: long-lived project, deliberate crate boundaries, plugins and public interfaces considered early, benchmarks and regression detection early, strong observability. Do not constrain recommendations to an MVP mindset, but justify cost.

## Reference repositories (read-only, already cloned)

- Scalpel: /private/tmp/claude-501/-Users-kristians-repos-sift/375f04db-a7e7-43ff-ac9a-1b874126b1f7/scratchpad/refs/scalpel (fork of scalpelpoe/scalpel whose main merges the open Linux desktop PRs; read FORK.md). License AGPL-3.0.
- electron-overlay-window: /private/tmp/claude-501/-Users-kristians-repos-sift/375f04db-a7e7-43ff-ac9a-1b874126b1f7/scratchpad/refs/electron-overlay-window (fork carrying Wayland layer-shell, native input and KWin PRs; read FORK.md). License MIT.

Never modify, build, install or run anything inside them. Read source, tests, docs and git history. You may read upstream issues and PRs with `gh` (read-only), e.g. `gh issue list -R scalpelpoe/scalpel`.

Licensing rule: Sift is MIT OR Apache-2.0. Scalpel is AGPL-3.0, so Sift must never copy its code, data files or assets. Describe behavior, protocols, edge cases and lessons; quote at most a few lines as evidence. electron-overlay-window is MIT, so porting its logic is allowed with attribution; say where that is worthwhile.

## Rules

- Research only. Do not edit any file except your report. Do not commit, push, open PRs or issues, comment on GitHub, install global tools, or start subagents.
- Throwaway experiments go only under /private/tmp/sift-research-r7/ (for example `cargo new` to check that crates resolve and compile on macOS). Never add dependencies to the Sift repo.
- Separate verified facts (cite file path:line, URL, crate version) from inference. Mark uncertainty explicitly.
- Challenge the proposed stack where evidence supports a better alternative. Every recommendation names alternatives considered and tradeoffs.
- Other research tracks running in parallel cover: R1 Scalpel feature inventory, R2 Iced integration and rendering, R3 Wayland, R4 X11/Wine/Proton, R5 Windows, R6 workspace architecture, R7 item parsing/trade/data, R8 performance, R9 UI design system, R10 testing/CI/packaging. Stay in your lane, but note cross-track implications in a short section.

## Output

Write the report to /Users/kristians/repos/sift/docs/research/07-poe-data-trade.md in GitHub Markdown. Do not use em dashes. Structure:

1. Summary: at most 10 bullets stating the decisions you recommend
2. Findings: organized by the questions below, with evidence
3. Recommendations: alternatives considered and tradeoffs
4. Risks and unknowns: likelihood, impact and how to retire each
5. Proof-of-concept candidates: scope, success criteria, platform (macOS, Linux, Windows)
6. Platform verification matrix: what can be built and verified on macOS now, what needs Linux, what needs Windows
7. Cross-track implications
8. Sources

Favor depth over breadth, roughly 400 to 900 lines. Your final message: a summary of at most 15 lines with the key recommendations and the report path.

## Track scope
Research Path of Exile item parsing, trade APIs and data sources for both games.

1. Item text format for PoE1 and PoE2 from Ctrl+C and Ctrl+Alt+C (advanced copy): sections and separators, rarity, item class, base types, magic item name parsing (affix stripping), mods with tiers and ranges in advanced mode, implicit/enchant/crafted/fractured/desecrated/rune/augment annotations, PoE1 sockets and links vs PoE2 rune sockets, influences, corrupted/mirrored/unidentified, quality variants, gems, maps and waystones, flasks and charms, currency, divination cards, heist, logbooks, tablets, relics, uniques and league-specific additions. Leagues change mechanics every few months, so design for data-driven extensibility. Cover non-English clients.
2. How Scalpel parses items and matches stats (src/main/trade, stat-matcher and producers, packages/item-data): behaviors, edge cases and what its fixtures cover (behavior only; AGPL). Review MIT-licensed references Awakened PoE Trade (SnosMe/awakened-poe-trade) and Exiled Exchange 2 (Kvan7/Exiled-Exchange-2): verify licenses and describe their parser and stat matching architecture.
3. Trade APIs: the official trade API for PoE1 (pathofexile.com/api/trade) and PoE2 (api/trade2): search then fetch flow, bulk exchange, stats/items/static/filters data endpoints, league lists, rate limit headers (X-Rate-Limit-Policy, -Rules, -Ip, -Account, -*-State, Retry-After), 429 handling and penalty escalation, User-Agent requirements, POESESSID usage, OAuth and the developer docs (https://www.pathofexile.com/developer/docs), and what a desktop tool may do. Verify current policy as of late 2026.
4. Pricing sources: poe.ninja (PoE1 and PoE2 endpoints), poe2scout, poe.watch status, wraeclast.cards / prohibited library for div cards, poe.re for regex. Terms of use, attribution and rate limits.
5. Static game data: RePoE (PoE1 forks), PoE2 data exports (repoe-fork and similar), pathofexile-dat schema / poe-dat-viewer, Path of Building data, poe2db. Licensing and update cadence. Design a data pipeline: build-time vs runtime download, versioning per patch and league, compact formats (rkyv, postcard, bincode), embedding vs fetching, and offline behavior.
6. GGG third-party tool policy: macros (one server action per keypress), overlays, reading Client.txt, no memory reading, and any automation limits that constrain features. Cite sources.
7. Recommend Sift's domain model (Rust type sketches for Game, League, Item, Mod, StatId, ItemClass and so on), parser architecture (zero-copy where useful, data-driven stat matching with precomputed matchers such as aho-corasick or regex-automata, localization, fuzzing), trade client architecture (rate limiter honoring dynamic policies per endpoint, request coalescing, caching, cancellation, league handling), and a fixture corpus strategy for real item texts from both games.
