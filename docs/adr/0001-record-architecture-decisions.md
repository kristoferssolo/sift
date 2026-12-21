# 0001. Record architecture decisions

- Status: Accepted
- Date: 2026-12-21
- Deciders: coordinator

## Context

Sift is developed by many parallel agent threads over a long period. Each thread starts cold and must recover the reasons behind earlier choices from the repository alone.

## Decision

Record every consequential architectural or product-technical decision as an ADR in `docs/adr/`, using `template.md`. Research evidence lives in `docs/research/`; ADRs cite it rather than repeating it. `docs/ARCHITECTURE.md` describes the current system and links to the ADRs that shaped it. `docs/ROADMAP.md` tracks work and links to the ADRs each task depends on.

A decision is consequential when reversing it would touch more than one crate, change a public interface, add or remove a major dependency, change licensing or policy exposure, or change what the user experiences.

## Consequences

- Threads read the ADR index before changing architecture.
- A PR that contradicts an accepted ADR must add a superseding ADR, reviewed by the coordinator.

## Alternatives considered

- Decisions only in PR descriptions: not discoverable from a checkout.
- One large design document: hard to review and to supersede in parts.
