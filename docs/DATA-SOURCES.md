# Data sources

Every external data source Sift reads, bundles or calls is registered here before use ([ADR 0002](adr/0002-clean-room-licensing.md)). Status: `planned` (not used yet), `used`, `rejected`.

| Source | Use | License or terms | Attribution | Limits and identification | Status |
| --- | --- | --- | --- | --- | --- |
| GGG trade API (`pathofexile.com/api/trade`, `/api/trade2`, `pathofexile2.com`) | Listing search and fetch, stat and static data | Undocumented; GGG terms. Used as Scalpel, APT and EE2 do ([ADR 0008](adr/0008-trade-and-external-services.md)) | Not required | Honor `X-Rate-Limit-*` per policy; cookie-less by default; `Sift/<version>` User-Agent. `www.pathofexile.com/api/trade2` is the `PoE2` default; `pathofexile2.com/api/trade` is selectable but answered anonymous requests with 401 (R1) | used (A5); tests replay cassettes only |
| GGG trade league list (`/api/trade/data/leagues`, `/api/trade2/data/leagues`) | Current leagues per game for league selection and rollover | Undocumented trade data resource, as for the trade API; the documented `/league` endpoint needs a confidential OAuth client | "League data by Grinding Gear Games" | Revalidated hourly, served stale up to a week; shares the `www.pathofexile.com` limiter; `Sift/<version>` User-Agent | used (A6) |
| GGG Currency Exchange digest (`web.poecdn.com/api/currency-exchange[/poe2]/<hour>`) | Currency rates for both games, newest complete hour | [GGG developer documentation](https://www.pathofexile.com/developer/docs/reference#currency-exchange): public since 3.29, no OAuth client or credentials needed | "Currency Exchange data by Grinding Gear Games" | Hourly digests; one request per hour and game, cached; A4 limiter on the CDN host; `Sift/<version>` User-Agent | used (A6) |
| GGG image CDN (`web.poecdn.com`) | Item, map and card art at runtime | GGG-owned; never bundled, cached locally | Credit GGG | Cache aggressively | planned (U1) |
| [poe.ninja](https://poe.ninja) economy overviews (`/poe1/api/economy/current/dense/overviews`, `/poe2/api/economy/exchange/current/overview` for `Currency`, `Essences` and `Runes`) | Item prices for both games; fallback currency rates | Site terms; per search snippets of the [API docs](https://poe.ninja/docs/api) (challenged for scripts), the economy endpoints are the supported surface, the API exists to run the site and excessive clients are blocked | "Prices by poe.ninja", linked, wherever its prices appear | One request per feed and league per 10 minutes (upstream `max-age=600`), served stale up to a day; one request in flight and 1 s between requests; `Sift/<version>` User-Agent | used (A6) |
| [repoe-fork](https://github.com/repoe-fork/repoe-fork) | English PoE1 and PoE2 bases, classes, mods and stat translations with trade IDs | [MIT for code only](https://github.com/repoe-fork/repoe-fork/blob/master/LICENSE.md). Grinding Gear Games owns generated data. [Terms §§4, 6, 7](https://www.pathofexile.com/legal/terms-of-use-and-privacy-policy) do not establish redistribution permission for Sift. | Credit Grinding Gear Games and repoe-fork | Derived tables from [exports](https://repoe-fork.github.io/) follow community tool practice. Sift will remove or replace them on GGG’s request. | used (A1; base names in A7) |
| [Exiled Exchange 2](https://github.com/Kvan7/Exiled-Exchange-2) fixtures | 32 PoE2 item texts from `renderer/specs/Parser/items.ts` at `a025aeb`, copied to `crates/sift-item/tests/fixtures/poe2/ee2-*.txt` | MIT | `THIRD-PARTY-NOTICES.md` and `crates/sift-item/tests/fixtures/README.md` | Test data only, never shipped | used (A2) |
| [Exiled Exchange 2](https://github.com/Kvan7/Exiled-Exchange-2) stat data | PoE2 game stat id to trade stat id pairs from `renderer/public/data/en/stats.ndjson` at `a025aeb`: for stats whose trade text other stats share, in `crates/sift-stats/data/poe2-trade-ids.tsv` (30 rows); and, pinned by SHA-256 in `xtask/data.toml`, the local trade ids (`… (Local)` filters) that `cargo xtask data` restores on 9 PoE2 local stat translations | MIT | `THIRD-PARTY-NOTICES.md` and `crates/sift-stats/data/README.md` | Embedded in `sift-stats` and the PoE2 `sift-data` bundle | used (A3, A1 fix) |
| [Awakened PoE Trade](https://github.com/SnosMe/awakened-poe-trade) stat data | PoE1 trade stat ids chosen among duplicates by matching `renderer/public/data/en/stats.ndjson` at `038ff62` to description text; `crates/sift-stats/data/poe1-trade-ids.tsv` (123 rows) | MIT | `THIRD-PARTY-NOTICES.md` and `crates/sift-stats/data/README.md` | Embedded in `sift-stats` | used (A3) |
| GGG item filter reference ([`pathofexile.com/item-filter/about`](https://www.pathofexile.com/item-filter/about)) | Condition and action keyword names, value types and the `PoE2`-only labels in `sift-filter`; behaviour only, no text copied | GGG public documentation | Not required | Read by hand; no runtime requests | used (A7) |
| Awakened PoE Trade | Rate limiter and data pipeline reference | MIT | `THIRD-PARTY-NOTICES.md` if ported | n/a | planned (A4) |
| Exiled Exchange 2 and Awakened PoE Trade trade request and response shapes | `PoE2` fetch response shape from EE2 `renderer/specs/docs/fetchResponses.json` at `a025aeb` and `PoE1` request and fetch shapes and category ids from APT `pathofexile-trade.ts` at `038ff62`, for the cassettes in `crates/sift-net/tests/fixtures/trade/` (values synthetic) and the `PoE1` filter keys and category ids in `sift-trade` | MIT | `THIRD-PARTY-NOTICES.md` and `crates/sift-net/tests/fixtures/trade/README.md` | Cassettes are test data only; filter ids are embedded in `sift-trade` | used (A5) |
| GGG `PoE2` trade `data/filters` snapshot (R7, 2026-12-21) | `PoE2` filter groups, keys and category ids in `sift-trade` | GGG terms | Not required | Read once during research; never fetched by Sift at build or run time | used (A5) |
| Google Fonts (`fonts.googleapis.com`, `fonts.gstatic.com`): Marcellus SC and EB Garamond | Web fonts loaded by the D1 design mock only; the app never calls the service | SIL Open Font License 1.1 for both families ([Marcellus SC](https://github.com/google/fonts/blob/main/ofl/marcellussc/OFL.txt), [EB Garamond](https://github.com/google/fonts/blob/main/ofl/ebgaramond/METADATA.pb)) | D3 vendors the chosen faces with their licence files | Mock pages only; no runtime requests from Sift | used (D1 mock) |
| Marcellus SC ([google/fonts](https://github.com/google/fonts/tree/main/ofl/marcellussc)) and EB Garamond ([octaviopardo/EBGaramond12](https://github.com/octaviopardo/EBGaramond12)) font files | Bundled into `sift-widgets` for every font role (D3) | SIL Open Font License 1.1; `OFL.txt` beside each family in `assets/fonts/` | `THIRD-PARTY-NOTICES.md` | Vendored unmodified at pinned commits; no runtime requests | used (D3) |
| poe2scout, poe.watch, wraeclast.cards | Optional price and divination card data | To confirm per source | Per source | Per source | planned (later) |
| poe.re regex data | Regex generation | Data license limits tools to about 1,000 users without permission | n/a | n/a | rejected |
| Scalpel data files and fixtures | Any | AGPL-3.0 | n/a | n/a | rejected |

### Refreshing English game data

Record the patch from the [PoE1](https://repoe-fork.github.io/poe1.html)
and [PoE2](https://repoe-fork.github.io/poe2/) indexes in `xtask/data.toml`.
Update each changed export’s ETag and SHA-256. The stat translations
already include GGG trade IDs and text. repoe-fork joins them by text, so
PoE2 local stats, whose trade texts end in ` (Local)`, get the global IDs;
the `local_trades` pin (Exiled Exchange 2 `stats.ndjson`) restores the
local IDs, and the run prints how many translations it corrected. The
SHA-256 pins each source; GitHub Pages nodes serve different ETags for the
same bytes, so an ETag mismatch alone only prints a warning. Run `cargo xtask data` with
curl 7.84 or later and copy the printed bundle hashes into the manifest.
Run it again to confirm identical output. Run `cargo xtask data --check`
offline to verify hashes, game tags, patches and source revisions.
RePoE replaces old exports, so rebuilding an older pin can fail even
when the committed bundle still verifies.
