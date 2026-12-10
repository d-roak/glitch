CREATE TABLE IF NOT EXISTS daily_openings (
    venue TEXT NOT NULL CHECK (venue IN ('', 'xyz')),
    utc_day INTEGER NOT NULL,
    equity TEXT NOT NULL,
    PRIMARY KEY (venue, utc_day)
) STRICT;
