# Legacy Python source snapshot

Freeze commit: `c707bbf76ceeef3ef63773a4710e65250b799619`

`MANIFEST.sha256` records SHA-256 digests of the raw Git blobs at this commit
for the top-level `quant/*.py` files (including tests), any tracked `tests/`
files, and the Python project metadata and lockfile. The snapshot contains
neither a top-level `tests/` tree nor a `.python-version`.

`STATUS.toml` classifies every snapshot path. The Python implementation is
still authoritative, so every path starts active. A cut-over must move its
paths into `[frozen]` after verifying that the bytes match the snapshot,
or recovering the original bytes from the named commit. If a cut-over
relocates files into `legacy/`, it must teach the guard where to find their
original bytes. Keep the snapshot paths and their hashes fixed.

The tests pin the manifest's checksum and compare the checked-out bytes of
every frozen file with its recorded digest. This works in the shallow CI
checkout. To verify the manifest directly against the original blobs, run
`python tools/check_provenance.py --verify-blobs` in a checkout that contains
the named commit.

Run `python tools/check_provenance.py` to compare committed study digests with
the snapshot. Each study is marked as a match only when every recorded
digest matches. This checks source correspondence. It does not replay the
study. Leave stale provenance intact.
