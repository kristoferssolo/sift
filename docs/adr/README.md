# Architecture decision records

Each ADR records one consequential decision: its context, the decision, the consequences and the alternatives rejected. ADRs are immutable once accepted; a later ADR supersedes an earlier one instead of editing it, except for status and link updates.

Statuses: `Proposed` (decided in principle, waiting on a named proof of concept or user input), `Accepted`, `Superseded by NNNN`.

| ADR | Title | Status |
| --- | --- | --- |
| [0001](0001-record-architecture-decisions.md) | Record architecture decisions | Accepted |
| [0002](0002-clean-room-licensing.md) | Clean-room licensing and third-party content | Accepted, amended |
| [0003](0003-ui-toolkit.md) | UI toolkit: iced 0.14 on wgpu, GPU only | Accepted |
| [0004](0004-shell-architecture.md) | Shared UI with per-platform shells | Accepted, Windows host strategy Proposed (gate D1) |
| [0005](0005-workspace-layering.md) | Layered workspace and mechanical enforcement | Accepted |
| [0006](0006-platform-abstraction.md) | Platform abstraction and the XWayland hybrid | Accepted |
| [0007](0007-game-data-and-parsing.md) | Game data pipeline, item parsing and stat matching | Accepted |
| [0008](0008-trade-and-external-services.md) | Trade API and external service policy | Accepted |
| [0009](0009-runtime-and-persistence.md) | Runtime, persistence and settings | Accepted, database access superseded by [0014](0014-sqlx-for-sqlite.md) |
| [0010](0010-plugins.md) | Phased plugin strategy | Accepted |
| [0011](0011-design-system.md) | Design system, tokens and assets | Accepted, amended for the tabbed layout |
| [0012](0012-verification-model.md) | Verification model and live gates | Accepted |
| [0013](0013-performance-budgets.md) | Performance budgets and process lifecycle | Accepted |
| [0014](0014-sqlx-for-sqlite.md) | SQLx for SQLite | Accepted |

New ADRs copy [`template.md`](template.md), take the next number, and are added to this table in the same PR.
