# glitch-store

Offline storage for new lab records. `Registry::open_rw` is the runner entry
point. Pass it a path in an existing directory. Append through the typed
`Table` API with a caller-provided UTC timestamp in milliseconds and a JSON
value. New payloads use RFC 8785 bytes and a SHA-256 digest. Use JSON strings
for exact decimals and integers outside the safe binary64 integer range.
Reads verify the payload digest. Call `Registry::verify` to scan all tables in
one read transaction, including event payloads. The scan compares each
payload with its stored digest. Row deletions or changes that also rewrite
the digest require external evidence to detect.

On Unix, open a settled, stable copy for `Registry::open_ro`. SQLite's immutable mode
omits locking and recovery, so finish the writer or create a consistent backup
before giving the file to a reader. A visible rollback or WAL sidecar blocks
opening. After an interrupted write, use the writer opener to recover the
original before copying it. Keep immutable copies unchanged for the lifetime
of their readers.

Pass an existing dedicated directory to `ArtifactStore::new`. The store
writes and syncs temporary files in the destination shard, publishes without
overwriting, and verifies the digest when reading or reusing an artifact. Put
an artifact before appending its registry reference. A crash between those
operations can leave an unreferenced artifact. An interrupted writer can also
leave a temporary file in a shard. Keep the root and database in a directory
with trusted local filesystem permissions. Triggers guard ordinary SQL row
mutations. Filesystem owners and connections with schema-write access can
modify the database itself.
