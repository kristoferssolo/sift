# Third-party notices

Sift ports logic from the MIT-licensed projects below where noted in the source. Each ported module names its origin in a header comment.

Entries are added in the PR that ports code, with the project, license, copyright line and the Sift paths that contain derived code.

## Ported code

### electron-overlay-window

The focus arbitration state machine and the Xwayland bounds mapping are
ported from `FocusArbiter` and `x11BoundsToLogical` in
`src/wayland/tracker.ts` of electron-overlay-window. That file comes from the
layer-shell pull request
([scalpelpoe/electron-overlay-window#14](https://github.com/scalpelpoe/electron-overlay-window/pull/14)),
read at commit `d4b817f246667888d89e26ed86695aa29ececf75` of
[kristoferssolo/electron-overlay-window](https://github.com/kristoferssolo/electron-overlay-window),
which carries the upstream
[SnosMe/electron-overlay-window](https://github.com/SnosMe/electron-overlay-window)
license unchanged. It is MIT licensed, with the copyright line
"Copyright (c) 2020 Alexander Drozdov"; the license text is the one quoted
under Test fixtures below.

| Sift path | Derived from |
| --- | --- |
| `crates/sift-platform/src/focus_arbiter.rs` | `FocusArbiter` |
| `crates/sift-platform/src/coords/x11.rs` | `x11BoundsToLogical` |

The Windows game window tracker is ported from `src/lib/windows.c` of
[SnosMe/electron-overlay-window](https://github.com/SnosMe/electron-overlay-window),
read at commit `0c5fdd4cbb6b17dadeecbc7405b6b97a95b92ae2`. Same license and
copyright line as above. The port keeps the foreground false-positive check,
the hung-window filter, the per-thread move, destroy and name-change hooks
and the fallback timer, restructured as a sans-IO state machine.

| Sift path | Derived from |
| --- | --- |
| `crates/sift-platform-windows/src/tracker/mod.rs` | WinEvent hook handlers and window checks in `windows.c` |
| `crates/sift-platform-windows/src/native/tracker.rs` | Hook installation and the message loop in `windows.c` |

## Test fixtures

### Exiled Exchange 2

The item texts in `crates/sift-item/tests/fixtures/poe2/ee2-*.txt` are copied
unchanged from `renderer/specs/Parser/items.ts` in
[Exiled Exchange 2](https://github.com/Kvan7/Exiled-Exchange-2) at commit
`a025aebee21c7cda8076186806df482bba791204`. They are test data only and are
not part of any Sift binary.

```text
MIT License

Copyright (c) 2020 Alexander Drozdov

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

### Trade API cassettes and filter ids

The recorded trade responses in `crates/sift-net/tests/fixtures/trade/` follow
the response shapes of `renderer/specs/docs/fetchResponses.json` in
[Exiled Exchange 2](https://github.com/Kvan7/Exiled-Exchange-2) at commit
`a025aebee21c7cda8076186806df482bba791204` (`PoE2`) and of `FetchResult` in
`renderer/src/web/price-check/trade/pathofexile-trade.ts` in
[Awakened PoE Trade](https://github.com/SnosMe/awakened-poe-trade) at commit
`038ff623408d164779df060ea067bf66323ef439` (`PoE1`). Every value, id and
account name in them was written for Sift; no upstream response is copied.
The `PoE1` trade category ids in `crates/sift-trade/src/query/category.rs` and
the `PoE1` filter keys in `crates/sift-trade/src/query/body.rs` are the ones
that Awakened PoE Trade file sends. Both projects use the MIT license above,
with the copyright line "Copyright (c) 2020 Alexander Drozdov". The ids name
Grinding Gear Games trade filters.

## Fonts

`sift-widgets` embeds these fonts unmodified. Each is licensed under the [SIL Open Font License 1.1](https://openfontlicense.org/); the full licence and copyright lines ship next to the files. See [`assets/fonts/README.md`](assets/fonts/README.md) for the exact upstream sources.

| Font | Copyright | Sift paths |
| --- | --- | --- |
| Source Sans 3 Regular and Bold, 3.052R | Copyright 2010-2022 Adobe (http://www.adobe.com/), with Reserved Font Name "Source". Source is a trademark of Adobe in the United States and/or other countries. | `assets/fonts/source-sans-3/` |

The List design mock, [`docs/design/mocks/core-loop-list/index.html`](docs/design/mocks/core-loop-list/index.html), embeds the same two faces unmodified as WOFF data under the same licence. The copyright line and full licence text are in the mock's stylesheet.

## Stat data

### Exiled Exchange 2 and Awakened PoE Trade

`crates/sift-stats/data/poe2-trade-ids.tsv` lists game stat id and trade stat
id pairs taken from `renderer/public/data/en/stats.ndjson` in
[Exiled Exchange 2](https://github.com/Kvan7/Exiled-Exchange-2) at commit
`a025aebee21c7cda8076186806df482bba791204`.
`crates/sift-stats/data/poe1-trade-ids.tsv` lists pairs derived from the same
file in [Awakened PoE Trade](https://github.com/SnosMe/awakened-poe-trade) at
commit `038ff623408d164779df060ea067bf66323ef439`.
`crates/sift-stats/data/README.md` describes the derivation. `cargo xtask data`
also reads that Exiled Exchange 2 file to restore the PoE2 local trade stat ids
that the repoe-fork export lacks, so the PoE2 bundle under
`crates/sift-data/bundles` carries nine local trade ids taken from it. Both
projects use
the MIT license above, with the copyright line
"Copyright (c) 2020 Alexander Drozdov". The ids themselves name Grinding Gear
Games stats and trade filters.

## Derived game data

Grinding Gear Games owns the game data in the English bundles under
`crates/sift-data/bundles`. Sift extracts selected fields from
[repoe-fork exports](https://repoe-fork.github.io/). The
[MIT license](https://github.com/repoe-fork/repoe-fork/blob/master/LICENSE.md)
covers the extraction code only. Sift follows the community practice of
Scalpel, Awakened PoE Trade, Exiled Exchange 2 and Path of Building.
Sift will remove or replace the data at Grinding Gear Games’ request.
