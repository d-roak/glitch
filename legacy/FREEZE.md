# Python core archive

Freeze commit: `73216fdd75689333687c485496b00b00ea130e8a`

`python-final` identifies the last commit with the active Python core.
`quant/`, `pyproject.toml`, and `uv.lock` here retain their original bytes.
The Python SDK pins and setup instructions are historical documentation.
The active workspace builds the `glitch` research wheel in `python/`.

| Archived | Active |
| --- | --- |
| Python engine, venue integrations, operator CLI and tests | Rust replay, accounting, risk, data, registry and operator commands |
| Python reference strategies and cross-engine comparison tools | Existing Rust signal catalog and Python research techniques in `python/src/glitch` |
| Legacy fixture generators and checks that import the retired core | Committed golden fixtures and Rust checks against committed vectors |
| Historical metadata and SDK dependencies | Workspace lock for the research wheel and development tools |

CI verifies `MANIFEST.sha256` through the archive tests. From the repository
root, `python3 tools/check_provenance.py --verify-blobs` also compares that
manifest with the Git blobs at the freeze commit. The provenance report shows
which study digests correspond to this snapshot. Earlier study digests can
refer to different source bytes. Preserve those digests and their reports.
`INITIAL-MANIFEST.sha256` preserves the earlier snapshot at
`c707bbf76ceeef3ef63773a4710e65250b799619`. The Rust study importer continues
to use the earlier manifest to retain existing import identities.

The tools and comparisons under `tooling/` are retained for inspection.
Their historical invocation context is the freeze commit.
