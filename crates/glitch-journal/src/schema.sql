PRAGMA application_id = 0x474C4A52;
PRAGMA user_version = 1;

CREATE TABLE binding (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    market TEXT NOT NULL CHECK (market IN ('hyperliquid', 'polymarket')),
    network TEXT NOT NULL,
    account TEXT NOT NULL
) STRICT;

CREATE TABLE intents (
    client_id TEXT PRIMARY KEY,
    instrument TEXT NOT NULL,
    buy INTEGER NOT NULL CHECK (buy IN (0, 1)),
    price TEXT NOT NULL,
    quantity TEXT NOT NULL,
    reduce_only INTEGER NOT NULL CHECK (reduce_only IN (0, 1))
) STRICT;

CREATE TABLE events (
    seq INTEGER PRIMARY KEY,
    client_id TEXT NOT NULL REFERENCES intents(client_id),
    state TEXT NOT NULL CHECK (state IN (
        'pending', 'accepted', 'rejected', 'unknown', 'open', 'filled', 'canceled', 'venue_rejected'
    ))
) STRICT;
CREATE INDEX intent_event_sequence ON events(client_id, seq DESC);

CREATE TABLE halt_events (
    seq INTEGER PRIMARY KEY,
    active INTEGER NOT NULL CHECK (active IN (0, 1)),
    reason TEXT NOT NULL
) STRICT;
