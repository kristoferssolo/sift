# R7: Item parsing, trade APIs and data sources

Research track R7 for Sift. Date: 2026-12-21. Author: research subagent (Claude Opus 5.5).
Scope: item text format for PoE1 and PoE2, how existing tools parse and match stats,
official trade and data APIs, pricing sources, static game data, GGG third-party policy,
and the resulting domain model, parser, data pipeline and trade client design for Sift.

Evidence conventions: **[V]** means verified in this session against a live source, a
file in a reference repository, or an experiment (citation given). **[I]** means
inference or design judgment. **[U]** means unverified or uncertain, with a way to retire
it in section 4.

Live game state on the research date [V]: PoE1 is on 3.30 "Covens of Umbra" (trade league
`Covens`), PoE2 is on 1.0.0 "Conquerors of Wraeclast" (trade2 league `Conquerors of
Wraeclast`), per `GET /api/trade/data/leagues`, `GET /api/trade2/data/leagues` and the
developer docs changelog entries dated 12/11/2026 and 18/12/2026.

## 1. Summary

1. **Treat the trade API as tolerated but unsupported, and isolate it behind an adapter.**
   `/api/trade` and `/api/trade2` are not part of GGG's documented API. The docs say only
   documented resources are supported and that reverse-engineering other endpoints breaks
   ToU section 7i. Every price-check overlay (APT, EE2, Scalpel) still depends on them. Sift
   should do the same, with conservative behavior, no session cookie in the first version,
   and a `TradeBackend` trait so the dependency can be swapped or disabled. **This is a
   decision for the user** (section 4, R-1).
2. **Parse in two stages: generic section splitting, then data-driven classification.**
   Split on `--------`, read the name plate, then run an ordered list of small section
   parsers keyed by item category, as APT and EE2 do. Keep all literal labels (`Item Class:`,
   `Rarity:`, `Corrupted`, annotation suffixes) in a per-language `ClientStrings` table, not
   in code.
3. **Match stats with canonical-key hash lookups, not regex scans.** Numbers and `#`
   placeholders collapse to `#`, then a hash lookup per (language, modifier kind) finds the
   candidate stats. In my experiment, live PoE2 trade stats (9,519 entries) built in 10 ms
   and lookups took about 210 ns. Ambiguous keys (96 in PoE2, about 700 in PoE1) get a
   separate disambiguation step keyed on item class, `(Local)` and modifier kind. Use APT's
   "re-literalize subsets of numbers" trick for stats with fixed numbers. Use regex only as
   a cold fallback.
4. **Build stat matchers from game stat descriptions joined to trade IDs.** Do not build
   them from trade text alone. repoe-fork's `stat_translations` already attach
   `trade_stats` (trade ID and text) to each description. That gives every translation
   variant (singular and plural, negated, conditional) plus the trade ID in one record.
   Scalpel's regex workarounds for plurality (#577, #582) disappear when the data is used
   this way.
5. **Data pipeline: Sift-owned `sift-data` builder, versioned postcard and zstd bundles, one
   embedded baseline, runtime updates from Sift release assets.** Inputs are repoe-fork
   JSON (PoE1 and PoE2) and snapshots of the trade `data/*` endpoints. Do not read GGPK or
   game files on user machines. Reject bincode (RUSTSEC-2025-0141, unmaintained). Defer rkyv
   until R8 shows that load time matters.
6. **Rate limiter: mirror GGG's headers per `X-Rate-Limit-Policy`, reserve across every rule
   before sending, persist penalties.** Seed each policy at 1 request per 5 s until headers
   arrive. Tell GGG 429s apart from Cloudflare challenges and edge blocks. Never retry
   automatically after a 400 or a challenge, because 4xx responses count toward GGG's
   invalid-request threshold.
7. **Prefer documented sources for pricing.** GGG's public Currency Exchange digest
   (`web.poecdn.com/api/currency-exchange[/poe2]`, hourly, documented since 3.29) covers
   currency in both games. poe.ninja covers everything else: one shared fetch per 10
   minutes, honoring its `max-age=600`, with attribution. poe2scout, poe.watch and
   wraeclast.cards are optional plugins.
8. **No automatic second copy.** GGG's overlay rule allows reading the clipboard only once
   per manual key press. Scalpel re-copies with Alt held when a plain copy looks basic.
   Sift should parse both forms, detect a basic copy, and show a hint instead of copying
   again.
9. **Localization from day one in the data model, English first in fixtures.** PoE1 exports
   and the trade sites cover nine or more languages. repoe-fork's PoE2 stat translations
   are English only today [V], so localized PoE2 needs either localized trade `data/stats`
   snapshots or maintainer-side extraction. Design for both. Ship English first.
10. **Fixture corpus: self-captured and MIT-sourced item texts, snapshot tests, round-trip
    property tests, fuzzing.** Never copy Scalpel fixtures (AGPL). Add a `sift capture` dev
    command that stores clipboard text with metadata (game, patch, language, copy mode).

## 2. Findings

### 2.1 Item text format (Ctrl+C and advanced copy)

#### Structure [V]

Evidence: Scalpel parser and fixtures (behavior only), EE2 `renderer/specs/Parser/items.ts`
(MIT), APT `renderer/src/parser/Parser.ts` (MIT).

- The text is split into sections by lines that are exactly `--------`. Section order is
  not fixed across item kinds, so parsers must classify sections by content, not position.
- **Name plate** (first section): `Item Class: <class>`, `Rarity: <Normal|Magic|Rare|Unique|
  Gem|Currency|Divination Card|Quest>`, then one line (normal, magic, unidentified rare or
  unique: the full display name) or two lines (identified rare or unique: name, then base).
- **Unusable items**: the client inserts a "You cannot use this item. Its stats will be
  ignored" line, which breaks the first-section layout. APT handles it at
  `Parser.ts:100` and Scalpel at `clipboard.ts:203`.
- **Missing lines**: 3.30 Viscera items have no `Rarity:` line (Scalpel `clipboard.ts:229`).
  EE2's `MetaSkillGem` fixture starts with `Rarity: Gem` and no item class. The parser must
  tolerate a missing header line.
- **Properties section**: lines such as `Quality: +20% (augmented)`, `Physical Damage:
  74-231 (augmented)`, `Elemental Damage: 27-36 (fire), 9-13 (cold), 5-82 (lightning)`,
  `Critical Hit Chance: 5.00%`, `Attacks per Second: 1.89 (augmented)`. Annotations in
  parentheses (`augmented`, element names) carry meaning.
- **Requirements**: PoE2 uses the single line `Requires: Level 78, 89 Str, 89 Dex`,
  sometimes with `103 (augmented) Dex`. PoE1 uses a `Requirements:` block with one line per
  attribute. Heist uses `Requires Engineering (Level 3)`, which can end in `(unmet)`.
- **Sockets**: PoE1 `Sockets: R-G-B W` (letters for colors, `-` for links, spaces between
  groups, plus A for abyssal and other letters for special sockets). PoE2 `Sockets: S S`
  (rune or augment sockets, no links). PoE2 also prefixes `Exceptional` to a base name for
  extra sockets and `Superior` for quality (Scalpel `clipboard.ts:74`).
- **Item level**: `Item Level: 80`. Unidentified PoE2 items show `Unidentified (Tier 4)`,
  and the 3.30 API changelog says `unidentifiedTier` can now appear in PoE1 too.
- **Modifier sections**, in order: enchant, rune or augment (PoE2), implicit, granted
  skills, explicit. Then come `Corrupted`, `Twice Corrupted`, `Mirrored`, `Fractured Item`,
  `Synthesised Item`, influence lines (`Shaper Item`, `Searing Exarch Item` and so on),
  flavour text, `Note: ~price ...`, and help text.

#### Basic vs advanced copy [V]

Basic lines carry annotation suffixes: `(implicit)`, `(enchant)`, `(crafted)`,
`(fractured)`, `(desecrated)`, `(rune)`, `(added rune)`, `(scourge)`. EE2 lists these at
`advanced-mod-desc.ts:6-13`.

Advanced copy adds a header line before each modifier group:

```
{ Prefix Modifier "Shocking" (Tier: 4) <SEP> Damage, Elemental, Lightning, Attack }
Adds 5(1-5) to 82(62-89) Lightning Damage
{ Fractured Prefix Modifier "Electrocuting" (Tier: 2) <SEP> Damage, Elemental, Lightning, Attack }
{ Desecrated Suffix Modifier "of Siphoning" (Tier: 3) <SEP> Mana }
{ Implicit Modifier <SEP> Attack }
{ Master Crafted Suffix Modifier ... }      (PoE1)
{ Searing Exarch Implicit Modifier (Greater) ... }  (PoE1 eldritch, named rank, no tier)
{ Unique Modifier ... }
{ Enhancement } / { Corruption Enhancement }  (PoE2 enchant and corruption headers)
```

Notes on the header format:

- `<SEP>` is U+2014 in EE2's fixtures. Scalpel's fixtures use `--`. Its regex accepts
  either and the tags are optional (`clipboard.ts:1137`).
- Values carry roll ranges: `41(39-42)%`, `+17(-40-+40)%` (signed bounds on hybrid mods),
  `85(75)%` (single value, over-rolled fixed mod), `7.59(7-7.9)%` (decimals),
  `Bladefall(Fireball-Divine Blast)` (variant alternatives), and the suffix
  `Unscalable Value` (Scalpel `clipboard.ts:161`, APT `stat-translations.ts:86-120`).
