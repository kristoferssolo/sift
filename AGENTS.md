# Sift agent instructions

These instructions apply to every agent working in this repository, in addition to the user's global instructions. Where they conflict, the user's global instructions win, except for the delegated permissions a coordinator grants explicitly in a task brief.

## Read first

1. `README.md`
2. `docs/ARCHITECTURE.md` for crate boundaries, platform model and conventions
3. `docs/ROADMAP.md` for task IDs, dependencies, status and acceptance criteria
4. The ADRs in `docs/adr/` that your task touches
5. The research report for your area in `docs/research/` when you need evidence or detail

## Roles and permissions

- The coordinator thread owns architecture, the roadmap, the workspace manifest (`Cargo.toml` root sections), `Cargo.lock` reconciliation, `deny.toml`, CI workflows and the ADR index. Feature threads may add `[workspace.dependencies]` entries and new member crates that their task names; report every new dependency in the PR description.
- A feature thread works only on its roadmap task, on its own branch in its own worktree. It does not start sibling tasks. Blockers and scope questions go back to the coordinator.
- Permissions come from the task brief. Without an explicit grant, work in Guided mode as the global instructions describe. A brief that grants Full Stop or Full Send applies only to that task's PR.
- Never publish releases, crates, packages or container images. Never change repository visibility or settings. Never rewrite shared history or force-push `main`.
- Reference repositories (Scalpel, electron-overlay-window and any other upstream) are read-only. Never push, comment, open issues or PRs on them.

## Licensing (clean room)

Sift is `MIT OR Apache-2.0`. See [ADR 0002](docs/adr/0002-clean-room-licensing.md).

- **Scalpel is AGPL-3.0.** Never copy its code, data files, fixtures, assets or prose. Read it only to learn behavior and edge cases, then implement from protocol documentation, official docs or first principles.
- **electron-overlay-window is MIT.** Porting its logic is allowed; credit it in a header comment of the ported module and in `THIRD-PARTY-NOTICES.md`.
- **Awakened PoE Trade and Exiled Exchange 2 are MIT.** Same rule as above.
- **No GPL, AGPL or LGPL dependencies.** `cargo deny check licenses` enforces this. Notable traps: the `hyprland` and `niri-ipc` crates (GPL-3.0) and `dssim-core` (AGPL).
- **No Grinding Gear Games assets, fonts or logos in the repository or binaries.** Item icons may be fetched at runtime from GGG's CDN and cached locally, as Scalpel does. Fontin may not be bundled.
- Record every third-party data source in `docs/DATA-SOURCES.md` before using it.

## Engineering rules

- Follow `docs/ARCHITECTURE.md` layering. `cargo xtask layers` and `cargo deny check bans` enforce it; do not weaken either to make a change pass.
- Native handles (HWND, X11 ids, Wayland objects, raw window handles) never appear outside `sift-shell*` and `sift-platform*` crates.
- Domain crates are pure and synchronous: no Tokio, network, storage, UI or OS crates.
- Every parse, match and query takes an explicit `Game` (PoE1 or PoE2) context. No process-global game state.
- One server-side action per user key press (GGG policy). The copy flow sends one copy keystroke per hotkey press; never chain an automatic second copy.
- Strict Clippy (pedantic and nursery) is denied workspace-wide. Fix the code instead of adding `allow`; any `allow` needs a comment with the specific reason.
- Follow the `idiomatic-rust` skill. Keep files under 500 lines, unit tests in a `tests` submodule, integration tests in the crate's `tests/`.
- Macros are welcome where they remove real repetition. Prefer declarative `macro_rules!` when it is enough. Procedural macros (function-like, derive or attribute) live in a dedicated `proc-macro = true` crate built on `unsynn`, `quote` and `proc-macro2`; never `syn`. `cargo xtask layers` enforces this through the per-crate `external` allowlists.
- Dependency requirements in Cargo.toml use major.minor ("0.minor" for 0.x crates), never a patch version or an = pin; Cargo.lock pins exact versions. New and bumped dependencies take their latest release; an older version needs a comment on its line with the reason.
- Performance-sensitive code follows the budgets in `docs/ARCHITECTURE.md`; claims of improvement need measurements.

## UI work

- Non-trivial UI, layout or copy changes start as distinct static HTML mocks that use the generated design tokens. Until the token pipeline (D2) lands, the D1 direction mocks use provisional token sheets instead ([ADR 0011](docs/adr/0011-design-system.md)). The user selects a mock before any iced code is written. Store approved mocks under `docs/design/mocks/` and reference them from the PR.
- Original artwork only. Follow the design system in `docs/ARCHITECTURE.md` and [ADR 0011](docs/adr/0011-design-system.md).

## Checks

- Prefer `just` recipes; inspect a recipe before running it. Run focused tests for the change, and `just check` before every commit you are authorized to make.
- Use `cargo nextest run` for tests. Never use `cargo run` or a dev server as a substitute for checks.
- Linux-only code is verified by the Linux CI jobs and Windows-only code by the Windows CI jobs (MSVC). There is no local cross-target Clippy.

## Commits and PRs

- Atomic Conventional Commits; descriptive branch names (`feat/…`, `fix/…`, `docs/…`, `ci/…`, `refactor/…`, `perf/…`, `test/…`, `chore/…`).
- No agent or model attribution in commits or PR descriptions (no `Co-Authored-By`, no generated-by footers).
- One logical scope per PR. Substantial work gets an independent review through the `sol-loop` steps before it is considered done. The reviewer is a fresh Claude Opus 5.6 delegate at high effort that did not write the change. Codex is not used for reviews.
- Use the `file-pr` skill to open PRs and `babysit-pr` for CI and review follow-up.
- Feature PRs are squash-merged. The PR title is a Conventional Commit and becomes the commit subject on `main`, and the branch's commit subjects become its body. Rebase merges are kept for coordinator PRs whose commits each stand alone. `main` is protected by a ruleset (PR, linear history, squash or rebase merges, required checks, resolved threads, no bypass). Rebase your own branch and push with `--force-with-lease` to keep up with `main`.
- Update `docs/ROADMAP.md` status for your task in the PR that completes it.

## Platform verification

See [ADR 0012](docs/adr/0012-verification-model.md).

- macOS: the shared UI, state and domain logic run in a regular desktop window. No overlay behavior is verified on macOS.
- Linux automated: rootless Podman containers on ghost or in CI (headless Sway, Xvfb, lavapipe). User `t3code` on ghost has no GPU, input devices or display.
- Linux live: ghost's physical seat, operated manually by the user. Agents prepare a build, a checklist and an evidence template; they cannot drive that session.
- Windows: GitHub Actions Windows runners and a fake game window only, until hardware is available. Windows live gates stay pending.
- A headless or container run never passes a live gate.
