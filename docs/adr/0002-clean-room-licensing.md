# 0002. Clean-room licensing and third-party content

- Status: Accepted, amended 2026-12-22 (relicensing history corrected; what Sift may follow from Scalpel stated)
- Date: 2026-12-21
- Deciders: coordinator, user

## Context

Sift is licensed `MIT OR Apache-2.0`. Its main behavioral reference, Scalpel, is AGPL-3.0. Its maintainer proposed moving it to MIT in scalpelpoe/scalpel#641, then closed the issue with "Sticking with agpl for now", so it remains AGPL-3.0. Other references have mixed licenses, and Path of Exile content belongs to Grinding Gear Games (GGG). Evidence: [R1](../research/01-scalpel-inventory.md), [R3](../research/03-wayland-layer-shell.md), [R7](../research/07-poe-data-trade.md), [R9](../research/09-ui-design-system.md), [R10](../research/10-testing-ci-packaging.md).

## Decision

1. **Scalpel (AGPL-3.0) is a reference, not a source.** Sift may follow its features, flow and general layout. It uses no Scalpel code, styles, data files, fixtures, generated tables, assets or text unless the copyright holders give written permission. Agents may read it to learn behavior, protocols and edge cases, then implement independently from official documentation or first principles.
2. **MIT references may be ported with attribution:** electron-overlay-window, Awakened PoE Trade (APT) and Exiled Exchange 2 (EE2). A ported module names its source in a header comment, and `THIRD-PARTY-NOTICES.md` lists it.
3. **Dependencies must be permissively licensed.** `deny.toml` allows MIT, Apache-2.0, BSD-2/3-Clause, ISC, Zlib, Unicode-3.0, MPL-2.0 (file-level copyleft, reviewed case by case) and a short reviewed list; GPL, AGPL and LGPL are denied. Known traps: `hyprland` and `niri-ipc` (GPL-3.0-or-later), `dssim-core` (AGPL). Sift writes its own small compositor IPC clients instead.
4. **No GGG assets, fonts or logos in the repository or in shipped binaries.** Item, map and card art is fetched at runtime from GGG's image CDN (`web.poecdn.com`), cached locally and never bundled, as Scalpel does. The UI credits GGG.
5. **Fonts are open-licensed (OFL or similar).** Fontin and Fontin SmallCaps forbid redistribution without permission and are not bundled; a user may point Sift at a local copy.
6. **Every third-party data source is registered in `docs/DATA-SOURCES.md`** with license, attribution, rate limits and User-Agent requirements before use. poe.re regex data is not used without written permission (its data license limits tools to about 1,000 users); Sift writes its own regex generator.

## Consequences

- Behavior research must describe Scalpel, never quote it at length.
- Test fixtures come from self-captured item texts and EE2's MIT fixtures, never Scalpel's.
- The license gate runs in CI on every PR.

## Alternatives considered

- Relicensing Sift as AGPL-3.0 to reuse Scalpel code: rejected by the user's licensing choice and because it would bind plugin authors and redistributors.
- Bundling GGG art for a more native look: legal exposure without permission.

## References

- scalpelpoe/scalpel#641 (MIT proposed, then closed; the license stays AGPL-3.0)
- `veiset/poe-vendor-string` DATA-LICENSE.md
- Fontin license (exljbris), summarized in R9