- One header can cover several stat lines (hybrid mods).
- Reminder text appears in parentheses on its own lines and must be skipped. APT tracks
  localized full-width parentheses at `stat-translations.ts:9-10`.
- New qualifiers keep appearing (Desecrated, Foulborn, Corruption Enhancement). Scalpel
  learned to accept any leading words before `Prefix|Suffix|Implicit|Unique Modifier`
  after Desecrated mods swallowed the next affix (`clipboard.ts:1129-1137`).

**Advanced copy keybinding [U]**: Scalpel's `advanced-copy.ts:1-20` and issue #560 say both
games now emit advanced descriptions on a plain Ctrl+C. This is presumably a client option
or a newer default; I could not confirm the mechanism from GGG sources. Sift should accept
both forms and detect which one it got (section 2.6 has the policy reason not to re-copy).

#### Item kind specifics

Verified from fixtures and parser branches [V] unless marked:

- **Magic names**: `<prefix> <base> <suffix>`. Approaches:
  - Scalpel matches bases for the item class, then known bases, then strips the affix
    names taken from advanced headers (`clipboard.ts:74-121`).
  - APT generates every contiguous word span and picks the longest one that is a craftable
    base in the localized item DB. For CJK names, where words are not space separated, it
    falls back to characters (`magic-name.ts`). This is the most robust and
    language-agnostic method.
- **Gems**: PoE2 has `Uncut Skill Gems`, `Uncut Spirit Gems`, `Uncut Support Gems`, meta
  gems, and Lineage supports (a trade static category exists). PoE1 has Vaal gems,
  transfigured gems, imbued gems (`imbued` trade group) and `Grants Level 15 <ZWSP>Blood
  Offering`. 3.30 inserts U+200B before keyword names (Scalpel `clipboard.ts:193`, APT
  `itemTextToSections`), so strip it.
- **Maps and waystones**: `Map Tier`, `Item Quantity`, `Item Rarity`, `Monster Pack Size`,
  `More Currency` and similar. PoE2 waystones have their own trade filters (`map_tier`,
  `map_packsize`, `map_iir`, `map_magic_monsters`, `map_rare_monsters`, `map_revives`,
  `map_bonus`, `ultimatum_hint`), per the live `/api/trade2/data/filters`.
- **Flasks, charms, tinctures**: `Charms` with quality (EE2 `CharmQuality`). Trade stat text
  carries qualifiers such as `(Charm)` or `(Flask)` to separate otherwise identical text
  (Scalpel `mod-matcher.ts:96`).
