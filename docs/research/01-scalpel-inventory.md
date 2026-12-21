# R1: Scalpel feature inventory and domain architecture

Research track R1 for Sift. Date: 2026-12-21. Author: research subagent (Claude Opus 5.5).

Reference snapshot: the fork's `main` at `7226e48` (2026-12-07, version `1.0.8-rc3`, upstream main plus Linux desktop PRs #665 and #695). Upstream `scalpelpoe/scalpel` `main` has since moved 41 commits ahead (releases `v1.0.9` on 2026-12-14 and `v1.1.0-rc3` on 2026-12-19); the relevant deltas are listed in Findings 2.1. All Scalpel citations are paths relative to the fork checkout. Scalpel is AGPL-3.0: nothing here is meant to be copied, only described.

## 1. Summary

1. **Make the core loop "hover, copy, parse, show filter verdict and price" and treat the filter verdict as part of it.** Scalpel's main hotkey shows which loot filter block matches the hovered item (`src/main/evaluation.ts:84`); price check is the second hotkey. Read-only filter matching needs the filter parser that the plan already schedules (thread 15), so pull a read-only matcher forward to Gate 2 and keep editing later.
2. **Pass an explicit `GameContext` (PoE1 or PoE2, league, client language) into every parse, match and query call, and run both games in one process.** Scalpel reads a process-global `getPoeVersion()` inside the parser (`src/main/trade/clipboard.ts:6-18`), and its game switch relaunches the app or invalidates caches by hand.
3. **Build the stat matching on an offline, versioned stat database generated at build time, the way Awakened PoE Trade (MIT) does, rather than fuzzy-matching English clipboard text against `/data/stats` at runtime the way Scalpel does.** Price-check accuracy accounts for roughly 120 of 559 upstream issues. Hand-written remaps (`src/main/trade/stat-exceptions.ts`, `DIRECT_MOD_MAPPINGS` in `stat-matcher/mod-matcher.ts`) are how Scalpel absorbs the misses.
4. **Use one process and one GPU surface per output, not one window per feature.** Scalpel has 11 renderer HTML entry points (`src/renderer/*.html`) plus one window per plugin overlay. Sift should composite its panels (price card, cheat sheet, radial menu, regex remote) inside a single overlay surface per monitor.
5. **Port the good mechanisms without the code:** the clipboard borrow refcount with watchdog, the advanced-copy probe, the header-synced proactive rate limiter, 429 classification (GGG limit, Cloudflare challenge, edge block), cookie-less anonymous trade requests, privacy-safe breadcrumbs, and the platform layer's capability traits (`compositorFocus`, `windowLocal`). APT's rate limiter is MIT, so Sift can port that one directly with attribution.
6. **Do not copy Scalpel's plugin model.** Plugins run in the overlay renderer realm next to the full `window.api` IPC bridge (`src/preload/index.ts:1148`, `src/renderer/src/plugins/import-plugin-module.ts:8`, `sandbox: false` at `src/main/overlay.ts:478`), so they are effectively unsandboxed. For Sift: a versioned, capability-scoped API, most likely WASM components with a declarative UI schema, designed now and shipped after parity.
7. **Make filter editing lossless and durable from day one:** a concrete-syntax filter document, atomic writes (temp file plus rename), a persisted undo journal, and intent-based replay for online (FilterBlade) filters. Scalpel writes in place with `writeFileSync` (`src/main/filter/writer.ts:81`) and keeps 30 in-memory snapshots (`src/main/history.ts:10`).
8. **Prioritized backlog:** P0 core loop (capture, parse, filter verdict, price check with trade and poe.ninja, league data). P1 parity (filter editor with online sync, regex generator, economy audit, chat macros, client log and zones, profiles, cheat sheets). P2 differentiators (multi-language client parsing, map and item danger checks, smart defaults, plugin API, stash scroll). Each item maps to platform capabilities in Findings 2.8.
9. **Licensing gates:** poe.re regex data has its own license that requires permission above about 1,000 users and forbids cloning poe.re (`veiset/poe-vendor-string` `DATA-LICENSE.md`). APT and EE2 are MIT, so their parsers, rate limiter and data pipelines can be studied and ported with attribution. Upstream Scalpel declined to relicense to MIT (issue #641, maintainer: "Sticking with agpl for now").
10. **Trade login needs a native answer.** Scalpel opens an Electron `BrowserWindow` on `pathofexile.com/login` and injects the resulting `POESESSID` (`src/main/handlers/trade.ts:303`, `src/main/trade/trade.ts:459-500`). Sift has no embedded browser, so R7 should choose between a `wry` login window, a pasted session id, and official OAuth before thread 11.

## 2. Findings

### 2.1 Scope, size and method

Verified sizes (lines of TS/TSX/JS, tests included):

| Area | Lines | Files |
|---|---:|---:|
| `src/main` (Electron main process) | 74,084 | 406 |
| of which `src/main/trade` (parse, match, query, prices) | 32,902 | 105 |
| `src/renderer/src/features` | 38,226 | 277 |
| of which `features/regex` | 16,580 | 106 |
| `src/shared` (contracts, data, theme) | 19,868 | 168 |
| `packages/platform` (OS integration) | 16,089 | 143 |
| `packages/stream-viewer` + `stream-contract` | 6,302 | 106 |
| `src/plugin-sdk` | 1,340 | 18 |

There are 415 test files and no `TODO`/`FIXME` markers in the source; the maintainer tracks work as GitHub issues. The single biggest test is `src/main/trade/stat-matcher.test.ts` (7,600 lines), which shows where the bug pressure sits.

Method: I read source, tests, docs and git history in the fork; listed all 559 upstream issues (#1 to #717) and 142 PRs with `gh`; read the significant issues; and checked APT and EE2 repos plus crate versions on crates.io. I built and ran nothing.

Upstream deltas after the snapshot that matter for Sift (from `gh api repos/scalpelpoe/scalpel/compare/7226e48...main`):

- PoE2 1.0 launched with the "Conquerors of Wraeclast" league, which brought new item classes and exchange ids.
- PoE2 browser trade links moved to `https://pathofexile2.com/trade/search/poe2/<league>/<query>` (PR #703). The PR notes that the official site now calls `pathofexile2.com/api/trade/...`, while the legacy `www.pathofexile.com/api/trade2/...` still answered. Anonymous `/api/trade/data/leagues` on the new host returned 401. This is time-critical input for R7.
- Hotkeys now resolve through the active keyboard layout (PR #708, fixing issue #708).
- New in v1.1.0: a buyout currency chip, rotating PoE2 divine rates, Turkish localization, and "remember filters for recently adjusted items".

### 2.2 Feature summary matrix

Capability codes used in the matrix and backlog:

- **WT**: game window tracking (bounds, focus, attach)
- **OV**: overlay surface (transparent, always on top, click-through with input regions)
- **HK**: global, game-scoped hotkeys
- **INJ**: key injection (Ctrl+C, Ctrl+Alt+C, Enter, Ctrl+F, paste)
- **CB**: clipboard read, write and preserve
- **CAP**: game frame capture
- **CUR**: cursor position or warp
- **HOOK**: low-level input hook (wheel, held keys, mouse buttons)
- **FS**: file watching (Client.txt, filters, game config)
- **WEB**: open an external browser
- **AUTH**: login or session capture
- **NET**: HTTP

Sizes assume one experienced developer: S is under a week, M is 1 to 2 weeks, L is 3 to 6 weeks, XL is more than 6 weeks.

| # | Feature | Games | Trigger | Data / APIs | Persistence | Capabilities | Size |
|---|---|---|---|---|---|---|---|
| 1 | Item capture (copy from game) | 1, 2 | Hotkeys (default Ctrl+D, Ctrl+A) | Game clipboard text | none | HK, INJ, CB, WT | M |
| 2 | Item parser | 1, 2 | Capture | Item classes, base types, filter-discovered bases | none | none | L |
| 3 | Filter verdict ("which block shows this item") | 1, 2 | Main hotkey | Loaded `.filter` | Filter path per profile | as #1 | M |
| 4 | Price check: stat filters and trade search | 1, 2 | Price check hotkey | `/api/trade{,2}/data/stats`, `/search`, `/fetch` | Search settings | as #1, NET | XL |
| 5 | Bulk exchange | 1, 2 | Auto for eligible items | `/api/trade{,2}/exchange`, bulk id tables | none | NET | M |
| 6 | Pricing sources (poe.ninja, EE2 proxy) | 1, 2 | Background refresh | poe.ninja dense overviews, PoE2 exchange, EE2 proxy, stash history | Memory cache | NET | M |
| 7 | Smart defaults ("learning") | 1, 2 | Each price check session | Local observations | Counter store on disk | none | M |
| 8 | Trade actions (whisper, visit hideout) | 1, 2 | Click on listing | Trade site endpoints with `POESESSID` | Session cookie | AUTH, NET | M |
| 9 | Filter editor (tiers, visibility, actions, sounds, thresholds) | 1, 2 | Overlay UI | `.filter` file | File, 30 in-memory undo snapshots | FS, INJ (reload) | XL |
| 10 | Checkpoints (filter versions) | 1, 2 | UI | `.filter` copies | `userData` | none | S |
| 11 | Online filter sync (FilterBlade) | 1, 2 | 5 s poll of `OnlineFilters` | Game-downloaded online filters | Intent log | FS, INJ (`/itemfilter`) | L |
| 12 | Economy audit (bulk retier) | 1, 2 | Hotkey or UI | poe.ninja plus filter tiers | Filter file | NET | L |
| 13 | Regex generator (maps, waystones, tablets, relics, flasks, vendor, beasts, items, custom) | 1, 2 (per tool) | UI, macros, Regex Remote | poe.re data snapshots, trade for map/tablet search | Presets per profile | INJ, CB | XL |
| 14 | Regex Remote (mini pad beside the stash) | 1, 2 | App macro | Presets | Anchor | OV, CAP (panel detect), INJ | M |
| 15 | Div card explorer | 1 | Tab | wraeclast.cards weights, maps-of-exile data, ninja | none | NET | M |
| 16 | Dust explorer | 1 | Tab | Dust values (from deronek/poe-disenchant-tool, MIT), ninja | none | NET | S |
| 17 | Socket recolor (chromatic calculator) | 1 | Tab, item | Formula | none | none | S |
| 18 | Cheat sheets (prefabs, user images, zone-aware) | 1, 2 | Hotkeys, zone change | Image files, prefab packs from GitHub raw | Per profile | OV, FS (Client.txt) | M |
| 19 | Pinned zone panel | 1, 2 | Zone change | Zone data | Setting | OV | S |
| 20 | Chat macros | 1, 2 | User hotkeys | none | Settings | HK, INJ, CB | S |
| 21 | App macros (open view, paste regex, wiki, PoEDB, audit, plugin actions) | 1, 2 | User hotkeys | none | Settings | HK, INJ, WEB | S |
| 22 | Radial menu | 1, 2 | Hotkey hold | Slice config | Settings | OV, CUR, CAP (backdrop), HK | M |
| 23 | Art mode / whiteboard | 1, 2 | App macro | Images, shapes | Board snapshots | OV, CB (images) | L |
| 24 | Scalpel Stream (Twitch gear panel) | 2 (PoE1 partial) | Settings, macro | Scalpel stream Worker API, ExileCompass, ninja | Token, settings | NET, CB | L |
| 25 | Screen capture and panel detection | 1, 2 | On demand | Game frame pixels | none | CAP | M |
| 26 | Client log tracking (zone, area level) | 1, 2 | `Client.txt` tail, 500 ms poll | Game log | none | FS | S |
| 27 | Profiles (per game: filter, league, cheat sheets, regex) | 1, 2 | UI, game detection | none | `electron-store` plus profile store | none | M |
| 28 | Game switching | 1, 2 | Focus change to the other game | Window titles | Last profile per game | WT | M |
| 29 | Wiki, PoEDB, ninja, Craft of Exile links | 1, 2 | Macro, buttons | URL builders | none | WEB | S |
| 30 | Plugins (tabs, overlays, hotkeys, registry) | 1, 2 | Startup, UI | GitHub releases plus registry JSON with SHA-256 | `userData/plugins` | all, via host | XL |
| 31 | Themes (palette presets plus custom) | 1, 2 | Settings | none | Settings | none | S |
| 32 | UI i18n (en, es, de; tr upstream) | 1, 2 | Settings | `messages/*.json` | Settings | none | M |
| 33 | Auto-update with channels and bricked-release list | n/a | 60 s poll | GitHub releases API, raw `manifest.json` | Install dir | NET | M |
| 34 | Onboarding wizard (app window) | n/a | First run | none | Settings | FS (filter dir) | M |
| 35 | Settings tabs (General, Filter, Price check, Macros, Cheat sheets, View, Platform, Plugins, Developer, FAQ, Stream) | n/a | UI | none | Settings | none | L |
| 36 | Stash tab scroll (modifier plus wheel switches tabs) | 1, 2 | Wheel with modifier | none | Settings | HOOK, INJ | S |
| 37 | Wheel click (wheel notch becomes a left click) | 1, 2 (Windows only) | Lock key toggled | none | Settings | HOOK, INJ | S |
| 38 | Game config editor (plugin API) | 1, 2 | Plugin | `production_Config.ini` | Backup file | FS | S |
| 39 | Media session ("now playing", plugin API) | n/a | Plugin | Windows SMTC | none | OS media API | S |
| 40 | Diagnostics and bug reports | n/a | UI, crash | Local logs, Crashpad minidumps | `userData/diagnostics` | none | M |
| 41 | Unique tracker and scrying orb, beast, skill price helpers | 1 | Price check | ninja, trade | none | NET | M |
| 42 | Remote data manifest (ninja league slugs, PoE2 categories, tier data, premium mods) | 1, 2 | Startup | `raw.githubusercontent.com` JSON | Cache | NET | S |

### 2.3 Per-feature notes

#### Price checking domain

**Item capture (#1).** The flow lives in `src/main/evaluation.ts:245`:

1. Borrow the clipboard through a refcounted snapshot.
2. Focus the game if an overlay has focus.
3. Clear the clipboard and send Ctrl+C, adding Alt when the advanced-copy tracker says this client still needs it.
4. Poll three times at 50 ms (`:217`).
5. If that misses, retry once for windowed mode, polling ten times.
6. If a modded item came back without advanced headers, probe once with Ctrl+Alt+C (`:285`).
7. Restore the clipboard in `finally`.

After three consecutive failures on a non-elevated process, Scalpel shows an "elevation hint", because a game running as administrator blocks injection on Windows (`:297`). The clipboard borrow nests and force-releases after 10 s (`src/main/clipboard-preserve.ts:14`); it exists because of a real bug where a price check landed inside a chat paste (issue #562). Edge cases worth copying as tests: clipboard owned by another app, a game that never answers, the user holding modifiers (stuck keys, issues #370, #540, #152), equipped items (#338), and layouts other than US (#708).

**Item parser (#2).** `parseItemText` is one function of roughly 670 lines (`src/main/trade/clipboard.ts:195-869`). It matches English headers only (`Item Class:`, `Rarity:` at `:221-222`), learns base types from the game's class sheet plus base types found in the loaded filter (`registerFilterBaseTypes`), and reads the current game from global state. Covered item families include gems, heist contracts and blueprints, logbooks, Chronicle of Atzoatl, maps, charts, scrying orbs, mercenary warrants, inscribed ultimatums, timeless jewels, veiled mods, Foulborn, eldritch implicits, PoE2 runes, Exceptional and Superior bases, and unidentified uniques with candidate lists. Upstream fixed PoE2 gem copies that omit the `Item Class` line after the snapshot, which shows clipboard formats drift with game patches. The parser is R7's lane; for R1 the key facts are that it is English-only, uses global state, and is fixture-tested (`clipboard.test.ts` is 2,826 lines).

**Stat matching and query building (#4).** `matchItemMods` (`src/main/trade/stat-matcher/index.ts:58`) derives a context and then runs about 35 producers in a fixed order: implicits, explicits, relics, tablets, runes, pseudo accumulation, defenses with quality normalised to 20%, base percentile, weapon DPS, imbues, enchants, sockets, base type, gems, heist, stored experience, veiled, ultimatum, logbook, Atzoatl, maps, charts, scrying orb, mercenary warrants, and so on. After that come unique overrides (`producers/apply-overrides.ts`) and post-processors (Mageblood, inscribed ultimatum).

Each mod line is matched against the trade API's `/data/stats` list, which is downloaded at runtime with a 30 s timeout and in-flight deduplication (`stats-cache.ts:29`). Matching converts stat text to regex patterns, generates text variants (`text-variants.ts`), and caches results keyed on the stat array identity. Misses are handled by hand-written direct mappings, blocked ids, and id remaps.

The producer pattern is a good decomposition and worth reproducing as a Rust trait over item domains. The text-matching core is the weak point (see Recommendation R3).

**Trade client and rate limiting (#4, #5).** The limiter is a token-bucket mirror ported from APT's `RateLimiter.ts`, attributed in the header (`src/main/trade/rate-limiter.ts:1-15`). It waits proactively across every bucket the server advertises, re-syncs from `x-rate-limit-rules` and the `-state` headers after each response, and keeps separate categories for search, fetch and exchange.

On a 429 (`trade.ts:560-610`), Scalpel tells three cases apart: a GGG limit (rate headers present), a Cloudflare challenge (`cf-mitigated: challenge`, or no headers and no `Retry-After`), and an edge block (`Retry-After` without GGG headers). Waiting helps only in the first and third cases. Other details:

- Requests deliberately send no cookies. GGG sets an anonymous `POESESSID`, and Cloudflare challenges `/api/trade2` requests that echo it (issue #429).
- A logged-in session id is attached by hand only when present.
- Requests time out after 15 s (`:509`) and retry twice.
- Penalties of 10 s or longer are broadcast to the UI.

All of this is directly applicable to Sift's reqwest client and should be encoded as fixture tests.

**Bulk exchange (#5).** Items listed in per-game bulk id tables (`src/shared/data/trade/bulk-exchange-ids-poe{1,2}.json`), and eligible according to `bulk-exchange-eligibility.ts`, go to the exchange endpoint instead of search. Edge cases: vials and some uniques are not on the exchange (issues #550, #551), and unique relics should never be priced in bulk (#600).

**Pricing sources (#6).** PoE1 uses the poe.ninja dense overviews endpoint. PoE2 uses ninja's exchange overview converted to chaos equivalents, preferring the EE2 proxy (`api.exiledexchange2.dev/proxy`, a best-effort favor from EE2's author) with direct ninja as fallback. Stash overview and history feed the beasts regex and price graphs. Undocumented ninja exchange details provide volume and history (`src/shared/endpoints.ts`). League slugs and PoE2 category maps come from a remote `manifest.json` on GitHub raw, so the app can be fixed without a release. Ninja endpoints are undocumented and have changed before (issues #60, #67, #68).

**Smart defaults (#7, `src/main/learning`).** This records which stat chips the user leaves enabled per item context. Contexts form a back-off ladder from global to rarity, item class, archetype (armour str/dex/int, weapon 1h/2h attack/caster, jewel subtype) and unique name. Each counter decays with a 7-week half-life (`decay.ts:6`). Decisions blend the ladder with a shipped prior (prior strength 2, priors 0.6/0.4), in "eager" (pivot 0.5, margin 0.05, two observations) or "conservative" (0.7/0.3, five observations) mode (`shrinkage.ts:4-15`). Users can pin manual overrides. The design is sound and small (about 1,100 lines with tests). Sift can reimplement the idea from this description. The constants are tuning choices, not protected expression, but Sift should derive its own values.

**Trade actions and login (#8).** "Whisper" and "visit hideout" call the trade site's action endpoints with the user's session. Login opens an 800x700 `BrowserWindow` on `/login`, suppresses the page title so the overlay does not attach to it (the page title is "Path of Exile", issue #131), and closes on navigation to `/my-account`. Known issues: the login does not persist (#462, open), private leagues need a logout and login (#290, open), and travel to hideout was unreliable until upstream PR #707.

#### Filter domain

**Filter document (#9).** The parser (`src/main/filter/parser.ts`, 199 lines) produces blocks with conditions, actions, `Continue`, line ranges, comments, and a `TierTag` read from NeverSink/FilterBlade comments (`$type->X $tier->Y`, `:14`). Writes splice raw lines and preserve the original line endings (`FilterFile.eol`). However, every write is a direct `writeFileSync` on the live file (`writer.ts:81, 152, 222, 259, 305, 431, 521, 534`), so a crash mid-write corrupts the filter. Undo keeps 30 whole-file snapshots in memory (`history.ts:10`), which are lost on restart.

Features: tier navigator, block editor (colours, sizes, sounds including custom sound files, minimap icons, beams), stack size, quality and memory-strand breakpoints (`evaluation.ts:84-120`), move or remove a base type between tiers with a removal plan, show/hide, and "reload filter in game" by injecting the `/itemfilter` command (`hotkeys.ts:1146`).

Pain points:

- Retiering is confusing (#59, #115, #419, #585).
- Sound dropdowns broke the overlay (#236, #242).
- Emptying a tier broke it (#178).
- Strange matching with Mahuxotl's Machination and flasks (#595, open).

**Online filter sync (#11).** The game downloads FilterBlade online filters into `OnlineFilters/`. Scalpel polls that folder every 5 s, reading and MD5-hashing every file (`src/main/online-sync.ts:99`). Local edits are recorded as typed intents keyed by tier tag (`filter/intents.ts`: move, remove or add a base type, set visibility, set a threshold, set an action). When the upstream filter changes, the intents are replayed onto the fresh copy with conflict reporting (`intent-replay.ts`, keep mine or take upstream). Users edit the online filter in FilterBlade as usual and get local edits on top. This is the right model; Sift should keep it and add property tests (the README admits replay still breaks blocks sometimes).

**Economy audit (#12).** This bulk-retiers the filter's currency-like tiers from poe.ninja prices with threshold sliders. Price fixers distort it (#187), and it shows PoE2 unit labels wrongly (#401).

#### Regex domain (#13, #14)

The largest renderer feature at 16.6k lines. There are per-tool generators (maps, waystones, tablets, relics, flasks, vendor PoE1/PoE2, beasts with live ninja pricing, items, custom) that build the game's 50-character (PoE1) or 250-character (PoE2) stash search strings. Presets are saved per profile and tagged, and can be pasted by macro or by the Regex Remote pad, which docks next to the stash using pixel-based panel detection.

The data comes from data.poe.re snapshots synced with SHA-256 verification and stable selection ids (`scripts/sync-poe-re-data.js:1-20`). **Licensing:** the poe.re code is AGPL-3.0 and its data is under `DATA-LICENSE.md`: free for small tools under about 1,000 users, permission needed above that or for paid tools, credit and a User-Agent required, and copies of poe.re not allowed. Sift must either get permission, generate its own token data from RePoE-style game data, or limit itself to a user-driven custom regex builder.

#### PoE1-only economy tools (#15 to #17)

- **Div card explorer:** expected value per map from card weights (wraeclast.cards, maps-of-exile) and live prices. Price fixers skew it (#187).
- **Dust explorer:** a disenchant-value table from deronek/poe-disenchant-tool (MIT).
- **Socket recolor:** chromatic orb versus Vorici bench cost maths (`chromatic-math.ts`).

All three are small, self-contained and good later differentiator candidates. They need only NET and UI.

#### Overlay utilities

- **Cheat sheets (#18):** images by category, imported from prefab packs fetched from GitHub raw, shown by hotkey or automatically per zone area code from Client.txt. Pinned cheat sheets in town block clicks (#464).
- **Pinned zone (#19):** a small always-visible zone panel.
- **Radial menu (#22):** a hold-to-open ring of app macros with a captured, dimmed backdrop. It needs cursor position (game-relative), cursor warp, and screen capture.
- **Art mode / whiteboard (#23):** a Konva canvas with tools (shapes, text, images, ruler), snapshots and a snap canvas. Aimed at streamers. The cost is high (7.8k lines) and the value niche.
- **Scalpel Stream (#24):** publishes the streamer's gear as a validated `StreamSnapshot` to a Cloudflare Worker that serves a Twitch extension. The contract is shared across three parties (`packages/stream-contract/README.md`), and item art must come from `web.poecdn.com`. Treat it as a separate product. Sift should not commit to it early.

#### Input macros

- **Chat macros (#20):** a hotkey sends a chat command via clipboard paste plus Enter, optionally auto-submitted and scoped to a game. Bugs: a macro added in the PoE2 profile lands in PoE1 (#495, open), and a Ctrl+A hotkey clashes with macros (#151).
- **App macros (#21):** stringly-typed actions dispatched in `src/main/index.ts:513-615` (`pasteRegex`, `useSavedRegex`, `toggleWhiteboard`, `toggleRegexRemote`, `openWiki`, `openPoeDb`, `openAudit`, `plugin:*`, `plugin-overlay:*`, the radial macro).
- **Stash scroll (#36):** modifier plus wheel switches stash tabs. APT offers the same feature.
- **Wheel click (#37):** while CapsLock or ScrollLock is on, each wheel notch becomes a left click, for Ctrl+click stash sorting. It is Windows-only, runs a hook in a worker thread, and is opt-in. **Policy risk:** GGG's rule is one server action per keypress. One notch producing one click is arguably compliant, but Sift should get a policy reading before shipping anything like it.

#### Game integration

- **Client log (#26):** tails `Client.txt` with `fs.watchFile` at 500 ms (`watcher.ts:3`) and parses only `Generating level N area "CODE"` (`parse-client-log.ts:3`). It resolves the path per OS and Steam layout, including Proton prefixes (`path-resolver.ts`). Sift can parse more: login, trade whispers, deaths, and AFK state are standard in other tools.
- **Profiles (#27):** schema version 1 (`src/shared/contracts/profiles.ts`) with a filter path and directory, league, trade price option, cheat sheets and regex presets per profile, plus a last-used profile per game. Machine-local settings (platform backends, radial menu, plugin anchors) stay top-level on purpose.
- **Game switching (#28):** detected from the focused window title. It used to prompt and relaunch (`src/main/game-switch.ts`); an in-process "multi-window" switch is now always on (`src/main/experimental/feature-gates.ts`), but it needs explicit cache invalidation everywhere (`invalidateClipboardCaches`, `clearLastEvaluatedItem`). PLUGINS.md still says plugins do not survive a game switch (`PLUGINS.md:883`).

#### Platform and app shell

- **Screen capture and panel detection (#25):** a one-shot frame capture. Fixed sample patches in a 3840x2160 reference frame, scaled by height, are fuzzy-matched against RGB ranges to vote whether the left and right panels (inventory, stash) are open (`src/main/panel-detection/match.ts`). It is used to place the Regex Remote and overlays away from open panels. The approach is resolution-agnostic but depends on game UI scale and HUD changes.
- **Themes (#31):** colour palettes only (Navy and Gold, Mono, Charcoal, Steam 2026, Steam 2003, custom) in `src/shared/theme/presets.ts`. There is no artwork or texture system, which is where Sift's design ambition clearly exceeds Scalpel (R9).
- **i18n (#32):** Paraglide with en/es/de (458 lines each), so UI strings are only partly covered. Upstream added Turkish. Game-client language is English only.
- **Updates (#33):** polls `api.github.com/repos/scalpelpoe/scalpel/releases/latest` every 60 s (`src/main/update/updater.ts:24, 402`). That is 60 requests per hour, exactly GitHub's unauthenticated per-IP limit, so updates and other GitHub calls compete for the same budget. Install swaps `app.asar` through a script between exit and relaunch. Bitdefender flagged the helper script (#448), and two releases bricked auto-update, hence `bricked-releases.json`.
- **Diagnostics (#40):** breadcrumbs that hash item text instead of logging it (`evaluation.ts` `clipboardSummary`), secret redaction (`diagnostics.ts:99`), local Crashpad minidumps, and a bug report bundle. This is a good baseline that Sift should match with `tracing`.
- **Platform settings:** a Linux-only tab where users pick the display mode (X11 or Wayland), windowing (overlay or regular window), input backend (ydotool, wtype, uiohook, compositor keyboard), clipboard backend and shortcut backend (evdev or GlobalShortcuts portal), plus game title identity strings (README "Linux game window identity"). The number of options reflects how varied Linux setups are. Sift should auto-probe and only expose overrides.

### 2.4 Domain architecture

**Process split.** One Electron main process owns all domain logic (parse, match, trade, filter, learning, plugins management, platform). Renderers are React views. One shared preload exposes a single `window.api` object of about 150 `ipcRenderer.invoke` and `on` wrappers (`src/preload/index.ts`, 1,154 lines). Domain state is pushed to renderers as events (`overlay-data`, `price-check`, `zone-changed`, and so on). There are 11 renderer entry points: `index.html` (main overlay), `app.html` (settings and onboarding), cheat sheet grid and preview, pinned zone, radial menu, regex remote, whiteboard, secondary overlay canvas, plugin overlay, and plugin annotation overlay. Each live `BrowserWindow` is a Chromium renderer process.

**IPC contracts.** `src/shared/contracts/ipc.ts` names about 200 channels as string constants grouped by domain. Payload types are TypeScript-only, so nothing validates them at runtime (zod is used only in `src/main/stream`). Some preload calls still use literal strings instead of the constants (for example `'get-manifest'`, `'set-setting'`). Typing is end to end at compile time but unchecked at runtime. For Sift this layer disappears: domain and UI share a process and communicate through Rust enums (Iced messages, async tasks). Only the plugin boundary needs a serialised, versioned contract.

**State management.** Main-process state is module-level `let` variables (for example `lastEvaluatedItem`, `hotkeyProcessing` and `storeRef` in `evaluation.ts`; `statEntries` in `stats-cache.ts`; the current filter in `filter-state.ts`) plus `electron-store` for settings. Renderer state is mostly React local state and context; zustand appears only in the whiteboard. Module singletons make ordering and game switching fragile, which is why explicit `invalidate*` and `_reset*ForTests` hooks exist across the codebase.

**Settings schema and migration.** `AppSettings` is one flat interface with about 70 keys (`src/shared/contracts/settings.ts`) and a defaults object in `src/main/index.ts`. Migrations are ad hoc functions (`radial-scale-migration.ts`, `regex-macro-migration.ts`, a profile `schemaVersion: 1`, and `LegacyAppSettings` for pre-profile keys). There is no global schema version or migration registry. Sift should version its settings file, with numbered migrations tested against stored fixtures.

**Game data pipeline.** Build-time scripts in `scripts/` generate committed JSON or TS:

- Tier data from RePoE-fork (`build-tier-data.js`, joining `mods_by_base.json`, `mods.json` and `base_items.json`).
- Item classes, defence bounds and vestigial mods.
- Regex vendor data from data.poe.re.
- Div map drops from maps-of-exile and wraeclast.cards.
- Dust values from deronek.
- Prefab packs.
- Item icon URL maps (`packages/item-data`, image URLs on `web.poecdn.com`, no images shipped).

At runtime the app fetches trade `/data/stats` and leagues, poe.ninja, and remote JSON manifests (tier data, premium mods, endgame filter support, league slugs) from GitHub raw with HTTPS but no signature. The split between build-time snapshots and runtime overrides is sound. Sift should add signatures or pinned hashes for remote data and a content-addressed cache.

**Caching.** Caches are in memory and keyed on array identity (stat text map, match results), with in-flight deduplication, a periodic stats refresh, an icon cache, and a "recently adjusted items" filter memory (upstream v1.1). None of it persists across restarts except settings and learning counters, so the multi-megabyte stats payload is downloaded again on every launch (`stats-cache.ts:26-29` comments).

**Error handling.** Native listeners are wrapped (`guardNativeListener`) because an exception thrown from a uiohook or overlay callback triggers `napi_fatal_error` and aborts the process (`src/main/index.ts:5-12`). Diagnostics are recorded per subsystem. Trade errors are classified for the UI (timeout, rate-limited, challenged, edge-blocked). A Rust implementation removes the N-API abort class entirely but must replace it with panic isolation at FFI and plugin boundaries.

**Platform layer.** `packages/platform` exposes one `Platform` object per process (`src/types.ts:249`) with `input`, `shortcuts`, `clipboard`, `capture`, `cursor`, `windowTracker` and `isElevated`, plus traits: `compositorFocus` means the compositor owns focus and stacking, so overlays hide by unmapping; `windowLocal` means a regular focusable window. Backends are `windows`, `macos`, `x11`, `layer-shell`, `kwin-layer-shell`, `hyprland` and `window`, and import layering is enforced by a test and a script (`packages/platform/README.md`). This is the best-designed part of Scalpel and maps naturally to Rust traits plus capability flags. R3, R4 and R5 own the details.

**Plugin API surface and sandboxing.** The API is `ScalpelPluginContext` (`PLUGINS.md:64-200`): game state and change events, log lines, tabs, hotkeys, overlay windows (window or annotation mode), `copyAndEvaluateItem`, namespaced storage, game config read and write with backup, filter read and `moveBaseTypes` guarded by a revision string, prices, media session, game capture, cursor, `fetch` and `openExternal`. The manifest has an id regex, a host version range, and game gating. Installs come from GitHub release assets verified against a SHA-256 pinned in a curated registry. Plugins can also auto-update.

The sandbox is nominal. A plugin is an ES module dynamically imported into the overlay renderer, which runs with `sandbox: false` and has `window.api` in the same realm, so a plugin can call any IPC channel, including `setSetting` and filter writes. The "plugin can NOT" list in PLUGINS.md is a convention, not enforcement. Plugins share the overlay's main thread (issue #687 traced background CPU use to the quest tracker plugin) and must not bundle React because the host supplies it through an importmap.

### 2.5 Upstream pain points

Upstream has 559 issues (#1 to #717) and 142 PRs (112 merged). 292 issues were filed in May 2026, of which #30 to #310 are mostly maintainer one-line TODOs imported in bulk (255 of 259 have no comments). Themes were counted by keyword on titles, so buckets overlap and the counts are approximate.

| Theme | Issues (title keywords) | Open | Representative issues |
|---|---:|---:|---|
| Price check accuracy (mods, pseudos, parse) | ~121 | 3 | #61, #76, #79, #335, #344, #363, #382, #440, #471, #544, #557, #564 ("just make all shako mods work once and for all") |
| Filter editor and audit | ~58 | 2 | #59, #115, #178, #236, #242, #419, #585, #595 |
| Hotkeys, stuck keys, layouts | ~36 | 2 | #2, #151, #264 (NumLock and CapsLock toggled off), #370, #476, #540, #708 |
| Regex | ~31 | 0 | #53, #381, #472, #511 |
| Overlay focus, clicks, rendering | ~24 | 4 | #1 and #49 (black game window), #312 (G-Sync turns off), #337 (blurry at 125%), #489, #648 |
| Linux and Wayland | ~17 (29 Linux PRs) | 3 | #310, #425, #489, #493, #614, #632, #639, #658, #709, #711 |
| Windows-specific | ~8 | 2 | #5 (admin), #312, #337, #448 (AV flags updater) |
| Performance and RAM | ~5 | 0 | #687 (background CPU, traced to a plugin), README note on a possible Windows 10 RAM leak |
| UX and layout | ~40 | 4 | #313, #686 (narrow fixed width), #714 (resizable panel), #653 (small fonts), #650 (portable build) |

Qualitative findings:

- **Accuracy is the dominant cost.** The README says broken affixes are "50% of what is wrong with Scalpel". The fix pattern is always another special case in a producer or a remap.
- **Linux overlays are fragile across compositors and Proton versions.** #489 was resolved by the user switching Proton versions, #632 needed geometry fixes on mixed-resolution dual monitors, #709 is a 1.0.9 regression on wlroots with XWayland, and #614 is a Crashpad SIGBUS on every quit. Linux PRs (29) are the largest external contribution theme.
- **Windows overlay side effects (black window, G-Sync turning off) come from a transparent always-on-top window over a fullscreen game.** Neither is resolved upstream. They are R5 risks for Sift too, because a wgpu transparent window has the same compositor interaction.
- **Performance complaints are few, but the architecture (multiple Chromium renderers, unsandboxed plugins on the UI thread) is the root.** Sift's single-process design should set and enforce explicit budgets (R8).
- **UX requests cluster on layout flexibility (width, resizing, pinning, multi-column results) and on making retiering understandable.**

### 2.6 Tech debt Sift should avoid, and where Sift can surpass Scalpel

| Scalpel limitation | Evidence | Sift approach |
|---|---|---|
| Global game state read deep inside parsers and matchers | `clipboard.ts:6-18`, `stat-matcher/index.ts` imports `getPoeVersion` | An explicit `GameContext` argument, with no globals, both games live at once |
| English-only clipboard parsing | `clipboard.ts:221` | Language-tagged stat DB; detect the client language from header lines (APT and EE2 support 4 to 11 languages) |
| Runtime fuzzy text matching against `/data/stats` | `mod-matcher.ts`, `stat-exceptions.ts` | Build-time generated stat translation index (RePoE plus trade stats) with golden tests per patch |
| 11 renderer processes plus plugin windows | `src/renderer/*.html` | One overlay surface per output, internal panel compositor |
| In-place, non-atomic filter writes; in-memory undo | `writer.ts:81`, `history.ts:10` | Temp file plus fsync plus rename; persisted journal; lossless CST |
| Polling: online filters every 5 s with MD5 of every file, Client.txt every 500 ms, GitHub every 60 s | `online-sync.ts:99`, `watcher.ts:3`, `updater.ts:24` | `notify` events with a polling fallback for Wine and network paths; update check at most hourly with ETag |
| Stringly-typed IPC and macro actions | `ipc.ts`, `index.ts:513-615` | Rust enums; serialised schema only at the plugin boundary |
| Ad hoc settings migrations, flat 70-key settings | `settings.ts`, `*-migration.ts` | Versioned, sectioned settings with a migration registry and fixture tests |
| Unsandboxed plugins sharing UI thread and full IPC | `preload/index.ts:1148`, `overlay.ts:478` | Capability-scoped API, isolated runtime (WASM or out of process), resource limits |
| Login via embedded Chromium | `handlers/trade.ts:303` | A decision in R7 (wry webview, pasted session id, or OAuth) |
| Stats payload downloaded again on every launch | `stats-cache.ts` | Persistent content-addressed cache with ETag revalidation |
| Hotkeys by key code ignoring layout (fixed upstream late) | issue #708 | Physical scancodes plus layout-aware labels from the start |
| Stuck modifiers after injection | #370, #540 | An injection state machine that records held modifiers, releases and restores them, and is tested with a fake input backend |
| Updater via ASAR swap scripts flagged by AV | #448 | Signed installers or packages per platform (R10); no script droppers |
| Fixed narrow panel | #686, #714 | Resizable, multi-column layouts as design-system primitives (R9) |

Good Scalpel practices to keep in spirit (described, not copied): clipboard borrow semantics; the advanced-copy probe; header-synced rate limiting and 429 classification; privacy-preserving breadcrumbs; the producer decomposition for stat filters; intent-replay online sync; a remote data manifest to fix league slugs without a release; a bricked-release kill switch; data sync scripts that verify hashes and keep persisted ids stable; and import-layering enforcement in the platform layer.

### 2.7 MIT-licensed related tools

Verified with `gh api repos/...` on 2026-12-21:

| Tool | License | Latest release | Activity | Notes |
|---|---|---|---|---|
| Awakened PoE Trade (SnosMe/awakened-poe-trade) | MIT | v3.30.103 (2026-11-30) | 2,652 stars, pushed 2026-11-30 | PoE1. Electron with a Vue renderer |
| Exiled Exchange 2 (Kvan7/Exiled-Exchange-2) | MIT | v1.0.104 (2026-12-18) | 1,359 stars, pushed 2026-12-18 | PoE2 fork of APT |

APT and EE2 features Scalpel lacks or handles differently (from repo trees and READMEs):

- **Multi-language game clients.** APT ships data for en, ru, ko and cmn-Hant. EE2 ships en, de, es, fr, ja, ko, pt, ru, th and cmn-Hant (`renderer/public/data/<lang>`), with translations on Codeberg Weblate. The parser maps stat translations, with no English-only header matching (`renderer/src/parser/stat-translations.ts`).
- **Map check** (`renderer/src/web/map-check`): highlights dangerous or wanted map mods using user rules.
- **Item check** (`item-check`): a mod and stat inspection widget with links.
- **Stash search widgets, stopwatch and timer** (`stash-search`, `stopwatch`). EE2 adds `leveling`, `notepad`, `library` and `help`.
- **Widget system** (`renderer/src/web/overlay/widgets.ts`): user-placed, persistent overlay widgets. This is a strong precedent for Sift's design-system widgets.
- **Heist gem finder** with vision in a WASM worker (`main/src/vision`).
- **Local HTTP and WebSocket server** (`main/src/server.ts`): the UI can be opened in a regular browser, which helps when overlays fail.
- **poeprices.info** rare price prediction (acknowledged in both READMEs).
- **Rate limiter and proxy approach:** the origin of Scalpel's limiter and its header policy (`main/src/proxy.ts`).

Scalpel's own advantages over APT and EE2: the filter editor and online sync, the regex suite, economy audit, PoE1 economy explorers, smart defaults, cheat sheets, plugins, Linux Wayland adapters, and one app for both games.

Porting implications: APT and EE2's parser, stat translation pipeline, rate limiter and map-check rules are MIT, so Sift can port the logic to Rust with attribution in `THIRD-PARTY-NOTICES`. R7 should evaluate APT's data generation scripts as the basis for Sift's stat DB.

### 2.8 Prioritized Sift feature backlog with capability mapping

| Tier | Feature | Depends on capabilities | Data | Notes |
|---|---|---|---|---|
| P0 | Game detection and context (PoE1, PoE2, language, league) | WT | Window identity, Client.txt | Plan thread 2 |
| P0 | Item capture with clipboard preservation and advanced-copy probe | HK, INJ, CB, WT | none | Plan thread 8 |
| P0 | Item parser, both games, English first, language-ready | none | Generated item classes and bases | Plan thread 9 |
| P0 | Price check: stat chips, trade search and fetch, bulk exchange | NET, OV | Stat DB, trade API | Plan threads 11 to 13 |
| P0 | poe.ninja price cache and currency conversion | NET | ninja, remote manifest | Needed for bulk and chips |
| P0 | Read-only filter verdict for the hovered item | FS | Filter document (read-only) | Recommend pulling forward from thread 15 |
| P1 | Filter editor: tiers, visibility, thresholds, actions, atomic save, undo journal, `/itemfilter` reload | FS, INJ | Filter document | Plan threads 15 and 16 |
| P1 | Online filter sync with intent replay | FS, INJ | FilterBlade conventions | Property tests |
| P1 | Economy audit | NET | ninja | Builds on the filter editor |
| P1 | Chat and app macros, game-scoped | HK, INJ, CB | none | Small, high daily value |
| P1 | Client log: zones, area level, whispers | FS | Client.txt | Feeds cheat sheets and context |
| P1 | Profiles and per-game settings, migrations | none | none | Plan thread 17 |
| P1 | Cheat sheets (user images, zone triggers) | OV, FS | User files | Original prefab art only |
| P1 | Wiki, PoEDB, ninja and trade links | WEB | URL builders | S |
| P1 | Regex generator (custom builder first; poe.re data only with permission) | INJ, CB | Own or licensed data | Licensing gate |
| P1 | Trade actions (whisper, hideout) | AUTH, NET | Session | Needs the R7 auth decision |
| P2 | Multi-language client parsing | none | Language stat DB | Clear differentiator over Scalpel |
| P2 | Map and item danger check (APT-style rules) | OV | Mod DB | Differentiator |
| P2 | Smart defaults (learning) | none | Local store | Reimplement from the description |
| P2 | Radial menu | OV, CUR, HK | none | Needs cursor-relative overlay placement |
| P2 | Regex Remote dock with panel detection | OV, CAP, INJ | Pixel samples | CAP is hardest on KWin (no screencopy) |
| P2 | Stash scroll | HOOK, INJ | none | Policy check |
| P2 | Div card, dust and socket explorers (PoE1) | NET | Third-party data (check licenses) | Self-contained |
| P2 | Plugin API v1 (capability-scoped) | All, mediated | Registry | Design early, ship after parity |
| P3 | Whiteboard and art mode | OV, CB | none | Niche, high cost |
| P3 | Stream gear panel | NET | Own backend | Separate product decision |
| P3 | Wheel click | HOOK, INJ | none | Policy risk, Windows-only upstream |
| P3 | Media session | OS media APIs | none | Only via the plugin API |

Capability ordering this implies for the roadmap: WT, then OV, then HK, INJ and CB (Gate 1 and thread 8), then FS (filter verdict, client log), then CUR and CAP (radial menu, Regex Remote), then HOOK. AUTH is independent of platform work but blocks trade actions and weighted searches.

## 3. Recommendations

**R1. The core loop includes the filter verdict.** Alternatives: (a) price check only at Gate 2, as the plan has it; (b) price check plus a read-only filter verdict. I recommend (b): the filter parser is needed in thread 15 anyway, matching is cheap once items parse, and the verdict is Scalpel's identity feature. Tradeoff: thread 15's parser has to start earlier as a read-only subset, with a few days added before Gate 2.

**R2. Explicit `GameContext` and one process for both games.** The alternative, a relaunch per game as Scalpel originally did, is simpler but loses state and slows switching, and Scalpel itself moved away from it. Tradeoff: every data table must be keyed by game, which also costs memory if both games load at once. Mitigate by loading lazily per game.

**R3. Offline stat database generated at build time.** Alternatives:

- (a) Runtime matching against `/data/stats` (Scalpel): always current, English-only, accuracy debt.
- (b) A build-time index from RePoE-style game data joined with trade stat ids (APT and EE2): accurate and multi-language, but needs a data pipeline and regeneration on each patch.
- (c) A hybrid: (b) plus runtime `/data/stats` to detect new ids and fall back.

I recommend (c). Tradeoff: Sift has to own a data pipeline from day one (R7 and R10).

**R4. A single overlay surface per output.** The alternative is one OS window per panel (Scalpel). Separate windows simplify input regions per panel and suit Windows, but multiply GPU contexts and complicate layer-shell. I recommend one surface per output with computed input regions, pending R2 and R3 validation of Iced multi-window and layer-shell input region support. Tradeoff: Sift needs its own panel z-order and hit testing.

**R5. Platform capabilities as traits with flags, modelled on `@scalpel/platform`.** Mirror the `Platform` shape (input, shortcuts, clipboard, capture, cursor, window tracker) and the `compositorFocus` and `windowLocal` traits as Rust traits plus a capability struct, and enforce crate layering with `cargo-deny` or a workspace lint (R6). The alternative is ad hoc `cfg` branches in views, which the plan already forbids.

**R6. Port the trade transport behaviour from APT (MIT), not Scalpel.** Use a token-bucket limiter synced from headers, three-way 429 classification, cookie-less anonymous requests, a 15 s timeout with bounded retries, and a broadcast penalty state. The alternative is a generic `governor` limiter, which cannot mirror GGG's dynamic multi-bucket policy. I recommend a small custom limiter.

**R7. Lossless filter document with atomic persistence.** Alternatives: (a) an AST with re-printing, which loses formatting; (b) a line-splice editor (Scalpel); (c) a CST that keeps trivia (comments, whitespace, line endings) with typed views. I recommend (c), with atomic save and a persisted undo journal. Tradeoff: more upfront parser work, which pays off in online sync replay and diff-clean undo (plan thread 15 acceptance).

**R8. Plugin model: design the API now, ship it after parity.** Options:

- (a) WASM components (`wasmtime` 52.0.0) with WIT interfaces and a declarative UI tree rendered by Sift's design system.
- (b) `extism` 1.42.0, which is simpler but makes the UI story harder.
- (c) Embedded Lua (`mlua` 0.12.3) or `rhai` 1.27.0, which is easy for authors but weak on isolation.
- (d) Out-of-process plugins over local IPC, which works in any language with OS-level isolation but carries a heavier lifecycle.
- (e) Native dylibs, which have no ABI stability and no isolation, so I reject them.

I recommend (a), or (d) for plugins that need their own windows. Capabilities should be granted per manifest (network domains, filter write, game config write, capture, clipboard). Tradeoff: plugins cannot render arbitrary HTML, so authors get Sift's widget vocabulary instead. That fits the "native PoE feel" goal, but it shrinks the pool of web-developer authors. Crate versions were verified on crates.io on 2026-12-21; R6 owns the final call.

**R9. Licensing gates on data.** Do not use poe.re data without written permission (its data license allows small tools only). Check each third-party dataset's license before bundling: wraeclast.cards, maps-of-exile, RePoE-fork (the GitHub API reports `NOASSERTION`), deronek (MIT according to Scalpel's script header, unverified by me). Keep a `DATA-SOURCES.md` with license, attribution and User-Agent requirements.

**R10. Trade authentication.** Options:

- (a) A `wry` 0.58.2 login window capturing `POESESSID`. It matches Scalpel's UX, but needs WebKitGTK on Linux and WebView2 on Windows, and it has to dodge window-title matching.
- (b) The user pastes `POESESSID` into settings, stored in the OS keyring (`keyring` 4.2.0). Minimal dependencies, worse UX.
- (c) GGG OAuth. Official, but it requires registering the app, and whether trade endpoints are covered is unverified.

I recommend (b) for Gate 2 and evaluating (c), with (a) as an optional feature. R7 must verify current GGG policy.

## 4. Risks and unknowns

| Risk | Likelihood | Impact | How to retire |
|---|---|---|---|
| PoE2 trade API migrates to `pathofexile2.com/api/trade` and the legacy host stops answering | High | High (PoE2 price check breaks) | R7 verifies live endpoints; keep hosts in the remote manifest; add fixture tests for both hosts |
| Stat DB pipeline lags game patches (new mods, PoE2 league content) | High | Medium | Hybrid fallback to runtime `/data/stats`; CI job that diffs trade stats daily |
| Cloudflare challenges on trade requests | Medium | High | Copy the cookie-less policy; log the 429 classification; never echo anonymous cookies; test with recorded headers |
| Windows transparent overlay causes a black game window or turns G-Sync off (Scalpel #1, #49, #312, unresolved) | Medium | High | R5 PoC on Windows with fullscreen and borderless modes, G-Sync and VRR monitors; consider hiding the surface when idle |
| Linux compositor and Proton variance (Scalpel #489, #632, #709) | High | Medium | Capability probing; a per-compositor matrix on ghost; recorded window fixtures (plan thread 2) |
| Stuck modifiers or wrong layout from key injection | Medium | Medium | Injection state machine with a fake backend; layout-aware hotkeys; manual tests with ISO-FR and DE layouts |
| GGG policy on input automation (wheel click, macros) | Low to medium | High (account risk for users) | Ship only one-action-per-key features; get a written policy reading before HOOK features |
| poe.re data license blocks the regex feature at scale | High if reused | Medium | Ask early or build an own generator; ship the custom regex builder first |
| Login without an embedded browser has poor UX | Medium | Medium | R10 options; evaluate OAuth |
| Plugin API locks in too early | Medium | Medium | Mark it experimental for one major version; WIT versioning |
| Fork snapshot drift: upstream moved 41 commits ahead during research | Certain | Low | Re-diff before each parity thread; treat Scalpel as a behaviour reference only |
| Third-party endpoints that are undocumented or donated (ninja internals, EE2 proxy) | Medium | Medium | Abstract pricing sources; cache; degrade gracefully; ask EE2's author before using the proxy |

## 5. Proof-of-concept candidates

| PoC | Scope | Success criteria | Platform |
|---|---|---|---|
| P1 Capture loop harness | A trait-based input and clipboard abstraction with a fake backend that replays Scalpel-like timings (game answers in 0 to 700 ms, never, or with stale text), plus clipboard borrow semantics | Property tests: the user clipboard is always restored, nested borrows restore once, modifiers are always released, no item read from a stale clipboard | macOS (fake backend), later Linux and Windows real backends |
| P2 Stat DB prototype | Generate a stat translation index from RePoE-fork or the APT pipeline for PoE1 and PoE2 English and one other language; match 200 recorded clipboard fixtures | At least 98% of mod lines resolve to the same trade stat id as a hand-checked set; under 1 ms per item on an M-series laptop | macOS |
| P3 Trade transport | A reqwest client with a header-synced limiter and 429 classification, against recorded responses (GGG limit, Cloudflare challenge, edge block, timeout) | Never exceeds advertised buckets in simulation; correct classification for each fixture; cancellation drops queued requests | macOS |
| P4 Lossless filter CST | Parse and reprint NeverSink PoE1 and PoE2 filters plus a FilterBlade export | Byte-identical round trip; tier tags extracted; an edit followed by undo gives a clean diff; atomic save survives a simulated crash | macOS |
| P5 Intent replay | Record five intent types, apply them to a newer upstream filter version | Applies or reports conflicts deterministically; property test that replay never yields a catch-all block | macOS |
| P6 Single-surface panels | One Iced surface hosting two panels with independent hit regions | Clicks outside panels pass through (Linux, Windows); the panel z-order is correct | macOS (window mode), Linux and Windows for pass-through |
| P7 Panel detection | Frame capture and fuzzy patch matching at 1080p, 1440p and 4K from recorded screenshots | Correct left and right panel votes on 30 screenshots per game | macOS (offline images), Linux and Windows (live capture) |

## 6. Platform verification matrix

| Item | macOS now | Linux (ghost) | Windows |
|---|---|---|---|
| Parser, stat DB, matcher, query builder | Full (fixtures) | Not needed | Not needed |
| Trade and ninja clients, limiter | Full (recorded fixtures); live calls only when authorised | Not needed | Not needed |
| Filter CST, editor logic, intent replay | Full | Path quirks (case-insensitive `OnlineFilters` lookup, Proton prefix) | Path and encoding (UTF-8 with BOM, CRLF) |
| Learning engine, settings migrations, profiles | Full | Not needed | Not needed |
| UI design system and panels in a regular window | Full | Scaling checks | DPI checks (Scalpel #337 blur at 125%) |
| Window tracking of PoE (Wine/Proton, XWayland) | No | Required | Required (native client) |
| Overlay click-through and input regions | No (window mode only) | Required per compositor | Required |
| Global hotkeys and key injection | Partial (macOS APIs differ; deferred) | Required (X11, evdev, portal, ydotool) | Required (SendInput, elevation) |
| Clipboard preservation with the real game | No | Required (X11 and Wayland data-control) | Required |
| Client.txt path resolution and watching | Logic only | Required (Steam/Proton paths) | Required |
| Screen capture and panel detection | Offline images only | Required (screencopy; none on KWin) | Required |
| Login (webview, keyring) | Partial | Required (WebKitGTK, Secret Service) | Required (WebView2, Credential Manager) |
| Fullscreen side effects (black window, G-Sync) | No | Partial | Required |

## 7. Cross-track implications

- **R2 Iced:** R4 assumes one surface per output with several panels and computed input regions. Confirm Iced 0.14 supports per-frame input regions or a hit-test callback, multiple Iced windows if R4 fails, and an image-heavy canvas for the cheat sheet and whiteboard.
- **R3 Wayland:** Scalpel's adapters (KWin script over DBus, Hyprland IPC, wlr foreign-toplevel, screencopy) and the electron-overlay-window fork (MIT, portable with attribution) are the reference. KWin has no screencopy, virtual keyboard or pointer warp (`packages/platform/README.md`), so CAP-dependent features (Regex Remote dock, radial backdrop) need fallbacks there.
- **R4 X11/Wine:** issue #489 shows Proton version affecting overlay interactivity; include the Proton version in the fixture metadata. The Wine pointer grab fix (#695) is a must-port behaviour.
- **R5 Windows:** the elevation hint after three failed captures, black window and G-Sync risks, DPI blur at 125%, and an updater that does not trip antivirus.
- **R6 Workspace:** suggested crate seams from this inventory: `sift-game` (context, item model), `sift-parse`, `sift-stats` (generated DB plus matcher producers), `sift-trade` (transport, limiter, query), `sift-prices`, `sift-filter` (CST, matcher, editor, intents), `sift-learn`, `sift-platform` (traits) plus per-OS crates, `sift-ui` (design system), `sift-app`, and later `sift-plugin-api`. Keep data generation in an `xtask`.
- **R7 Data and trade:** the PoE2 host migration (PR #703), stat DB generation (R3), login (R10), poe.re licensing, EE2 proxy etiquette, and ninja endpoint volatility.
- **R8 Performance:** set budgets that Scalpel misses, for example idle CPU near zero with the game closed (Scalpel #687), resident memory, and hotkey-to-panel latency (Scalpel's capture alone takes up to about 700 ms per `clipboard-preserve.ts` comments). Benchmark the matcher and filter matcher.
- **R9 Design:** Scalpel themes are palette swaps only. Sift's textured, game-native system is a clear differentiator; also cover resizable and multi-column layouts (Scalpel #686, #714) and accessibility (font scale, no fade on unchecked rows, Scalpel #653).
- **R10 Testing and packaging:** fixture corpora (clipboard texts, trade responses with headers, filters, Client.txt excerpts, window snapshots), a portable build option (Scalpel #650), signed updates, AUR packaging precedent, and AppImage pitfalls (#309 FUSE on immutable distros, #614 Crashpad SIGBUS).

## 8. Sources

Scalpel fork checkout (AGPL-3.0, read-only), commit `7226e48`:

- `FORK.md`, `README.md`, `PLUGINS.md`, `package.json`, `manifest.json`, `bricked-releases.json`, `project.inlang/settings.json`
- `src/main/index.ts`, `evaluation.ts`, `clipboard-preserve.ts`, `hotkeys.ts`, `online-sync.ts`, `history.ts`, `game-switch.ts`, `overlay.ts`
- `src/main/trade/{clipboard,trade,rate-limiter,stat-exceptions}.ts`, `src/main/trade/stat-matcher/{index,mod-matcher,stats-cache}.ts`, `src/main/trade/stat-matcher/producers/`
- `src/main/handlers/trade.ts`, `src/main/learning/{types,engine,context-key,shrinkage,decay}.ts`
- `src/main/filter/{parser,writer,intents,intent-replay}.ts`, `src/main/client-log/{parse-client-log,watcher,path-resolver}.ts`
- `src/main/panel-detection/{index,match}.ts`, `src/main/wheel-click.ts`, `src/main/update/{updater,update-swap}.ts`, `src/main/experimental/feature-gates.ts`
- `src/preload/index.ts`, `src/shared/contracts/{ipc,settings,items,profiles,game-variant}.ts`, `src/shared/endpoints.ts`, `src/shared/theme/presets.ts`
- `src/renderer/*.html`, `src/renderer/src/plugins/import-plugin-module.ts`
- `packages/platform/README.md`, `packages/platform/src/types.ts`, `packages/stream-contract/README.md`, `packages/item-data/README.md`
- `scripts/{sync-poe-re-data,build-tier-data,sync-dust-values,sync-league-data,sync-prefabs}.js`

electron-overlay-window fork (MIT): `FORK.md`, `src/lib/` listing.

Upstream GitHub (read with `gh`, 2026-12-21):

- Issues: https://github.com/scalpelpoe/scalpel/issues (559 issues, #1 to #717). Cited: #1, #49, #131, #178, #187, #290, #312, #337, #338, #370, #429, #448, #462, #489, #493, #495, #540, #562, #595, #614, #632, #641, #650, #658, #686, #687, #708, #709, #714
- PRs: https://github.com/scalpelpoe/scalpel/pulls (142); PR #703 https://github.com/scalpelpoe/scalpel/pull/703
- Compare: https://github.com/scalpelpoe/scalpel/compare/7226e48...main (41 ahead, 35 behind)
- Releases: v1.0.9 (2026-12-14), v1.1.0-rc3 (2026-12-19)

Related tools:

- https://github.com/SnosMe/awakened-poe-trade (MIT, v3.30.103, 2026-11-30)
- https://github.com/Kvan7/Exiled-Exchange-2 (MIT, v1.0.104, 2026-12-18)
- https://github.com/veiset/poe-vendor-string (AGPL-3.0 code) and its `DATA-LICENSE.md`; https://data.poe.re/current.json
- https://github.com/repoe-fork/repoe (GitHub license field: NOASSERTION)

Crates (crates.io API, 2026-12-21): arboard 3.7.0, global-hotkey 0.11.0, notify 9.0.1, rusqlite 0.44.0, wry 0.58.2, wasmtime 52.0.0, extism 1.42.0, mlua 0.12.3, rhai 1.27.0, keyring 4.2.0, interprocess 2.4.11.

Throwaway analysis files (issue dumps, keyword classifier) are in `/private/tmp/sift-research-r1/`.
