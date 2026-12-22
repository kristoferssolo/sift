# Price check cassettes

Trade API exchanges for the price check tests and the macOS price check demo
(`cargo run -p sift-app --example price_check`), replayed through
`FixtureTransport`. They search the `Standard` league and fit any query,
because the fixture transport matches only the method and URL.

| File | Game | What it covers |
| --- | --- | --- |
| `poe1-ring.json` | PoE1 | 18 matches, four chaos listings |
| `poe1-no-matches.json` | PoE1 | A search without matches |
| `poe2-ring.json` | PoE2 | 18 matches, four exalted listings |
| `poe2-throttled.json` | PoE2 | A search, then a 429 on the fetch with `Retry-After: 60` |

Every value was written for Sift in the shapes of the `sift-net` trade
cassettes (see `crates/sift-net/tests/fixtures/trade/README.md`). Listing ids
are SHA-256 digests of `sift-demo-<game>-<n>`, accounts are `seller-n#000n`,
item names are invented and listing times sit minutes to hours before
2026-12-21 16:20 UTC. None of them was captured from the live trade API.
