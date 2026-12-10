# Python core archive

Freeze commit: `73216fdd75689333687c485496b00b00ea130e8a`

The former Python engine, venue integrations, operator CLI, tests, and locked
SDK dependencies lived under `legacy/` after the Rust migration. The published
`python-final` tag contains the last active Python core and its original
tooling and dependency lock.

```sh
git fetch origin tag python-final
git show python-final:quant/execution.py
git worktree add ../glitch-python python-final
```

The [final manifest](../provenance/python-final.sha256) retains the SHA-256
hashes and original paths at the freeze. Run
`python3 tools/check_provenance.py --verify-blobs` with the tag available to
compare the manifest against its Git blobs and report which recorded study
digests match. Earlier studies can refer to different source bytes.

The [initial manifest](../provenance/python-initial.sha256) records the earlier
snapshot at `c707bbf76ceeef3ef63773a4710e65250b799619`. The offline
`glitch-lab import-legacy <checkout> <registry-dir>` command reads that
manifest and the study artifacts from the checkout. The initial manifest
bytes are part of the existing run identities.

The [pre-removal checkout][pre-removal] also preserves the later regression
harnesses for the archived core. To run a historical recipe from the
[hardening ledger](hardening-ledger.md), use a separate checkout with the
original dependency lock and the harnesses from that revision.

```sh
git worktree add ../glitch-archive 79b7b70a3bdc2ae1b57cc28b471e43eaa20df864
```

[pre-removal]: https://github.com/glitch-trading/glitch-core/tree/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864

Preview a checkout before creating a registry:

```sh
glitch-lab import-legacy --dry-run /path/to/checkout
```

The preview lists the discovered studies, source paths and SHA-256 digests
of their current bytes. It checks the documented counts against the
strategy-batch and replication ledger rows, the internet research comparison
table, and the IBS and tick results. Counts are included only for those
sources present in the checkout. A count mismatch or unexpected table format
fails the preview. The counts measure different things and should not be
summed as an inherited trial total. The preview does not open a registry or
predict registry IDs.
