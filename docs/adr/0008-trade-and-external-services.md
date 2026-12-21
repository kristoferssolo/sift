# 0008. Trade API and external service policy

- Status: Accepted
- Date: 2026-12-21
- Deciders: user (trade API policy), coordinator

## Context

GGG has not documented the trade search API, and its developer documentation says reverse-engineering undocumented endpoints breaks its terms. APT, EE2 and Scalpel use it, and GGG has tolerated that for years. The user decided Sift does what Scalpel does. Evidence: [R1](../research/01-scalpel-inventory.md), [R7](../research/07-poe-data-trade.md), Scalpel `src/main/trade/trade.ts` (behavior only).

Scalpel's behavior, verified in its source: trade requests carry no session cookies by default, because Cloudflare challenges requests that echo GGG's anonymous POESESSID; a logged-in POESESSID is attached by hand only when the user has logged in, for searches that need it (weighted sums); the trade User-Agent identifies the application without personal contact details; item, map and card art is loaded at runtime from `web.poecdn.com`.

## Decision

1. **Use the trade API (PoE1 `/api/trade`, PoE2 `/api/trade2` and the `pathofexile2.com` host as it migrates) behind a swappable adapter in `sift-trade`.** Requests are cookie-less by default and send no `Origin`, `Referer`, `Sec-Fetch-*` or `Accept-Language` headers.
2. **Optional login, as Scalpel offers:** a logged-in POESESSID stored in the OS keyring and attached only to requests that need it. The capture mechanism (embedded webview login window or pasted session id) is decided in the trade login task; anonymous search covers the core loop.
3. **User-Agent:** `Sift/<version>` identifying the application, with no personal contact details.
4. **Rate limiting honors `X-Rate-Limit-*` per policy, not per endpoint.** Limiter state is keyed by the `X-Rate-Limit-Policy` name and each rule (`ip`, `account`, `client`) in it; each endpoint maps to the policy its responses name, and endpoints sharing a policy share that state, because GGG applies the limits to the policy. Until an endpoint's policy is known, it gets one request in flight. The limiter reserves a slot in every rule of the policy before sending, persists penalties across restarts, classifies 429s (GGG limit, Cloudflare challenge, edge block), and never retries automatically after a 4xx. The limiter design may port APT's (MIT) with attribution.
5. **Prefer documented sources where they cover the need:** GGG's Currency Exchange feed for currency, poe.ninja for item prices (at most every 10 minutes, credited).
6. **One server-side action per key press.** One copy keystroke per hotkey press; no automatic second copy. A basic copy produces a hint to use advanced copy.
7. **Never read game memory, never automate gameplay,** and read `Client.txt` only.
8. Live calls during development need explicit authorization per task; tests use recorded fixtures.

## Consequences

- GGG could change or block the endpoints; the adapter boundary and fixtures limit the blast radius.
- Every external source is registered in `docs/DATA-SOURCES.md`.

## Alternatives considered

- Documented APIs only: no listing search or mod filtering, which is the core of price checking.
- Always sending a session cookie: triggers Cloudflare challenges and ties requests to an account.

## References

- R7 sections on trade API, rate limits, pricing and policy; R1 recommendation R6 and R10
