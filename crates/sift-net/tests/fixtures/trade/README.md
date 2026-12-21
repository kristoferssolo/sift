# Trade API cassettes

Recorded request and response pairs that `tests/trade.rs` replays through
`FixtureTransport`. None of them was captured from the live trade API.

| File | Game | What it covers |
| --- | --- | --- |
| `poe1-price-check.json` | PoE1 | Search with 12 ids, a fetch of the first 10 (two listings, eight gone) and a second page |
| `poe1-no-matches.json` | PoE1 | Search with no results |
| `poe1-throttled-fetch.json` | PoE1 | Search, then a 429 on the fetch |
| `poe2-price-check.json` | PoE2 | Search with three ids and a fetch with two listings and one `null` |
| `poe2-invalid-query.json` | PoE2 | 400 with GGG error code 2 |

## Sources

The response shapes follow Exiled Exchange 2
`renderer/specs/docs/fetchResponses.json` at commit
`a025aebee21c7cda8076186806df482bba791204` (PoE2) and the `FetchResult`
type in Awakened PoE Trade `renderer/src/web/price-check/trade/pathofexile-trade.ts`
at commit `038ff623408d164779df060ea067bf66323ef439` (PoE1), both MIT; see
`THIRD-PARTY-NOTICES.md`. Rate-limit header names follow GGG's developer
documentation. Every value was written for Sift: ids are SHA-256 digests of
`sift-poe1-<n>` and `sift-poe2-<n>`, accounts are `seller-*#000n`, icon URLs
are placeholders and rate-limit numbers are plausible, not observed.

Never add responses from Scalpel (AGPL-3.0), and never record from the live
API without the per-task authorization ADR 0008 requires.
