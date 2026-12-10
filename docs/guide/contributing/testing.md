---
title: Testing changes
description: Choose checks for reproducibility, rejection behavior, mock providers, and container integration.
order: 4
---

# Testing changes

Run the [pre-push check](../../../justfile) and check the golden archive against
the base branch from the repository root.

```sh
just verify
python3 -m tools.golden.export verify --base origin/main
```

| Check | What it exercises |
| --- | --- |
| Golden fixtures | Compare fixed inputs and exact expected outputs, including rejection cases. The archive check verifies digests and the unchanged manifest prefix. Follow the [fixture procedure](../../golden-fixtures.md) when appending a version. |
| Property tests | Generate inputs and check an invariant across them. The impact-model tests check that estimated cost is monotone and inferred capacity respects the cost budget. |
| Mock providers | Substitute offline responses at network edges. Run the normal parsing and archive paths and label the output as mock. See [mock feeds](../../data-feeds/mock.md). |
| Container checks | CI does not build the feeds, Lab or strategy runner images. Run `bash deploy/check-feeds-container.sh` and `bash deploy/check-recordings-container.sh` locally with Docker before changing deploy files, the sandbox or container wiring; set `GLITCH_WEB_DIR` if glitch-web is not at `../glitch-web`. The [workflow](../../../.github/workflows/ci.yml) still checks the container terminal. |

Add rejection and accounting regressions before changing financial behavior.
For an example, run the [paper-sizing tests](../../../crates/glitch-risk/tests/paper_sizing.rs).

```sh
cargo test --locked --offline -p glitch-risk --test paper_sizing
```

One fixed test expects a modeled impact rate of 0.002 on a notional of 10,000,
so the modeled cost is 20. This checks arithmetic on synthetic inputs. It
provides no evidence of real fills, profitability, or live eligibility.
