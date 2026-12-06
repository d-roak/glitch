# Frozen Python study replay

The source and project files here are byte-for-byte copies from freeze commit
`c707bbf76ceeef3ef63773a4710e65250b799619`. See [FREEZE.md](FREEZE.md) for
the pinned manifest. The commit SHA identifies the snapshot in this checkout.
Active Python stays in the root `quant/` package until its separate retirement.

From the repository root, with the original dependencies already cached by uv:

```sh
cargo build --locked -p glitch-lab
target/debug/glitch-lab replay-legacy reports/STUDY --data-root .
```

The study must be an original run directory containing `declaration.json` and
the saved artifacts. For IBS, Unit carry and published-rule replication,
`--data-root` points to the original cached input tree. It defaults to the
current directory. Runtime dependency resolution is locked and offline. The
child receives PATH only, and isolated Python runs an audit hook blocking
sockets, subprocesses and imports of the live CLI, execution and wallet modules.

The shim checks the entire frozen package against the manifest and checks the
recorded source hashes before importing a study module. It dispatches only to
the six original `--replay` entry points. They compare the saved artifacts
using their original serialization rules, including canonical JSON comparison
for pairs. The command appends a match or failure to `legacy-replays.sqlite3`
in the current directory. Replay leaves study eligibility unchanged and
registry events always record `live_eligible: false`.

Some committed provenance records refer to source versions older than this
freeze. Replay of those archives requires their corresponding verified
snapshots. The Markdown reports and JSON excerpts under `docs/experiments/`
do not supply complete run directories or cached datasets.
