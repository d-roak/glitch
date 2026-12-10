---
title: Development setup
description: Install the pinned tools and build from the repository lockfiles.
order: 3
---

# Development setup

Use a full Git checkout from the repository root so archive verification can
read the base commit. Use rustup with [the pinned toolchain](../../../rust-toolchain.toml),
Python 3.12 with uv, and the versions of just, cargo-nextest, cargo-deny, and
cargo-audit in [CI](../../../.github/workflows/ci.yml). Dashboard checks use
CI's Node version and the pnpm version in [the dashboard manifest](../../../web/package.json).
Container checks require Docker with Compose. No trading credentials are needed.

```sh
cargo fetch --locked
cargo fetch --locked --manifest-path crates/glitch-parity/Cargo.toml
uv sync --locked
```

The Python sync builds the Rust-backed research binding. The separate fetch
covers parity tests outside the main Cargo workspace.

For dashboard work, clone [glitch-web](../../../web/) next to this repository, then install and build the bundle.

```sh
pnpm --dir ../glitch-web install --frozen-lockfile --ignore-scripts
pnpm --dir ../glitch-web run build
```

See [testing](testing.md) for the pre-push checks and the
[mock quickstart](../quickstart.md) for a paper replay.
