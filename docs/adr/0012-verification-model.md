# 0012. Verification model and live gates

- Status: Accepted
- Date: 2026-12-21
- Deciders: user (machines), coordinator

## Context

Development happens on macOS. Overlay behavior can only be proven over a live game on a real display. The G0 probe found ghost (Debian 13 laptop, AMD Renoir) headless for user `t3code`: no display session, no GPU or input device access, no sudo, no Steam, Proton or Wine; rootless Podman 5.4.2 and lavapipe are available. No Windows machine is available. Evidence: [G0](../research/00-ghost-environment.md), [R10](../research/10-testing-ci-packaging.md), [R3](../research/03-wayland-layer-shell.md), [R4](../research/04-x11-wine-proton.md), [R5](../research/05-windows-overlay.md).

## Decision

| Level | Where | What it can prove |
| --- | --- | --- |
| macOS dev | The Mac, regular-window backend | Shared UI, state, domain logic, design system, replayed platform events |
| Cross-target lint | The Mac (`cargo clippy --target`) and CI | Windows and Linux cfg code compiles and passes Clippy |
| CI | GitHub Actions Linux and Windows runners; macOS on main and weekly while the repo is private | Tests, goldens, Windows hooks against a fake game window |
| Linux automated | Rootless Podman on ghost and in CI: headless Sway, Xvfb with a window manager, lavapipe | Layer surfaces, input regions, scaling, IPC trackers, X11 shapes, clipboard, XTest |
| Linux live | ghost's physical seat under user `kristofers`, operated manually by the user | Everything involving Wine/Proton, real compositors, the GPU and the game |
| Windows live | Pending hardware | Transparency, focus, click-through and copy timing with the game; tracked as an open gate |

- Agents prepare each live gate as a build, a checklist and an evidence template; the user runs it and returns a `sift diagnose` bundle and the filled template. A container or headless run never passes a live gate.
- Every gate records OS, compositor or window manager and version, display mode, GPU, scale factors, idle CPU and GPU, Wine or Proton version, and failures. Untested combinations stay marked pending.

## Consequences

- Windows overlay work can merge on CI evidence, but Windows live parity is not claimed until a Windows gate passes.
- The live seat needs a layer-shell compositor (KDE Plasma first), Steam with Proton, PoE1 and PoE2, installed by the user before Gate 1.

## Alternatives considered

- A self-hosted runner on ghost: no GPU or input access, so no gain over hosted runners, and unsafe for a public repo.
- Granting `t3code` GPU and input groups: possible later if automated GPU tests on real hardware become valuable; needs the user.

## References

- G0 probe report, R10 sections 2.8, 2.9 and 3.2
