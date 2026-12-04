# glitch-num

Use `Dec::parse` to construct a finite decimal from ASCII text and
`Dec::to_canonical_string` to preserve the value's sign and quantum. The
storage limit is 96 coefficient digits. The crate returns errors when exact
construction or checked addition and subtraction would discard digits.

Use `mul_round`, `div_round`, and `quantize` when the result must have a
declared exponent, such as a lot step of `10^-3`. Use `PyContext` when porting
a Python operation that rounds to a declared number of significant digits.
The two paths can differ at a lot boundary. Keep the existing operation
sequence when reproducing an existing engine.

`Price` and `Qty` must be positive. `Money` and `Rate` can be signed. All four
check the current risk envelope of 24 coefficient digits and an adjusted
exponent between −24 and 24. Instrument construction checks native
perpetual symbol syntax and lot precision. The calling venue adapter verifies
that an instrument exists.

Run `just verify-rs` from the repository root with the pinned Rust toolchain,
a C compiler, CPython 3.12, cargo-nextest and cargo-deny. To prepare the
workspace's dependency cache explicitly, run `cargo fetch --locked`.
The tests run offline and generate their oracle vectors locally.
