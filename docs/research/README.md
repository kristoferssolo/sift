# Research

Ten parallel research tracks ran on 2026-12-21 to validate Sift's technology stack and plan. Each report follows the same structure: summary, findings with evidence, recommendations with alternatives, risks, proof-of-concept candidates, a platform verification matrix, cross-track implications and sources. The briefs each track received are in [`briefs/`](briefs/).

The consolidated outcome is in [`../ARCHITECTURE.md`](../ARCHITECTURE.md), the ADRs in [`../adr/`](../adr/) and the plan in [`../ROADMAP.md`](../ROADMAP.md). Where a report and an ADR disagree, the ADR wins; the reconciliation notes below say why.

| Report | Topic | Model |
| --- | --- | --- |
| [00](00-ghost-environment.md) | ghost Linux environment probe | Claude Opus 5.5 |
| [01](01-scalpel-inventory.md) | Scalpel feature inventory and domain architecture | Claude Opus 5.5 |
| [02](02-iced-integration.md) | Native Iced integration and custom rendering | Claude Opus 5.5 |
| [03](03-wayland-layer-shell.md) | Wayland compositor support and layer-shell | Claude Opus 5.5 |
| [04](04-x11-wine-proton.md) | X11, XWayland, Wine and Proton | Claude Opus 5.5 |
| [05](05-windows-overlay.md) | Native Windows overlay integration | Claude Opus 5.5 |
| [06](06-workspace-architecture.md) | Cross-platform Rust workspace architecture | Claude Opus 5.5 |
| [07](07-poe-data-trade.md) | Item parsing, trade APIs and data sources | Claude Opus 5.5 |
| [08](08-performance.md) | Performance architecture and benchmarking | Gemini Neon |
| [09](09-ui-design-system.md) | UI architecture, theming and custom widgets | Claude Opus 5.5 |
| [10](10-testing-ci-packaging.md) | Testing, CI, packaging and developer infrastructure | Claude Opus 5.5 |

## Reconciliation notes

- **Wayland shell crate.** R3 and R6 assume `iced_layershell` 0.19.1. R2 and R10 found it superseded by `iced_exwlshell` 0.21.4 from the same project, and R10 showed 0.19.1 fails to compile on a fresh resolve. Sift uses `iced_exwlshell` ([ADR 0004](../adr/0004-shell-architecture.md)). R3's layer-shell design otherwise carries over.
- **Shell crates.** R6 proposes one `sift-shell` crate; R2 proposes per-backend shell crates. Sift uses `sift-shell` (trait, specs, selection) plus `sift-shell-winit` and `sift-shell-wayland`, so the exwlshell pin is isolated ([ADR 0004](../adr/0004-shell-architecture.md)).
- **Overlay commands.** R6's imperative `OverlayCommand` and R2's declarative `SurfaceSpec` are merged: the core publishes surface specs, and shells diff and apply them.
- **Advanced copy probe.** R1 lists Scalpel's automatic second copy as a mechanism to port; R7 shows it conflicts with GGG's one-action-per-key-press rule. It is not ported ([ADR 0008](../adr/0008-trade-and-external-services.md)).
- **Trade login.** R1 recommends a pasted session id for Gate 2; the user chose to follow Scalpel, which offers an optional login. The mechanism is decided in the trade login task.
- **Layering rule.** R6 states "strictly lower layers" while its own dependency graph has same-layer edges (`sift-stats` → `sift-item`, `sift-ui` → `sift-widgets`, `sift-app` → shells). Sift allows lower-layer edges plus an explicit list of intra-layer edges ([ADR 0005](../adr/0005-workspace-layering.md)).
- **Dependency confinement.** R6 verified cargo-deny `wrappers` in a small test workspace. In the real graph, upstream crates are direct parents of OS crates (winit and arboard of `x11rb`, wgpu-hal of `windows`, winit and smithay-client-toolkit of `wayland-client`), so `xtask layers` confines OS and toolkit crates within the workspace and wrappers cover only heavy crates with few, known direct parents, listing every parent ([ADR 0005](../adr/0005-workspace-layering.md)).
- **Rate limits.** R7 notes that endpoints sharing an `X-Rate-Limit-Policy` share limits; the limiter keys state by policy and rule, not by endpoint ([ADR 0008](../adr/0008-trade-and-external-services.md)).
- **Overlay lifecycle.** R8 distinguishes hiding (resources kept, under one frame to reopen) from destroying (device dropped, an estimated 50 to 250 ms to recreate on Linux and Windows). Sift hides while the game runs and destroys only after it exits ([ADR 0013](../adr/0013-performance-budgets.md)).
- **x11rb version.** R6 lists x11rb without a version; R4 recommends 0.13.2 because winit 0.30, arboard and iced's clipboard pin 0.13.
- **Draft plan.** Reports cite `docs/PLAN.md`, the draft plan this foundation replaced. It is in Git history at commit `5ec1e9b`.
- **Reference snapshots.** Scalpel paths cite the fork at `7226e48`; upstream had moved 41 commits ahead during research. Reference clones lived in a session scratch directory, so paths under `/private/tmp` are historical.
