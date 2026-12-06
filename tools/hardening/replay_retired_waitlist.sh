#!/bin/sh
set -eu
rev=$1
case_name=$2
checkout=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
root=$(mktemp -d)
trap 'rm -rf -- "$root"' EXIT
cd "$checkout"
mkdir -p "$root/src"
git show "$rev:api/src/waitlist.rs" > "$root/src/waitlist.rs"
cp tools/hardening/retired_waitlist_probe.rs "$root/src/probe.rs"
cat > "$root/src/lib.rs" <<'RS'
mod waitlist;
#[cfg(test)]
mod probe;
RS
cat > "$root/Cargo.toml" <<'TOML'
[package]
name = "glitch-historical-waitlist-probe"
version = "0.1.0"
edition = "2021"
[workspace]
[dependencies]
reqwest = { version = "=0.12.28", default-features = false, features = ["json"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
thiserror = "2"
tracing = "0.1"
[dev-dependencies]
proptest = "1"
tokio = { version = "1", features = ["rt", "net", "time"] }
wiremock = "=0.6.5"
TOML
if test "$(git rev-parse "$rev")" = "$(git rev-parse afa6f96^)"; then
  sed -i 's/referral: Option<\&str>/_referral: Option<\&str>/; s/client.signup(email, None, referral)/client.signup(email, None)/' "$root/src/probe.rs"
fi
no_proxy=127.0.0.1,localhost NO_PROXY=127.0.0.1,localhost CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}" \
  cargo test --manifest-path "$root/Cargo.toml" "probe::$case_name"