- **Tablets** (PoE2 Precursor tablets, PoE1 3.26+ tablets), **relics** (sanctum), **logbooks**
  (expedition, area sections repeated three times in APT's parser list), **heist** contracts
  and blueprints, **mercenary** warrants and gems (PoE1 3.29), **Viscera** (3.30, with
  `Lesser`/`Greater` display prefixes that are not part of the base), **vestigial** items
  (`Vestigial` display prefix), **Foulborn** uniques, charts and scrying orbs. Each needs a
  small dedicated section parser. Scalpel has about 40 "producers" for exactly this reason
  (`stat-matcher/producers/*`).
- **Currency, divination cards, fragments, runes, soul cores, essences**: name plate plus
  `Stack Size: 3/10`. Pricing is by name or trade static ID, not by mods.
- **Uniques**: name and base, explicit lines. Price matching keys on the unique name and,
  for variable uniques, the rolls. Replica and Foulborn variants change the name.
- **Influences** (PoE1): `Shaper Item`, `Elder Item`, the conqueror items, and
  `Searing Exarch Item` and `Eater of Worlds Item` (Scalpel `clipboard.ts:568-597`).
- **Flags**: `Corrupted`, `Twice Corrupted` (PoE2 since 0.4, PoE1 since 3.30 per API
  changelog), `Mirrored`, `Unidentified`, `Fractured Item`, `Sanctified` (PoE2, exact line
  match, because "Sanctified Staff" is a real base, Scalpel `clipboard.ts:541`),
  `Synthesised Item`, `Split`. Veiled mods show as `Veiled Prefix`/`Veiled Suffix` in PoE1
  and are relabelled `Desecrated Prefix` in PoE2 client strings (EE2 `client_strings.js`).
- **Line wrapping**: very long mods wrap mid-sentence in the clipboard. Scalpel rejoins
  lines that end on a function word (`clipboard.ts:155`). APT tries joining 1..N
  consecutive lines and keeps the first join that matches a stat (`linesToStatStrings`,
  `stat-translations.ts:30`), which handles wrapping and multi-line stats uniformly.

#### Extensibility pressure [V]

The API changelog alone shows the churn. Over 2025-2026 GGG added `desecrated`, `sanctified`,
`mutated`, `doubleCorrupted`, `bondedMods`, `vestigial`, `mercenarySkills`, `enshrouded`,
`forgemarked`, `iconTierText` and `unidentifiedTier`, and converted mod arrays to `ItemMod`
objects (developer docs changelog, 3.27 through PoE2 1.0.0). Every league adds a section
kind or annotation. The parser must handle unknown sections and unknown header qualifiers
without failing: keep them as `Unparsed` lines and surface them in diagnostics.

#### Non-English clients [V]

Separators and structure are identical across languages. Labels, rarity names, annotation
suffixes, stat text and base names are localized:

- APT ships `en`, `ru`, `ko`, `cmn-Hant` data.
- EE2 ships `cmn-Hant`, `de`, `en`, `es`, `fr`, `ja`, `ko`, plus `pt` and `ru` in the data
  builder (`dataParser/data/json/*`).
- Localized trade sites: `ru.pathofexile.com`, `pathofexile.tw`, `poe.game.daum.net` or
  `poe.kakaogames.com` (Korea), and `de.`, `es.`, `fr.`, `jp.`, `br.` subdomains
  (EE2 `constants/urls.py:14-22`, APT `proxy.ts:5-12`).

All localized labels come from the game's `ClientStrings` table, which EE2 generates into
`client_strings.js` (keys such as `ITEM_CLASS`, `RARITY_MAGIC`, `CORRUPTED`,
`UNSCALABLE_VALUE`). Scalpel is English only (no locale handling in `clipboard.ts`).

### 2.2 How existing tools parse and match

#### Scalpel (AGPL-3.0: behavior only, nothing copied)

Files: `src/main/trade/clipboard.ts` (1,222 lines), `stat-matcher/*`, `producers/*`.
Tests: `clipboard.test.ts` (140 cases), `stat-matcher.test.ts` (383), `trade.test.ts`
(178). [V]

- **Parser**: a single large function, `parseItemText` (`clipboard.ts:195`). It splits
  sections, then searches all lines for prefixes (`Item Class:`, `Quality`, `Sockets:`,
  `Corrupted`) instead of dispatching by section. Advanced headers are parsed separately
  by `parseAdvancedMods` (`clipboard.ts:1125`) into `{type, name, tier, tags, lines,
  ranges, fractured, crafted, eldritch, foulborn, magnitudeMultiplier}`.
- **Stat matching**: matches against the live trade `data/stats` list, which it fetches
  at runtime with a 30 s timeout, in-flight dedup and a generation counter
  (`stats-cache.ts`). Each trade text compiles to a regex in which `#` becomes `(.+?)`
  (`pattern.ts:51`). A relaxed variant also turns literal numbers into captures
  (`pattern.ts:76`). Matching is effectively a linear scan with a result cache keyed on
  the argument tuple (`mod-matcher.ts:49`). Workarounds stack up:
  - optional plural `s` after numbers (#577, #582, `pattern.ts:36`);
  - rejecting captures that swallowed letters (#558, `mod-matcher.ts:109`);
  - trailing qualifier preference (`(Local)`, `(Charm)`);
  - `indexable_support_*` vs `stat_*` disambiguation (`mod-matcher.ts:37`);
  - hand-written `DIRECT_MOD_MAPPINGS`, `BLOCKED_STAT_IDS` and `STAT_ID_REMAPS`.
- **Lesson [I]**: matching trade text with regex is the root cause of most of these bugs.
  Trade text is one rendering of a stat. The game's stat descriptions hold every rendering
  (plural forms, negations, value-dependent wording). Matching on those makes most of the
  workarounds unnecessary.
- **Producers**: about 40 small modules that turn parsed items into trade filters (sockets,
  weapon DPS, defenses, maps, heist, logbook, tablets, relics, timeless jewels, veiled,
  mageblood, rune mods and more). This decomposition is sound and Sift should copy the idea
  (not the code): a `FilterProducer` trait per concern.
- **Fixture coverage** (behavior): basic parsing, item types, 3.30 text, charts, scrying
  orbs, mercenary warrants, flags, advanced mods, PoE2 enhancement headers, unusable-item
  warning, heist, granted skills, PoE2 rune mods, 3.30 Viscera, PoE2 magic base extraction
  (#402), advanced-copy detection. All fixtures are inline English strings.
- **Advanced copy tracker** (`advanced-copy.ts`): it assumes plain Ctrl+C. When an item
  that should have headers arrives without them, it re-copies with Alt held, up to
  `MAX_INCONCLUSIVE_PROBES = 3`. Section 2.6 explains the policy problem with this.
- **Icon data**: `packages/item-data` maps English names to `web.poecdn.com` URLs (5,041
  PoE1 and 1,941 PoE2 entries) and is AGPL. Sift must build its own map from the trade
  `data/static` `image` fields and repoe-fork's art references.

#### Awakened PoE Trade (MIT, verified: `LICENSE` "MIT License, Copyright (c) 2020 Alexander Drozdov"; GitHub licenseInfo `mit`; last push 2026-11-30)

- **Parser** (`Parser.ts`): `parseNamePlate`, then an ordered array of about 50 section
  parsers (`Parser.ts:32-85`). Each parser returns `SECTION_PARSED` (the section is
  consumed), `SECTION_SKIPPED` or `PARSER_SKIPPED` (the parser does not apply to this
  item category). Each section is parsed by at most one parser. This is the architecture
  Sift should adopt.
- **Stat matching** (`stat-translations.ts`): precomputed `stats.ndjson` per language.
  Each record has `ref`, `better`, `matchers: [{string, value?, negate?}]` and
  `trade.ids` per modifier kind. Lookup:
  1. replace every number (and `n(min-max)` range) with `#`;
  2. look the string up in a binary-searched index (`STAT_BY_MATCH_STR_V2`);
  3. if that misses, try `PLACEHOLDER_MAP` (`stat-translations.ts:67`), which puts back
     subsets of the original numbers as literals, for stats like "1 Added Passive Skill is
     a Jewel Socket".
- **Line combination**: the `linesToStatStrings` generator handles multi-line stats.
- **Legacy and negation**: `matcher.negate` flips values, and rolls outside bounds mark
  legacy rolls (`stat-translations.ts:136+`).
- **Data**: generated from game files (credits RePoE; `stats.ndjson` 1.1 MB and
  `items.ndjson` 1.8 MB in English).
- **Trade**: cache TTL 300 s keyed by SHA-1 of the request (`Cache.ts:4`); fetch in batches
  of 10 IDs (`TradeListing.vue:176-198`); policy-mirroring limiter seeded at 1/5 s.
  Requests go through a local proxy using Electron `net.request` with the Electron default
  browser UA and `useSessionCookies: true` (`proxy.ts:37-39`). The proxy strips `sec-*`,
  `origin` and `host` headers.

#### Exiled Exchange 2 (MIT, verified: same MIT text, a fork of APT for PoE2; last push 2026-12-18)

- Same parser and matcher architecture as APT, extended for PoE2: `augment-builder.ts`,
  `calc-base.ts`, rune and augment handling, `{ Enhancement }` headers, eldritch ranks.
- **Data builder** (`dataParser`, Python):
  - runs `pathofexile-dat` against a local Steam PoE2 install to export tables and the
    `StatDescriptions/*.csd` files in nine languages (`data/vendor/config.json`);
  - pulls localized trade `data/*` JSON with `cloudscraper` (`trade_api.py:18`), a
    Cloudflare bypass library;
  - joins everything into ndjson.
- **Proxy**: hosts a CDN-cached aggregate of poe.ninja PoE2 data at
  `api.exiledexchange2.dev/proxy` (`Prices.ts:173-200`). Scalpel uses it as its primary
  PoE2 price path.
- **Fixtures**: `renderer/specs/Parser/items.ts` holds 31 PoE2 item texts (MIT). With
  attribution, Sift may reuse them as a seed corpus.

#### Architecture comparison

| Aspect | Scalpel | APT / EE2 | Sift recommendation |
|---|---|---|---|
| Section handling | Global line search | Ordered section parsers, consume-once | Ordered section parsers, consume-once, category-gated |
| Stat source | Live trade text | Game stat descriptions joined to trade IDs | Game stat descriptions (repoe-fork) joined to trade IDs, refreshed from trade data |
| Matching | Regex per stat, cached | Placeholder key, binary search | Placeholder key, hash map, disambiguation pass |
| Localization | English only | Per-language data | Per-language data, English first |
| Data update | Runtime fetch and GitHub manifests | Bundled per release | Embedded baseline plus signed runtime bundle updates |

### 2.3 Official trade API

**Status [V]**: The developer docs (`/developer/docs`, "Available Resources") say: "We can
only support resources defined in our API Reference or listed in our Data Exports. Requests
for access to any other internal website APIs or in-game resources will be denied. It is
against our Terms of Use (section 7i) to reverse-engineer endpoints outside of this
documentation."

The trade API is not in the API Reference. The API Reference lists Account Profile, Item
Filters, Leagues, PvP, Characters, Stashes, Public Stashes, Currency Exchange and Endgame
Castles. App registration is closed: "We are currently unable to process new applications."

**Endpoints as used by APT, EE2 and Scalpel** [V from source, plus my live GETs of `data/*`]:

| Purpose | PoE1 | PoE2 |
|---|---|---|
| Search | `POST /api/trade/search/{league}` | `POST /api/trade2/search/{league}` |
| Fetch | `GET /api/trade/fetch/{id,...}?query={qid}` (10 IDs per call) | `GET /api/trade2/fetch/...` |
| Bulk exchange | `POST /api/trade/exchange/{league}` | `POST /api/trade2/exchange/{league}` |
| Stats | `GET /api/trade/data/stats` | `GET /api/trade2/data/stats` |
| Items, static, filters | `/data/items`, `/data/static`, `/data/filters` | same under `trade2` |
| Leagues | `GET /api/trade/data/leagues` (realms pc, xbox, sony) | `GET /api/trade2/data/leagues` (realm `poe2`) |
| Browser link | `/trade/search/{league}/{qid}` | `/trade2/search/poe2/{league}/{qid}` |

Scalpel `src/shared/endpoints.ts` confirms the `poe2/` realm segment appears only in
browser URLs. The leagues list includes console realms, and Scalpel filters on realm `pc`
for PoE1 and `poe2` for PoE2 (`leagues.ts:19`).

**Request bodies** (APT `pathofexile-trade.ts:94-216`, `pathofexile-bulk.ts:10-18`):

- Search: `{query:{status:{option}, name?, type?, stats:[{type:'and'|'if'|'count'|'not'|
  'weight', filters:[{id, value:{min,max}, disabled}]}], filters:{type_filters,
  equipment_filters, misc_filters, map_filters, req_filters, trade_filters, ...}},
  sort:{price:'asc'}}`.
- Bulk: `{engine:'new', query:{status, have:[ids], want:[ids], minimum?}, sort:{have:'asc'}}`.
  Bulk responses inline listings, so no fetch step is needed.

**Live data endpoint observations** [V, 2026-12-21, generic UA `sift-research/0.1`]:

- All six `data/*` GETs returned 200 from Cloudflare cache (`cf-cache-status: HIT`).
- They carried no `X-Rate-Limit-*` headers.
- `trade2/data/stats` has `cache-control: public, max-age=14400` and `last-modified`.
  `trade/data/leagues` has `max-age=120`.
- `trade2/data/stats` groups: pseudo 36, explicit 3,782, implicit 271, fractured 1,392,
  crafted 1,119, enchant 1,091, `rune` (label "Augment") 620, desecrated 824, sanctum 164,
  skill 220.
- `trade/data/stats` (PoE1): 18,678 entries across pseudo, explicit, implicit, imbued,
  fractured, enchant, scourge, crafted, mercenary, veiled, delve, ultimatum, sanctum,
  crucible. 88 entries are "option" stats with an `option.options` list.
- `trade2/data/static` groups include Currency, Fragments, Forgemarks, Verisium, Runes,
  Expedition, Vaal, Delirium, Breach, Ritual, Abyss, Essences, UncutGems,
  LineageSupportGems and Waystones, with CDN `image` paths.
- I did **not** call search, fetch or exchange (not public data endpoints, and outside this
  brief), so I did not observe their live headers.

**Rate limit headers** [V, developer docs "Rate Limits"]:

- `X-Rate-Limit-Policy`: policy name. Endpoints sharing a policy share limits.
- `X-Rate-Limit-Rules`: comma list, for example `ip`, `account`, `client`.
- `X-Rate-Limit-{rule}`: comma list of `max:period:restrict` triples.
- `X-Rate-Limit-{rule}-State`: comma list of `hits:period:active_restriction` triples.
- `Retry-After`: seconds, on 429. The docs warn: "Exceeding these limits frequently will
  result in your application access being revoked."
- Trade policies seen by APT and EE2 are `trade-search-request-limit`,
  `trade-fetch-request-limit` and `trade-exchange-request-limit`
  (EE2 `RateLimiterState.vue:45-52`). Their current numeric values must be read from
  headers. Do not hard-code them [I].
- **Invalid requests threshold** [V]: "Applications (and users) that make too many invalid
  requests in a short period of time will be restricted... includes any response codes in
  the HTTP 4xx range... 401, 403, and 429." This is why automatic retry loops are dangerous.
- **Error body** [V]: `{"error":{"code":N,"message":...}}`. Codes 0 to 10 (2 invalid query,
  3 rate limit exceeded, 6 forbidden, 7 temporarily unavailable, 8 unauthorized). Branch on
  `code`, never on `message`.

**Cloudflare behavior** [V from Scalpel code and comments, not reproduced]:

- Scalpel found that echoing back the anonymous `POESESSID` the API mints triggers
  Cloudflare bot challenges on `/api/trade2` from the second request on (#429). Its fix is
  to send no cookie jar and attach a logged-in `POESESSID` by hand
  (`trade.ts:456-501`).
- It sorts 429s into three kinds (`trade.ts:563-580`):
  - GGG rate limit: has `x-rate-limit-*` headers;
  - Cloudflare challenge: `cf-mitigated: challenge`, no GGG headers, no `Retry-After`;
    waiting never helps;
  - Cloudflare timed block: no GGG headers, with a `Retry-After`.
- Note that APT now uses `useSessionCookies: true` (`proxy.ts:39`), so the two tools
  disagree. The behavior evidently changes over time.

**User-Agent** [V]: the docs require API apps to send `User-Agent: OAuth {clientId}/{version}
(contact: {contact}) ...`. That presumes a registered OAuth client, which Sift cannot get
while registration is closed. APT and Scalpel send Electron's browser UA to the trade API.
Neither choice is formally compliant for an undocumented endpoint. Section 4 (R-2) covers
this.

**POESESSID** [V]: GGG staff forum thread "Do not share POESESSID values with other people"
(forum/view-thread/3328601) warns that tools asking for the cookie expose the whole account.
The docs recommend OAuth for account data. Scalpel uses a logged-in session only for
weighted-sum searches (`trade.ts:462`).

**OAuth** [V, `/developer/docs/authorization`]: a desktop app must be a public client.
Public clients use Authorization Code with PKCE and a `http://127.0.0.1:port/callback`
redirect, cannot use `service:*` scopes, get 10 h access tokens and 7 day refresh tokens,
share rate limits with all other public clients, and show users an "unverifiable" warning.
No scope covers trade search. Account scopes (`account:stashes`, `account:characters`,
`account:item_filter`) could later back stash pricing or filter sync, if registration
reopens.

### 2.4 Pricing sources

| Source | Games | Access | Terms / limits | Recommendation |
|---|---|---|---|---|
| GGG Currency Exchange digest | PoE1, PoE2 (`/poe2` realm), console | `GET https://web.poecdn.com/api/currency-exchange[/realm][/id]`, public since 3.29 [V docs] | Documented. Hourly digests per market: volume, min and max stock, min and max ratio. No current hour. Old history may be removed. | **Primary currency source**. Fully sanctioned. Poll once per hour boundary and keep a local rolling window. |
| poe.ninja | PoE1 dense overviews `/poe1/api/economy/current/dense/overviews?league=` (342 KB), stash overview and history; PoE2 `/poe2/api/economy/exchange/current/overview?league=&type=` [V live, 200] | Cloudflare, `cache-control: public, max-age=600, stale-while-revalidate=300, stale-if-error=86400` [V] | The docs page is Cloudflare-challenged to scripts (403) [V]. Search snippets of `poe.ninja/docs/api` say documented economy endpoints are the supported surface, misbehaving or excessive clients get blocked, and the API exists to run the site, not as a product [U, snippet only]. | **Primary item price source**. At most one fetch per league per 10 min. Link "poe.ninja" visibly. Detail and history endpoints only on user demand. |
| EE2 proxy `api.exiledexchange2.dev/proxy` | PoE2 aggregate | Community-hosted by EE2's author | Courtesy service, no published terms [U] | Do not depend on it by default. Optional fallback only with the author's consent. |
| poe2scout | PoE2 | MIT monorepo (`poe2scout/poe2scout`), `.NET` API, `poe2scout.com/api/swagger` responds 200 [V] | API terms not found [U] | Optional plugin source. Ask the maintainer before shipping as a default. |
| poe.watch | PoE1 | `api.poe.watch/leagues` returns current Covens leagues [V], site lists "api docs" | Terms not checked [U] | Optional fallback. Alive for PoE1. |
| wraeclast.cards | PoE1 div cards | `wraeclast.cards/data/drop-rates/index.json` returns 200 JSON [V] | No license found (the `navali-creations/wraeclast-cards` repo has no license) [U] | Link out only, or fetch at runtime with attribution after confirming terms. Never bundle. |
| poe.re / poe2.re | Regex for vendor and map mods | Sites respond 200 [V]. Scalpel ships their data with "Powered by" attribution (`endpoints.ts`). | Source repo and license not located [U] | Out of R7's core. Do not copy data until the license is verified. |
| poeprices.info | PoE1 rare price prediction | APT and EE2 call `www.poeprices.info/api?...` [V] | Terms not checked [U] | Optional plugin. |

### 2.5 Static game data

**What GGG provides** [V, `/developer/docs/data`]: "We do not officially provide access to any
in-game data outside of our supported APIs." The exceptions are the passive and atlas tree
exports (`grindinggear/skilltree-export`, `atlastree-export`, `poe2-skilltree-export`).

**Community sources**:

| Source | License (tooling) | Data | Cadence | Notes |
|---|---|---|---|---|
| repoe-fork (`repoe-fork/repoe-fork`, hosted at `repoe-fork.github.io`) | MIT for code. `LICENSE.md` adds: "Contents of generated files ... are owned by Grinding Gear Games and shall not be used or published without being in accordance with their terms of use." [V] | PoE1 at the root, PoE2 at `/poe2/`. `base_items`, `mods`, `mods_by_base`, `item_classes`, `stat_translations/*` (per description file, with `trade_stats` join), `uniques`, `augments`, `skill_gems`, `tags`, `world_areas`. Also PoB data at `/pob-data/poe1` and `/pob-data/poe2`. [V] | Pushed 2026-12-21. PoE2 files last-modified 2026-12-21 04:08 GMT [V]. Effectively daily or per patch. | Best single source. PoE2 `stat_descriptions.min.json` is 3.6 MB with 11,381 entries, English only, 2,350 carrying `trade_stats` [V experiment]. PoE1 has per-language folders (French, German, Japanese, Korean, Portuguese, Russian, Spanish, Thai, Traditional Chinese) [V]. "File formats are not final." |
| brather1ng/RePoE | MIT | PoE1 | Stale (2022) [V] | Do not use. |
| lvlvllvlvllvlvl/RePoE | Other | | Archived 2024-12 [V] | Superseded by repoe-fork. |
| pathofexile-dat (npm, from `SnosMe/poe-dat-viewer`) | MIT, v16.1.1, 2026-12-12 [V] | Exports `.dat` tables and CSD stat descriptions from a local install or CDN bundles | Per patch | EE2's extraction path. Needs game files. Maintainer-side only (section 2.6). |
| poe-tool-dev/dat-schema | MIT, pushed 2026-12-17 [V] | Table layouts for both games | Per patch | Needed only if Sift ever extracts directly. |
| PyPoE (wiki fork) | GPL-3.0 [V] | Extraction used by repoe-fork | Active | Do not link into Sift (GPL). Using its outputs through repoe-fork is fine. |
| Path of Building (PoE1, PoE2) | MIT code [V]; data is GGG-derived | Mods, bases, uniques in Lua | Active (2026-12-20) | repoe-fork's `pob-data` JSON avoids parsing Lua. Useful for unique variants and calculations. |
| poe2db.tw / poedb.tw | Website | Rich reference | | No API. Scraping is out of bounds. Manual reference only. |
| Trade `data/*` endpoints | GGG | Trade IDs, static IDs, filter IDs, base types, localized per site | Cloudflare max-age 4 h (stats) | Authoritative for trade IDs. Snapshot at build time, refresh at runtime. |

**Data volume** [V experiment, `/private/tmp/sift-research-r7/statkey`]: PoE2 trade stats JSON
is 983 KB uncompressed (195 KB gzip on the wire). The same entries in postcard take 640 KB
and decode in 0.5 ms. The PoE1 trade stats are 422 KB gzip. The full set of matcher inputs
for one game and language (stat descriptions with trade joins, bases, uniques, client
strings, static IDs) is probably 3 to 6 MB raw and around 1 MB after zstd [I, extrapolated].

### 2.6 GGG third-party tool policy

Source: `/developer/docs` "API Policies and Third-Party Requirements". The macro and overlay
wording was updated in 3.30 (changelog dated 12/11/2026). [V]

- **Category**: "Executable apps that run independently from the game: While not encouraged,
  these are permitted. They must use a public OAuth client if interacting with our APIs."
- **Macros**: "must be invoked manually by the user (automated invocations such as but not
  limited to: timers, reacting to file changes, or from reading the screen are not
  allowed)"; "one set function (it cannot cycle between actions)"; "may only perform one
  action that interacts with the game (sending a single chat message or command counts as
  one action)".
- **Overlays**: for screen, clipboard or log data: "You may only read this information as
  long as the user is aware of what you are doing with that data." "Reading from the screen
  or clipboard may only be performed once per manual key press."
- **Forbidden**: "Executable apps that interact with the game or game files: This behaviour
  is strictly against our Terms of Use (sections 7b, 7c, 7i)... immediate account
  termination." In the ToU (last updated November 2026) [V]: 7b is modifying or adapting the
  client or its data, 7c is automated software or bots, 7i is reverse engineering or
  establishing communication protocols.
- **Third-party notice**: public tools must show "This product isn't affiliated with or
  endorsed by Grinding Gear Games in any way." and must not imitate official branding.
- **Credentials**: never embed OAuth keys in a distributed binary. One product per
  registered application.

What this means for Sift [I]:

1. One Ctrl+C (or Ctrl+Alt+C) per user hotkey press. **No automatic re-copy.** Scalpel's
   Alt re-probe performs a second clipboard read on the same key press, which conflicts
   with "once per manual key press".
2. Reading `Client.txt` is allowed if the user is aware of it. Reacting to log changes by
   *sending input* is not.
3. Sift must never read GGPK or bundle files from the user's install at runtime, even
   read-only. Static data must come from pre-built community exports. Running
   `pathofexile-dat` against a local install is something only a maintainer could do at
   build time, and Sift should avoid even that while repoe-fork suffices.
4. No memory reading and no packet inspection. No screen reading that triggers actions.
5. Chat macros (for example a whisper to a seller) must be one message per key press, with
   the user explicitly pressing a key. Clicking "whisper" in the overlay and then pasting
   into chat needs care (R1 and R5 own input; flag it there).

### 2.7 Sift design

#### Domain model (Rust sketches) [I]

```rust
// crate: sift-poe-model (no I/O, no async; serde behind a feature)

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Game { Poe1, Poe2 }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Realm { Pc, Xbox, Sony, Poe2 }          // trade "realm" field

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LeagueId(pub compact_str::CompactString); // exact trade id, e.g. "Conquerors of Wraeclast"

#[derive(Clone, Debug)]
pub struct League { pub id: LeagueId, pub game: Game, pub realm: Realm, pub text: String,
                    pub kind: LeagueKind }       // Challenge, Standard, Hardcore, Ruthless, Event, Private

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language { En, Ru, Ko, ZhHant, Ja, De, Es, Fr, Pt, Th }

/// Interned ids: u32 newtypes into a DataBundle, never strings in hot paths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)] pub struct StatId(u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)] pub struct TradeStatId(u32); // "explicit.stat_3299347043"
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)] pub struct BaseTypeId(u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)] pub struct ItemClassId(u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)] pub struct UniqueId(u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rarity { Normal, Magic, Rare, Unique, Gem, Currency, DivinationCard, Quest }

/// Where a modifier came from; drives which trade group is searched.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ModSource {
    Explicit, Implicit, Enchant, Crafted, Fractured, Desecrated, Rune /* PoE2 "Augment" */,
    Scourge, Imbued, Crucible, Veiled, Sanctum, Skill, Mutated, Corruption, Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AffixKind { Prefix, Suffix, Implicit, Unique, None }

#[derive(Clone, Debug)]
pub struct ModHeader {                      // from "{ ... Modifier ... }" (advanced copy)
    pub qualifiers: smallvec::SmallVec<[Qualifier; 2]>, // Fractured, Desecrated, MasterCrafted, Foulborn, Eldritch(..), Other(String)
    pub affix: AffixKind,
    pub name: Option<String>,               // "Shocking"
    pub tier: Option<Tier>,                 // Tier(4) | Rank(3) | Named("Greater")
    pub tags: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Roll { pub value: f64, pub min: Option<f64>, pub max: Option<f64>, pub decimal: bool }

#[derive(Clone, Debug)]
pub struct ParsedStat {
    pub stat: StatId,
    pub trade: smallvec::SmallVec<[TradeStatId; 2]>, // candidates before disambiguation
    pub rolls: smallvec::SmallVec<[Roll; 2]>,
    pub option: Option<u32>,                // option stats ("Allocates #")
    pub unscalable: bool,
    pub legacy: bool,                        // roll outside current bounds
}

#[derive(Clone, Debug)]
pub struct Modifier {
    pub source: ModSource,
    pub header: Option<ModHeader>,
    pub stats: Vec<ParsedStat>,
    pub raw_lines: Vec<String>,              // kept for display and diagnostics
}

#[derive(Clone, Debug)]
pub enum Sockets {
    Poe1 { groups: Vec<Vec<SocketColor>> },  // "R-G-B W": links within a group
    Poe2 { count: u8, filled: Vec<RuneRef> },
}

#[derive(Clone, Debug)]
pub struct Item {
    pub game: Game,
    pub language: Language,
    pub copy_mode: CopyMode,                 // Basic | Advanced
    pub class: ItemClassId,
    pub rarity: Rarity,
    pub name: Option<String>,                // display name (rare or unique)
    pub base: BaseRef,                       // Known(BaseTypeId) | Unknown(String)
    pub unique: Option<UniqueId>,
    pub item_level: Option<u8>,
    pub quality: Option<Quality>,            // value + kind (PoE1 alt quality, PoE2 catalysts)
    pub properties: Vec<Property>,           // typed: Armour, Evasion, Es, Damage{..}, Aps, Crit, MapTier, ...
    pub requirements: Requirements,
    pub sockets: Option<Sockets>,
    pub modifiers: Vec<Modifier>,
    pub flags: ItemFlags,                    // bitflags: CORRUPTED, TWICE_CORRUPTED, MIRRORED, UNIDENTIFIED, FRACTURED, SYNTHESISED, SANCTIFIED, SPLIT, ...
    pub unidentified_tier: Option<u8>,
    pub influences: InfluenceSet,
    pub stack: Option<(u32, u32)>,
    pub extensions: Vec<Extension>,          // league-specific payloads: Logbook, Heist, Tablet, Mercenary, Viscera, ...
    pub unparsed: Vec<UnparsedSection>,      // never dropped silently
}
```

Design notes:

- `#[non_exhaustive]` on enums that leagues extend.
- `Extension` is an enum of typed payloads plus `Other { kind: String, lines: Vec<String> }`,
  so a new league mechanic does not break the parser.
- IDs are interned `u32` newtypes resolved through a `DataBundle`. That keeps `Item` small
  and makes comparisons cheap.
- The `as_conversions` lint is denied, so `u32` index conversions go through `TryFrom`
  helpers.

#### Parser architecture [I]

```
raw &str
  -> normalize (strip U+200B, \r\n -> \n, trim)           // borrow when no change: Cow<'_, str>
  -> split_sections(&str) -> SmallVec<[Section<'a>; 12]>   // zero-copy &str slices
  -> detect Language from the first line via ClientStrings ("Item Class:" in each locale)
  -> parse_name_plate -> (class, rarity, name, base candidates)
  -> for parser in registry.for_category(category):        // ordered, consume-once (APT model)
         match parser.parse(section, &mut ItemBuilder, &ctx) { Parsed | Skipped | NotApplicable }
  -> modifier sections: header-aware grouping, then StatMatcher
  -> base resolution (magic: Aho-Corasick over the class's base names, leftmost-longest;
     fallback: affix names from headers; fallback: APT-style span search)
  -> Item (owned) + Diagnostics
```

- **Zero-copy where it pays**: `Section<'a>` and line slices borrow the clipboard string. The
  final `Item` owns its data, because it outlives the clipboard buffer and crosses to the UI
  thread. Parsing a single item takes microseconds either way. The point of zero-copy is a
  clean structure, not speed, because the clipboard round trip dominates by four orders of
  magnitude [I].
- **Section parser trait**:

```rust
pub trait SectionParser: Send + Sync {
    fn applies_to(&self, ctx: &ParseCtx) -> bool;            // game, category, rarity
    fn parse(&self, section: &Section<'_>, item: &mut ItemBuilder, ctx: &ParseCtx)
        -> Result<SectionOutcome, ParseError>;
}
```

  The registry is built per `Game`. Order is data, so a league module adds its parser in
  one place. Later, plugins can add parsers through the same trait (R6 owns the plugin ABI).
- **Stat matcher**, built once per (game, language) from the bundle:
  1. **Key normalization**: lowercase (Unicode-aware, and a no-op for CJK), collapse
     whitespace, map full-width parentheses, then replace signed numbers and ranges
     `[+-]?\d+(\.\d+)?(\(...\))?` with `#` while capturing a `Roll` for each.
  2. **Exact lookup**: `HashMap<Key, SmallVec<[MatcherRef; 1]>>` per `ModSource` group.
     The keys come from every translation variant in stat descriptions. Experiment results
     on live trade text [V]: PoE2 has 9,519 entries and 9,461 keys, with 53 keys colliding
     within a group and 96 once trailing qualifiers are stripped. PoE1 has 18,678 entries
     and 16,829 keys, with 647 colliding (about 3.5 percent). The six sample lines resolved
     correctly at about 210 ns per lookup, including key allocation. The build took 10 ms
     for PoE2 and 18 ms for PoE1.
  3. **Placeholder subsets** (APT's `PLACEHOLDER_MAP`): when the exact lookup misses, put
     back subsets of the original numbers as literals and look up again (at most 7
     variants for 3 numbers, then give up). All hash lookups, no regex.
  4. **Multi-line**: try joining 1..=K lines (K = the maximum line count of any
     description, about 4) before giving up on a line.
  5. **Disambiguation**, in order:
     - the ModSource group, from the annotation or header;
     - `(Local)` vs global, from the item category (weapons and armour prefer local for
       local-capable stats);
     - category qualifiers (`(Charm)`, `(Flask)`, `(Jewel)`) from the item class;
     - the `indexable_support` family when the header says the roll is random;
     - the description condition (value sign or range), which selects the variant.
     Whatever remains ambiguous goes to diagnostics with every candidate.
  6. **Fallback**: a `regex-automata` multi-pattern DFA (`regex_automata::meta::Regex::
     new_many`) over the remaining stats with fixed numbers. It runs only on misses and is
     built lazily.
- **Why not Aho-Corasick for stats**: stat lines are whole-line matches with holes.
  Canonical keys turn that into exact matching, which a hash map handles better.
  Aho-Corasick fits **substring** problems: finding base names inside magic names, and
  detecting localized annotation suffixes and labels. `aho-corasick` 1.1.5 with
  `MatchKind::LeftmostLongest` handles base lookup directly.
- **Localization**: `ClientStrings` (labels, rarities, suffixes, `Unscalable Value`, flag
  lines) per language, generated by the data builder. Language detection uses the
  `Item Class` label of the first line. The client language may differ from the trade site
  language: Sift can parse a German item and query the English API, because trade IDs are
  language-independent.
- **Error policy**: never panic (the lints forbid it anyway). An item with some unmatched
  lines still produces a price check with those lines listed as "not searchable". Only a
  missing name plate is a hard error.
- **Fuzzing**: `cargo-fuzz` (0.13.2) with `libfuzzer-sys` 0.4.13 needs nightly, which is
  installed locally. Alternatively `bolero` (0.13.7) runs fuzz targets as property tests on
  stable. Targets: `split_sections`, `parse_name_plate`, `parse_item` (whole), and the
  header and roll lexers. The invariant: no panic, and `Item.raw_lines` covers the input.

#### Data pipeline [I]

```
                 build time (CI job or maintainer, never user machines)
repoe-fork JSON ──┐
trade data/* ─────┼─> sift-data (xtask binary) ──> bundles/{game}/{patch}/{lang}.sift (postcard + zstd)
pob-data (opt) ───┘        validate, join, intern, precompute keys     + manifest.json (sha256, sizes,
                                                                          schema_version, source revisions)
                 runtime
embedded baseline (include_bytes!, English, both games) ─┐
cached bundle in data dir (if newer and verified) ───────┼─> DataBundle (Arc, swappable)
GitHub release asset update (manifest poll, daily) ──────┘
trade data/stats live refresh (on demand) ──> overlay of new trade IDs
```

- **Versioning**: identify a bundle by `(game, patch_version, schema_version, built_at)`.
  Patch versions come from repoe-fork metadata or the date. The league is not part of the
  static bundle. League lists are runtime data (`/data/leagues`, refreshed on start and
  hourly, respecting `max-age`).
- **Embedding**: one English baseline per game in the binary, about 1 to 2 MB compressed in
  total [I]. Sift must work offline on first launch and degrade gracefully when the cache
  is missing. Other languages download on demand.
- **Format**: postcard 1.2.0 (stable wire format, serde-based, compact, measured 0.5 ms
  decode for 9.5k entries) plus zstd 0.14.5. Section 3 covers alternatives.
- **Runtime updates**: Sift publishes bundles as release assets of a dedicated data
  release channel, and the client verifies the sha256 from the manifest. Consider minisign
  or ed25519 signing (R10). Do not fetch raw GitHub `main` like Scalpel does, because that
  is mutable and unsigned.
- **Live trade refresh**: when a search returns error code 2 citing an unknown stat, or a
  parsed stat has no trade ID, fetch `data/stats` once (it is Cloudflare cached, max-age 4
  h), merge new IDs into an overlay, and log the diff. This covers mid-league hotfixes
  before a new bundle ships.
- **Offline behavior**: parsing, stat matching and the cached prices last fetched (with a
  timestamp) work offline. Trade search shows "offline". Stale price data is labelled with
  its age.
- **Licensing of data**: the bundle contains GGG-owned content (names, stat text), as the
  bundled ndjson in APT and EE2 does. It is not MIT or Apache, so keep it in a separate
  `data/` asset with a NOTICE that says it is GGG-owned and used under their terms. Do not
  claim MIT or Apache for it [I].

#### Trade client architecture [I]

```rust
// crate: sift-trade (async, tokio + reqwest 0.13.x)

pub trait TradeBackend: Send + Sync {             // swap or disable official trade
    async fn search(&self, game: Game, league: &LeagueId, q: &SearchQuery, prio: Priority)
        -> Result<SearchHandle, TradeError>;
    async fn fetch(&self, h: &SearchHandle, range: std::ops::Range<usize>, prio: Priority)
        -> Result<Vec<Listing>, TradeError>;
    async fn exchange(&self, game: Game, league: &LeagueId, q: &ExchangeQuery, prio: Priority)
        -> Result<ExchangeResult, TradeError>;
}

pub struct RateGovernor {                         // one per (host, policy name)
    policies: dashmap::DashMap<PolicyKey, PolicyState>,
}
struct PolicyState {
    rules: Vec<Rule>,                             // ip / account / client
    locked_until: Option<std::time::Instant>,     // from Retry-After or active restriction
}
struct Rule { kind: RuleKind, windows: Vec<Window> }
struct Window { max: u32, period: Duration, restrict: Duration,
                log: VecDeque<Instant> }          // sliding log of our own hits
```

- **Policy discovery**: requests map to an `EndpointClass` (Search, Fetch, Exchange, Data).
  Before the first response, each class gets a seed policy of 1 request per 5 s (APT and
  Scalpel do the same). After a response, re-key by the `X-Rate-Limit-Policy` value, so
  endpoints sharing a policy share state.
- **Reservation**: a request waits until **every** window of **every** rule in its policy
  has a free slot, then claims a slot in all of them atomically under one lock. This is
  APT's `waitMulti` without its race-and-retry recursion.
- **Server sync**: after each response, parse `X-Rate-Limit-{rule}` and `-State`. Replace
  local windows if the triples changed. If the server's hit count is ahead of the local
  log (requests from another app or the browser on the same IP), pad the log with
  synthetic hits timestamped now. If the active restriction is above zero, set
  `locked_until`.
- **Safety margin**: target at most max - 1 hits per window. The local clock does not match
  the server's window alignment exactly [I].
- **429 classes**:
  - GGG 429 (has rule headers): lock the policy until `Retry-After`, surface a countdown,
    and do not retry automatically if the wait exceeds about 10 s.
  - Cloudflare challenge (`cf-mitigated: challenge`, or no GGG headers and no
    `Retry-After`): stop all trade traffic, tell the user to open the trade site in a
    browser, and never loop.
  - Edge block (no GGG headers, has `Retry-After`): treat like a lock.
- **Penalty escalation**: restriction lengths escalate (APT and EE2 show policies with
  restrict values up to 1,800 s). Persist `locked_until` and the window logs in the state
  store (SQLite or a small file, R6 decides), so restarting the app does not reset the
  penalty and trigger a worse one [I].
- **Invalid requests**: validate queries locally before sending (known trade IDs, ranges
  with min <= max, league exists). On a 400 or error code 2, do not retry. Mark the
  offending stat and let the user edit.
- **Priority and coalescing**: priority queue with UserPriceCheck > Refilter > Prefetch >
  Background. Identical canonical queries in flight share one future (`futures::Shared`,
  keyed by a hash of the canonical JSON). Results cache for 5 minutes (APT uses 300 s).
  Refilter changes are debounced by about 350 ms, and Sift shows a "requests available"
  meter (Scalpel and EE2 both expose one).
- **Cancellation**: dropping the price card cancels requests that are still queued. Requests
  already sent run to completion, because they already count against limits, and their
  results go to the cache.
- **Fetch strategy**: first 10 IDs right away, the next 10 only when the user scrolls or the
  first page has fewer than N usable listings (APT fetches 20 at once and caps at
  `API_FETCH_LIMIT`).
- **Headers**: a fixed `User-Agent` (R-2 decides the value), `Accept: application/json`, no
  cookies by default, no `Origin`, `Referer` or `Sec-Fetch-*`. Use a separate `reqwest`
  client for non-GGG hosts so cookie and header policies never leak between them.
- **Timeouts**: 15 s per attempt (Scalpel `trade.ts:509`). Every failure path gets tracing
  spans with the policy, the rule states and `cf-ray` (R8 and R10 cover observability).
- **League handling**: the league list comes from `/data/leagues` per game, filtered by realm
  (`pc` and `poe2`). Sift stores a per-game "selected league" and auto-suggests the current
  challenge league on launch day. Never cache leagues across days without revalidating
  (Scalpel hit the 4 h `max-age` staleness on launch day, `leagues.ts:28`).

#### Fixture corpus strategy [I]

- **Layout**: `crates/sift-parse/tests/fixtures/{poe1,poe2}/{lang}/{category}/{slug}.txt`.
  A sidecar `{slug}.meta.toml` records game, patch, league, client language, copy mode
  (basic or advanced), capture date and source (`self`, `ee2:items.ts@a025aeb`, ...).
- **Expected output**: snapshot tests with `insta` 1.49.0 (YAML or RON of a stable
  `ItemSnapshot` projection, not `Debug`), plus a second snapshot of the generated trade
  query JSON, which gives golden tests for query building as Scalpel's `trade.test.ts` does.
- **Sources**: Sift's own captures through a `sift capture` dev command, which saves the
  clipboard with metadata after explicit consent. Items carry no account data, but price
  notes and some names could, so the command shows the text before saving. EE2's MIT
  fixtures (31 PoE2 items) and APT's are allowed with attribution in
  `fixtures/THIRD_PARTY.md`. **Never Scalpel's** (AGPL).
- **Coverage matrix**: track a table of (game x category x copy mode x language). CI fails
  if a category listed in the parser registry has no fixture.
- **League refresh ritual**: at each league launch, capture at least one item per new
  mechanic within the first week and add a fixture before fixing the parser.
- **Synthetic round-trip tests**: generate items from repoe-fork `mods_by_base` and stat
  translations, render them to clipboard text in both copy modes, parse them back, and
  assert that stat IDs and rolls match. This catches matcher regressions across all of the
  roughly 10k stats, which hand-written fixtures never cover. Use proptest or bolero.
- **Data regression**: when a new bundle is built, diff the matcher key set against the
  previous one and report new collisions. This is the equivalent of Scalpel's "signature
  sweep" (`pattern.ts:31-33`), automated.

## 3. Recommendations with alternatives and tradeoffs

| Decision | Recommended | Alternatives considered | Tradeoffs |
|---|---|---|---|
| Stat match data | Stat descriptions with trade joins (repoe-fork `stat_translations`), plus trade `data/stats` overlay | (a) Trade text only, as Scalpel does. (b) Extract CSD files ourselves, as EE2 does. | (a) is simplest but misses variants and causes plural, negation and collision bugs. (b) gives full localization but needs game files and a GPL or Node toolchain, with policy risk. Recommended path: about 99 percent coverage now, English only for PoE2. Revisit (b) as a maintainer-only step if localized PoE2 is wanted. |
| Matching engine | Canonical key hash map, placeholder subsets, disambiguation, lazy regex-automata fallback | (a) Regex per stat. (b) A single regex-automata DFA over all stats. (c) Aho-Corasick. | (a) is linear and fragile. (b) builds slowly with 10k+ patterns, needs captures, and its memory is large [I]. (c) does not express holes. The hash map is O(1), simple, and measured at about 210 ns. |
| Parser shape | Ordered section parsers, consume-once, category gated | One big function (Scalpel); a parser combinator crate (`winnow`, `nom`) for the whole text | A single function grows unmaintainable (1,222 lines). Combinators suit the line lexers (rolls, headers) but not the item-level dispatch. Use small hand lexers or `winnow` inside sections if they help readability. |
| Bundle format | postcard + zstd, decode into owned structures | rkyv 0.8.18 (zero-copy, mmap); bitcode 0.6.9; bincode (rejected: RUSTSEC-2025-0141); JSON or ndjson; SQLite | rkyv avoids decode but adds validation complexity, alignment rules and friction with the `as_conversions` and indexing lints. Worth it only if R8 measures meaningful startup cost (decode is about 0.5 ms per 10k entries, so unlikely). bitcode is smaller but less proven. JSON is 1.5x larger and slower. SQLite is for user state, not static data. |
| Data delivery | Embedded English baseline plus signed release-asset updates | Bundle everything in the binary; fetch everything at runtime; fetch from raw GitHub like Scalpel | Embedding everything bloats the binary (all languages). Runtime-only breaks first launch offline. Raw `main` is mutable and unsigned. |
| Trade transport | `reqwest` 0.13.x with rustls, own governor | `governor` 0.10.4 (GCRA) | GCRA models a steady rate, not GGG's multi-window `max:period:restrict` with server state sync. A custom sliding-log governor of about 300 lines is clearer and testable with a fake clock (`tokio::time::pause`). |
| Session cookie | None in v1. Optional later, stored with `keyring` 4.2.0, never logged | Embedded browser login (APT); paste POESESSID | Cookies expose the full account (GGG warning). The features lost are minor (weighted-sum searches). |
| Currency prices | GGG Currency Exchange digest first, poe.ninja second | poe.ninja only; EE2 proxy | GGG's digest is documented and sanctioned but hourly, with no current hour. poe.ninja is fresher but its terms are unclear. Use both and show the source. |
| Item prices | poe.ninja dense overview (PoE1), exchange overview plus per-type (PoE2), 10 min shared cache | poe2scout; poe.watch; EE2 proxy | Pluggable `PriceSource` trait. Attribution in UI. Ask maintainers before making their sources defaults. |
| Advanced copy | Parse both forms; setting "copy with Alt" (Ctrl+Alt+C); hint when basic detected | Scalpel's automatic re-copy | Policy compliance outweighs convenience. |

## 4. Risks and unknowns

| ID | Risk | Likelihood | Impact | How to retire |
|---|---|---|---|---|
| R-1 | GGG enforces "undocumented endpoints" or changes the trade API: Sift's core loop (plan tasks 11 to 14) breaks or becomes non-compliant | Low to medium (tolerated for years for APT, EE2, Sidekick, Scalpel) | High | **User decision**: accept the same posture as APT and EE2. Keep `TradeBackend` swappable and the parser and pricing useful without trade (ninja and GGG exchange). Optionally email GGG developer support to ask about desktop price checkers. |
| R-2 | User-Agent: GGG's format requires an OAuth client ID that Sift cannot get. Browser UAs are what existing tools send. A custom UA might draw Cloudflare challenges. | Medium | Medium | PoC P3 with a few unauthenticated searches at very low rate using a candidate UA such as `Sift/0.x (+https://github.com/kristoferssolo/sift)`. **Needs explicit user authorization**: it is outside this research brief. |
| R-3 | Cloudflare challenges on `/api/trade2` (Scalpel #429) | Medium | High (no prices) | Cookie-less requests, honest backoff, detect challenge and stop, and tell the user. Record `cf-ray` for bug reports. |
| R-4 | Penalty escalation from bugs (retry loops, 400 storms) | Medium in development | High (IP restricted for up to 30 min or more, invalid-request threshold) | Governor unit tests with a fake clock, local query validation, no retry on 4xx, persisted locks. During development, run tests against recorded fixtures only (plan task 11 already says this). |
| R-5 | repoe-fork stops updating or changes formats ("not final") | Medium over the project's lifetime | High | Pin bundle inputs by commit. Schema-validate in `sift-data`. Fallback: maintainer-side `pathofexile-dat` extraction (MIT, v16.1.1) behind a feature, plus trade `data/*` as the minimum viable source (trade text matching only). |
| R-6 | Localized PoE2 needs data repoe-fork lacks | High (verified missing today) | Medium (non-English PoE2 users) | Phase 1: English. Phase 2: localized trade `data/stats` from localized sites (text per trade ID). Phase 3: maintainer extraction of CSD files. Test with captured German and Russian items. |
| R-7 | Distributing GGG-owned data in bundles | Low (every tool does it) | Medium | Separate data asset with a NOTICE. Show GGG's required non-affiliation statement. Never ship art files (link the CDN, as Scalpel does). |
| R-8 | Advanced-copy mechanism unknown ("plain Ctrl+C now emits advanced") | Medium | Low | Capture on real clients (PoE1 and PoE2, default settings) and check the in-game options. Make the parser mode-agnostic. |
| R-9 | Stat ambiguity beyond the measured collisions (option stats, conditions) produces wrong filters silently | Medium | Medium | Diagnostics for every ambiguous match. Round-trip property tests. Collision diff per bundle build. |
| R-10 | poe.ninja blocks or throttles Sift, or its terms forbid desktop use | Low to medium | Medium | Respect `max-age=600`. One request per league per type. Attribution. Fall back to GGG's exchange digest. Ask poe.ninja's maintainer and read the docs page in a real browser (it is challenged for scripts). |
| R-11 | poe.re, poe2scout and wraeclast.cards licenses unknown | High that licenses are unclear | Low (non-core) | Ask the maintainers. Link out until licenses are confirmed. |
| R-12 | Patch-day breakage (new mechanic texts) | Certain each league | Medium | `Unparsed` sections never fail the parse. Live trade stats overlay. A fixture capture ritual. A fast data-bundle release path independent of app releases. |

## 5. Proof-of-concept candidates

| ID | Scope | Success criteria | Platform |
|---|---|---|---|
| P1 Stat matcher | Rust crate: load repoe-fork PoE2 and PoE1 `stat_translations` plus trade `data/stats`, build key maps, run the disambiguation pass, report collisions. Extends the experiment at `/private/tmp/sift-research-r7/statkey`. | Every EE2 fixture stat line (31 items) resolves to the expected trade ID. Collisions after disambiguation are below 10 per game, each listed. Build under 50 ms. Lookup p99 under 2 microseconds. | macOS |
| P2 Section parser | `split_sections`, name plate, 6 section parsers (properties, requirements, sockets, item level, modifiers, flags) for both games, basic and advanced copy, English | Parses all EE2 fixtures plus 20 self-written PoE1 texts with zero unparsed lines. No panics in 10 minutes of `cargo fuzz` on nightly. Clippy clean under the repo lints. | macOS |
| P3 Trade governor | `RateGovernor` with header parsing, multi-window reservation, server sync and 429 classification, tested with `tokio::time::pause` and recorded header fixtures. **Optional live step** (needs user authorization): 3 to 5 anonymous PoE2 searches spaced 30 s apart to record real headers and test the UA choice. | Unit tests cover seed, sync, padding, lock, challenge stop and persistence. Live step: no 429, headers recorded as fixtures. | macOS (live step optional) |
| P4 Data bundle | `sift-data` xtask: fetch inputs, join, write postcard + zstd plus manifest. Runtime loader with sha256 check and embedded baseline. | Bundle for one game and language at or below 2 MB compressed. Cold load (decompress, decode, build maps) under 30 ms on an M-series Mac. Deterministic output (same inputs give the same sha256). | macOS |
| P5 Price sources | `PriceSource` trait. GGG exchange digest client (hourly, both realms). poe.ninja client with a shared cache honoring `Cache-Control`. | Currency ratios for PoE1 Covens and PoE2 CoW computed from the digest. Ninja refetch at most once per 10 min, verified by logs. | macOS |
| P6 Real capture corpus | `sift capture` dev command, plus a capture session on real clients | 50 or more items per game across the categories in 2.1, both copy modes, with one non-English set (German) | Windows or Linux (Proton on ghost); PoE1 also possible on macOS if the native client is installed [U] |

## 6. Platform verification matrix

| Area | macOS (now) | Linux (ghost, later) | Windows (no machine yet) |
|---|---|---|---|
| Parser, stat matcher, fixtures, fuzzing | Full | Same code, CI | Same code, CI |
| Data builder and bundles | Full | CI | CI |
| Trade client against recorded fixtures | Full | CI | CI |
| Trade client live (if authorized) | Yes (network only) | Yes | Yes |
| Price sources live | Yes | Yes | Yes |
| Real item capture via hotkey and clipboard | PoE1 only if the native macOS client is used [U]; PoE2 on macOS unverified [U] | Yes (Proton or Wine via XWayland; clipboard path is R4's) | Yes (R5) |
| Locale captures (non-English clients) | Same as above | Yes | Yes |
| Clipboard once-per-key-press compliance | Logic testable | End to end | End to end |

Almost everything in R7 is platform-independent Rust and can be built and verified on macOS
now. Only real-world item capture needs a running game client, which means ghost (Proton)
or a future Windows machine.

## 7. Cross-track implications

- **R1 (Scalpel inventory)**: Scalpel's 40 producers are the feature checklist for filter
  generation. Its advanced-copy re-probe conflicts with GGG's overlay rule. List that as
  "do not port".
- **R4, R5 (X11, Wine, Windows input and clipboard)**: one synthetic Ctrl+C (or
  Ctrl+Alt+C) per user hotkey press, and a single clipboard read with a timeout. Restore
  the previous clipboard contents if the user opts in. Never trigger a copy from timers or
  log events.
- **R6 (workspace)**: proposed crates are `sift-poe-model` (types, no I/O), `sift-parse`
  (parser and matcher, sync, no_std-friendly in spirit), `sift-data` (bundle format and
  loader, plus an `xtask` builder binary), `sift-trade` (async client and governor) and
  `sift-prices` (price sources). The parser must not depend on tokio. Plugin hooks:
  `SectionParser`, `FilterProducer`, `PriceSource`, `TradeBackend`.
- **R8 (performance)**: budget the bundle cold load (target under 30 ms) and matcher build.
  Benchmark `parse_item` and `match_stat` with criterion or divan on fixtures, and track
  regressions. rkyv only if measurements demand it.
- **R9 (UI design system)**: show data provenance (source, age), the rate-limit meter and
  penalty countdown, a "not searchable" line state, the GGG non-affiliation notice and
  source attribution (poe.ninja). Distinct PoE1 and PoE2 identities map to `Game` in the
  model.
- **R10 (testing, CI, packaging)**: insta snapshots, a fuzz job on nightly (scheduled, not
  per PR), the data-bundle release channel with checksums or signatures, and a
  third-party data NOTICE separate from the MIT/Apache license. CI must never hit live GGG
  endpoints. Use recorded fixtures only.
- **Plan (docs/PLAN.md)**:
  - Task 9 ("parses rarity, base, mods and sockets") should explicitly include advanced
    headers, roll ranges, annotation kinds and `Unparsed` diagnostics.
  - Task 11 needs the R-1 and R-2 decisions before any live access.
  - A data-bundle task is missing between 8 and 9 (`sift-data` builder plus loader). Task 9
    depends on it.

## 8. Sources

GGG (fetched 2026-12-21):
- Developer docs overview, policy, guidelines, errors, rate limits: https://www.pathofexile.com/developer/docs
- Authorization (OAuth 2.1, client types, scopes): https://www.pathofexile.com/developer/docs/authorization
- API reference (leagues, currency exchange, endgame castles): https://www.pathofexile.com/developer/docs/reference
- Data exports: https://www.pathofexile.com/developer/docs/data
- Changelog (3.26 to PoE2 1.0.0): https://www.pathofexile.com/developer/docs/changelog
- Terms of Use, section 7 restrictions, Website APIs clause (last updated November 2026): https://www.pathofexile.com/legal/terms-of-use-and-privacy-policy
- Trade data endpoints (live GETs, headers recorded): `https://www.pathofexile.com/api/trade{,2}/data/{leagues,stats,static,filters,items}`
- POESESSID warning thread: https://www.pathofexile.com/forum/view-thread/3328601
- Tree exports: https://github.com/grindinggear/skilltree-export, https://github.com/grindinggear/atlastree-export, https://github.com/grindinggear/poe2-skilltree-export

Reference code (read-only):
- Scalpel (AGPL-3.0, fork at commit 7226e48): `src/main/trade/clipboard.ts`, `advanced-copy.ts`, `trade.ts`, `rate-limiter.ts`, `leagues.ts`, `stat-matcher/{pattern,mod-matcher,stats-cache}.ts`, `src/shared/endpoints.ts`, `packages/item-data/README.md`; issue https://github.com/scalpelpoe/scalpel/issues/560
- Awakened PoE Trade (MIT), commit 038ff62 (2026-11-30): https://github.com/SnosMe/awakened-poe-trade, `renderer/src/parser/{Parser,stat-translations,magic-name}.ts`, `renderer/src/web/price-check/trade/{pathofexile-trade,pathofexile-bulk,Cache,RateLimiter,common}.ts`, `main/src/proxy.ts`
- Exiled Exchange 2 (MIT), commit a025aeb (2026-12-17): https://github.com/Kvan7/Exiled-Exchange-2, `renderer/src/parser/*`, `renderer/specs/Parser/items.ts`, `renderer/src/web/background/Prices.ts`, `dataParser/data/vendor/config.json`, `dataParser/src/providers/{game_api,trade_api}.py`, `dataParser/src/constants/urls.py`

Data sources:
- repoe-fork: https://github.com/repoe-fork/repoe-fork (LICENSE.md, README), https://repoe-fork.github.io/ , https://repoe-fork.github.io/poe2/ (`stat_translations/stat_descriptions.min.json`, `tablet_stat_descriptions.json` inspected)
- brather1ng/RePoE: https://github.com/brather1ng/RePoE ; lvlvllvlvllvlvl/RePoE (archived): https://github.com/lvlvllvlvllvlvl/RePoE
- pathofexile-dat 16.1.1: https://www.npmjs.com/package/pathofexile-dat ; poe-dat-viewer: https://github.com/SnosMe/poe-dat-viewer
- dat-schema: https://github.com/poe-tool-dev/dat-schema
- PyPoE (GPL-3.0): https://github.com/Project-Path-of-Exile-Wiki/PyPoE
- Path of Building: https://github.com/PathOfBuildingCommunity/PathOfBuilding , https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2

Pricing:
- poe.ninja endpoints (live GETs): `https://poe.ninja/poe1/api/economy/current/dense/overviews?league=Standard`, `https://poe.ninja/poe2/api/economy/exchange/current/overview?league=Standard&type=Currency`; docs page (challenged to scripts, content via search snippets only): https://poe.ninja/docs/api
- GGG Currency Exchange: `https://web.poecdn.com/api/currency-exchange[/realm][/id]` (docs reference)
- poe2scout: https://github.com/poe2scout/poe2scout , https://poe2scout.com/api/swagger
- poe.watch: https://poe.watch , https://api.poe.watch/leagues
- wraeclast.cards: https://wraeclast.cards/data/drop-rates/index.json ; repo https://github.com/navali-creations/wraeclast-cards
- poe.re / poe2.re: https://poe.re , https://poe2.re
- poeprices.info: https://www.poeprices.info

Rust crates (crates.io API, 2026-12-21): aho-corasick 1.1.5, regex-automata 0.4.19, regex 1.13.2, rkyv 0.8.18, postcard 1.2.0, bitcode 0.6.9, bincode 3.0.0 (tombstone; RUSTSEC-2025-0141 https://rustsec.org/advisories/RUSTSEC-2025-0141), reqwest 0.13.5, governor 0.10.4, tokio 1.55.0, serde 1.0.230, serde_json 1.0.157, moka 0.12.16, insta 1.49.0, libfuzzer-sys 0.4.13, cargo-fuzz 0.13.2, bolero 0.13.7, arbitrary 1.5.0, rusqlite 0.44.0, zstd 0.14.5, compact_str 0.10.0, smol_str 0.3.7, phf 0.14.0, keyring 4.2.0, oauth2 5.0.0.

Experiment: `/private/tmp/sift-research-r7/statkey` (Rust 1.100.0, release build, postcard 1.2.0, serde_json 1.0.157), inputs `trade2_data_stats.json` and `trade_data_stats.json` fetched 2026-12-21.
