# Platform event fixtures

Authored event sequences for PoE1 and PoE2 window lifecycles, replayed by the
`replay` backend. Each `NAME.events` file is what a backend reports; the
matching `NAME.expected` file is the core-facing stream after focus
arbitration, in the same grammar. The grammar is documented in
`src/backend/replay/fixture.rs`.

The sequences are written by hand from the behavior that research tracks R3,
R4 and R5 describe; none is captured from a live session yet. Fixtures
recorded on the Linux and Windows live gates will join them.
