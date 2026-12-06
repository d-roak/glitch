#!/usr/bin/env bash
set -euo pipefail

root=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
harness="$root/tools/hardening/retired-waitlist"
case "${1-}" in
    'afa6f96^'|afa6f96|'3309c2f^'|3309c2f) revision=$1 ;;
    *) echo "Usage: $0 {afa6f96^|afa6f96|3309c2f^|3309c2f} [test filter]" >&2; exit 2 ;;
esac
snapshot=$(mktemp -d)
trap 'rm -rf -- "$snapshot"' EXIT
git -C "$root" archive "$revision" api/src/{error.rs,types.rs,waitlist.rs,routes/waitlist.rs} |
    tar -xf - -C "$snapshot"
cp "$harness"/{Cargo.toml,Cargo.lock,replay.rs} "$snapshot"
cp "$root/rust-toolchain.toml" "$snapshot"
cd "$snapshot"

# The historical reqwest client honors proxy environment variables.
unset HTTP_PROXY HTTPS_PROXY ALL_PROXY http_proxy https_proxy all_proxy
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target/retired-waitlist}"
cargo test --locked --offline "properties::${2-}"
