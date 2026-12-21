CREATE TABLE cache (
    key TEXT PRIMARY KEY NOT NULL,
    value BLOB NOT NULL,
    expires INTEGER NOT NULL
);
CREATE INDEX expiry ON cache(expires);
