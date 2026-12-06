#!/bin/sh
set -eu
rev=$1
case_name=$2
shift 2
checkout=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
root=$(mktemp -d)
trap 'rm -rf -- "$root"' EXIT
cd "$checkout"
mkdir -p "$root/src" "$root/tests"
git show "$rev:execution/polymarket/src/auth.rs" > "$root/src/auth.rs"
git show "$rev:execution/polymarket/src/types.rs" > "$root/src/types.rs"
cp tools/hardening/retired_auth_probe.rs "$root/tests/probe.rs"
cat > "$root/src/lib.rs" <<'RS'
extern crate self as glitch_execution;
pub mod auth;
pub mod types;
pub mod error {
    // The exported module only constructs this variant from the parent crate.
    #[derive(Debug)]
    pub enum ExecutionError {
        Auth(String),
    }
}
RS
cat > "$root/Cargo.toml" <<'TOML'
[package]
name = "glitch-historical-auth-probe"
version = "0.1.0"
edition = "2021"
[workspace]
[dependencies]
base64 = "0.22"
chrono = "0.4"
hmac = "0.12"
serde = { version = "1", features = ["derive"] }
sha2 = "0.10"
[dev-dependencies]
proptest = "1"
TOML
if ! grep -q 'Result<L2Headers' "$root/src/auth.rs"; then
  sed -i 's/auth::build_l2_headers(creds, "GET", "\/synthetic", "").is_err()/let _ = auth::build_l2_headers(creds, "GET", "\/synthetic", ""); false/' "$root/tests/probe.rs"
fi
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}" cargo test \
  --manifest-path "$root/Cargo.toml" --test probe "$case_name" "$@"
