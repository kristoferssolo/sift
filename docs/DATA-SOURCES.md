# Data sources

Every external data source Sift reads, bundles or calls is registered here before use ([ADR 0002](adr/0002-clean-room-licensing.md)). Status: `planned` (not used yet), `used`, `rejected`.

| Source | Use | License or terms | Attribution | Limits and identification | Status |
| --- | --- | --- | --- | --- | --- |
| GGG trade API (`pathofexile.com/api/trade`, `/api/trade2`, `pathofexile2.com`) | Listing search and fetch, stat and static data | Undocumented; GGG terms. Used as Scalpel, APT and EE2 do ([ADR 0008](adr/0008-trade-and-external-services.md)) | Not required | Honor `X-Rate-Limit-*` per endpoint; cookie-less by default; `Sift/<version>` User-Agent | planned (A4, A5) |
| GGG Currency Exchange API | Currency prices | GGG developer documentation; access requirements to confirm in A6 | Credit GGG | Per GGG docs | planned (A6) |
| GGG image CDN (`web.poecdn.com`) | Item, map and card art at runtime | GGG-owned; never bundled, cached locally | Credit GGG | Cache aggressively | planned (U1) |
| poe.ninja | Item and currency prices | Site terms; credit required | "Prices by poe.ninja" | At most one refresh per 10 minutes per category | planned (A6) |
| [repoe-fork](https://github.com/repoe-fork/repoe-fork) | English PoE1 and PoE2 bases, classes, mods and stat translations with trade IDs | [MIT for code only](https://github.com/repoe-fork/repoe-fork/blob/master/LICENSE.md). GGG owns generated data. [Terms §§4, 6, 7](https://www.pathofexile.com/legal/terms-of-use-and-privacy-policy) do not establish redistribution permission for Sift. | Credit Grinding Gear Games and repoe-fork | Build-time download only after permission is confirmed | planned (A1) |
| Exiled Exchange 2 fixtures | Item text test fixtures | MIT | `THIRD-PARTY-NOTICES.md` | n/a | planned (A2) |
| Awakened PoE Trade | Rate limiter and data pipeline reference | MIT | `THIRD-PARTY-NOTICES.md` if ported | n/a | planned (A4) |
| poe2scout, poe.watch, wraeclast.cards | Optional price and divination card data | To confirm per source | Per source | Per source | planned (later) |
| poe.re regex data | Regex generation | Data license limits tools to about 1,000 users without permission | n/a | n/a | rejected |
| Scalpel data files and fixtures | Any | AGPL-3.0 | n/a | n/a | rejected |
