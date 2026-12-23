CREATE TABLE price_checks (
    -- Never reused, so an id a view still shows cannot name another check
    id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
    game TEXT NOT NULL,
    league TEXT NOT NULL,
    checked_at INTEGER NOT NULL,
    name TEXT NOT NULL,
    base TEXT,
    -- All three are NULL while no price was shown
    price_amount REAL,
    price_currency TEXT,
    price_estimated INTEGER,
    -- Last, as lists do not read it and it is by far the longest
    item TEXT NOT NULL
);
CREATE INDEX recent_price_checks ON price_checks(game, checked_at DESC, id DESC);
