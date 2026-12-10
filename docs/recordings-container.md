# Offline market recordings in Compose

The optional recordings overlay imports captured public market data through
stdin. The current WebSocket adapters reconstruct captured frames offline.
There is no continuous WebSocket recorder or recorder health API to deploy
yet. Leave every venue's `real` flag off. The importer can run while the
dashboard displays MOCK DATA, using its own volume and no network.

## Prepare and import

On the Docker host, provision a dedicated persistent filesystem of at most
256 MiB with a writable data directory owned by UID and GID 10001. Keep the
filesystem mounted whenever the importer runs. Use a new directory inside
the mounted filesystem so it is absent if the mount is missing. Replace the
example path with that directory when registering the named volume.

```sh
docker volume create --driver local --opt type=none --opt o=bind \
  --opt device=/path/to/capped-mount/recordings glitch-recordings
```

The importer verifies the total capacity reported by the mounted filesystem
before opening SQLite. A directory quota on a larger filesystem is usable
only if the mount reports the capped capacity. The cap covers rows, indexes,
journals and filesystem overhead. Use a persistent filesystem in deployment.
CI uses a temporary filesystem to exercise the size check without host data.

From the same directory and with the same project name as the existing
deployment, run the commands below. The base Compose file still needs the
deployment's existing `GLITCH_FEEDS_PROXY_TOKEN_FILE` setting to render.
The importer has no secrets or strategy volume. `--no-deps` leaves serving
containers alone. Run one import at a time.

```sh
docker compose -f compose.yaml -f deploy/recordings.compose.yaml \
  run --rm --no-deps -T --build recordings-import hyperliquid-wire BTC < capture.ndjson

docker compose -f compose.yaml -f deploy/recordings.compose.yaml \
  run --rm --no-deps -T recordings-import coinbase-wire BTC-USD < capture.ndjson

docker compose -f compose.yaml -f deploy/recordings.compose.yaml \
  run --rm --no-deps -T recordings-import normalized binance BTCUSDC < events.ndjson
```

The normalized path accepts existing normalized records. It provides no
Binance wire capture or market-data access. Import receipts must satisfy the
archive's configured time window. The packaged configuration retains 24 hours
and up to 8 MiB of row payload per venue and instrument, with a book depth
limit of 20 levels. Age pruning runs on successful import, including for
inactive streams. SQLite can reuse freed pages and the file can keep its
previous size. The volume is independent of the dashboard's replay root.
Base Compose continues using its own archives.

The one-shot importer is capped at half a CPU, 128 MiB of memory with no
swap, and 16 processes. Its exit status reports completion, with no restart
or HTTP listener. On the 4-CPU host, the existing Feeds and runner caps plus
one importer sum to 3.5 CPUs and 1.25 GiB. With Lab active the sum is 4.5 CPUs
and 1.75 GiB, so those services can contend for CPU. Builds consume separate
resources. Start with one instrument per venue. CI measures each isolated
1,000-record synthetic batch. Live connection memory, message rate and
archive growth still need an operator-approved measurement.

## Operating notes

| Condition | Action |
| --- | --- |
| Venue blocked | Keep collection off on 429 or 451. Preserve the reason. Respect documented rate limits before reconsidering a 429, and treat a 451 as terminal for the deployment. |
| Disk budget hit | Stop further imports, inspect filesystem usage and preserve the failed input separately. SQLite rolls back a failed batch. Investigate without deleting the archive or increasing its cap. |
| Repeated gaps | Preserve gap markers and source captures for diagnosis. Inspect sequence resets and source/receive timestamps before using the affected interval. |
| Key rotation | Public recordings require no keys. The dashboard proxy token is managed separately. |

Exclude the high-churn recording volume from routine strategy and job backups.
For reproducibility, stop imports and take a separate consistent copy of the
database and retain the configuration and input provenance. Store the copy
outside the capped volume under an explicit retention policy. The external
volume stays in place when the Compose project is stopped. To roll back the
importer, stop using the overlay and preserve the volume.

A future live service needs its own outbound-only runtime network policy and
health API. Use a host firewall policy that can enforce the adapter's fixed
venue hostnames if available. Otherwise record the allowed endpoints and the
actual enforcement limits in the deployment. The offline overlay has zero
network egress. Exact live switch commands, restart and health policies, and
any integration with the dashboard's read path depend on the live service.
