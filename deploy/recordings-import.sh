#!/bin/sh
set -eu

archive=/var/lib/glitch-recordings
config=/opt/glitch/live-sources.toml
case "${1:-}" in
    normalized) command=recordings-import; shift; test "$#" -eq 2 ;;
    hyperliquid-wire)
        command=recordings-import
        shift
        test "$#" -eq 1
        set -- hyperliquid "$1" --hyperliquid-wire
        ;;
    coinbase-wire) command=recordings-import-coinbase; shift; test "$#" -eq 1 ;;
    *) echo 'usage: normalized VENUE INSTRUMENT | hyperliquid-wire INSTRUMENT | coinbase-wire INSTRUMENT' >&2; exit 64 ;;
esac

# Check filesystem capacity, including space for SQLite journals and indexes.
capacity=$(stat -f -c '%S %b' "$archive")
read -r block_size blocks <<EOF_STAT
$capacity
EOF_STAT
if [ "$block_size" -le 0 ] || [ "$blocks" -le 0 ] ||
    [ "$blocks" -gt "$((268435456 / block_size))" ] || [ ! -w "$archive" ]; then
    echo 'recordings require a writable filesystem of at most 256 MiB' >&2
    exit 78
fi

exec glitch-feeds "$command" "$config" "$archive" "$@"
