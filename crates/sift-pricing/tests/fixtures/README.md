# Pricing fixtures

Responses for the `sift-pricing` parser tests and the `sift-core` pricing
service tests, which replay them through `sift-net`'s fixture transport.

## poe.ninja (recorded)

Recorded on 2026-12-21 with `User-Agent: Sift/0.1.0`, five read-only GET
requests in total, one each:

| Time (UTC) | Request | Status | Fixture |
| --- | --- | --- | --- |
| 16:50:05 | `GET https://poe.ninja/poe1/api/economy/current/dense/overviews?league=Covens&language=en` | 200 | `ninja-poe1-dense.json` |
| 16:50:17 | `GET https://poe.ninja/poe2/api/economy/current/dense/overviews?league=Conquerors%20of%20Wraeclast&language=en` | 404 | none: poe.ninja has no `PoE2` dense overview |
| 16:50:22 | `GET https://poe.ninja/poe2/api/economy/exchange/current/overview?league=Conquerors%20of%20Wraeclast&type=Currency` | 200 | `ninja-poe2-currency.json` |
| 16:50:39 | `GET https://poe.ninja/poe2/api/economy/exchange/current/overview?league=Conquerors%20of%20Wraeclast&type=Essences` | 200 | `ninja-poe2-essences.json` |
| 16:52:10 | `GET https://poe.ninja/poe2/api/economy/exchange/current/overview?league=Conquerors%20of%20Wraeclast&type=Runes` | 200 | `ninja-poe2-runes.json` |

Every 200 response carried `cache-control: public, max-age=600,
stale-while-revalidate=300, stale-if-error=86400`.

The bodies are trimmed to keep the repository small; field names, nesting
and values are unchanged:

- `ninja-poe1-dense.json` (527 KB recorded) keeps eight categories: a few
  lines each, an empty `Scarab` overview, a `Wombgift` graph with `null`
  days and seven currencies including Chaos, Divine and Exalted Orbs.
  `divineTraded` indexes refer to the full line list, so they are emptied.
- `ninja-poe2-currency.json` keeps eight lines, including the three core
  currencies; `ninja-poe2-essences.json` and `ninja-poe2-runes.json` keep
  their first eight lines. Each keeps the `items` entries of the lines it
  keeps and the full `core`.

## Grinding Gear Games (built from documentation)

Sift never calls GGG APIs to record fixtures. These files follow the
documented shapes and contain invented values:

- `exchange-*.json`: the Currency Exchange digest, per the
  [API reference](https://www.pathofexile.com/developer/docs/reference#currency-exchange)
  (`next_change_id`, `markets` with `league`, `market_id`, `market_pair`,
  `volume_traded`, `lowest_stock`, `highest_stock`, `lowest_ratio` and
  `highest_ratio`, keyed by base item id). The file name is the requested
  hour. `exchange-poe1-1797868800.json` is the end of the stream: its
  `next_change_id` equals the requested hour. One market names a base item
  id that does not exist, to test unnamed currencies.
- `leagues-*.json`: the trade site's `data/leagues` list (`result` entries
  with `id`, `realm` and `text`), as
  [R7](../../../../docs/research/07-poe-data-trade.md) section 2.3
  describes it. `leagues-poe1-after-covens.json` is the list after Covens
  ends and `leagues-poe1-next.json` the list after a synthetic next league
  launches.

Never add fixtures from Scalpel (AGPL-3.0), even with attribution.
