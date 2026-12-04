# glitch-canon

`Strict::value` preserves JSON object order and distinguishes signed 64-bit
integers from binary64 floats. It rejects duplicate keys at any depth, invalid
Unicode, non-finite numbers, integers outside i64 and nesting beyond 128
containers. `Strict::decode::<T>` checks the same input before decoding the
schema. Use Serde's `deny_unknown_fields` on closed structs and `DecimalString`
for monetary fields. `DecimalString` preserves the validated wire spelling,
including scale and signed zero. Consumers own numeric bounds and arithmetic.
When encoding a Python Decimal equivalent, supply its Python-compatible
string spelling as a `DecimalString`.

Use `PyJson::legacy()` for archived sorted, two-space-indented Python bytes
with a trailing LF. Use `PyJson::new` to choose formatting and key sorting
without the LF. Some checked-in provenance files preserve insertion order,
so the round-trip tests use that order for the file envelopes and the sorted
legacy format for the embedded source and collection digests.

`PyJson::legacy_digest` returns the typed legacy digest. `Jcs` is a separate
encoder for new records. It uses UTF-16 property ordering, UTF-8 output and
ECMAScript binary64 number formatting as specified by [RFC 8785](https://www.rfc-editor.org/rfc/rfc8785).
At the integer input boundary, it rejects values that cannot be converted to
binary64 exactly. Use a string for exact integers outside that domain.

Run `cargo test --locked --offline -p glitch-canon` from the repository root. Tests use Python 3's standard
library for the seeded one-million-value differential check and read the
tracked provenance files in place. Manifest computation and staleness checks
are covered by issue #178.
