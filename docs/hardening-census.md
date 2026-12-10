# Historical regression census

The census distinguishes an observed historical failure from existing coverage
and from a missing revision. Passing a property on current code establishes
current coverage. Historical verification also needs the same assertion to
fail at an identified pre-fix revision.

The GitHub snapshot through merged PR #327 includes 116 closed issues,
114 merged PRs and 180 PR commit entries. The counts exclude closed,
unmerged PRs. The inventory reads issue and PR bodies without a label
filter, checks commit subjects inside merged PRs, and cross-references
first-parent history for fixes made directly on main. The tables track
identified defects, including fixes embedded in feature PRs. A follow-up
check through merged PR #344 found 122 closed issues and 121 merged PRs.
The added PRs provide historical test or proof evidence.

```sh
repo=glitch-trading/glitch-core
gh api --paginate "repos/$repo/issues?state=closed&per_page=100" --jq '.[] | select(.pull_request == null)'
gh api --paginate "repos/$repo/pulls?state=closed&per_page=100" --jq '.[] | select(.merged_at != null) | .number'
gh api --paginate "repos/$repo/pulls/$pr/commits" --jq '.[] | [.sha, .commit.message]'
git log origin/main --first-parent --oneline --regexp-ignore-case --grep='fix\|regression\|incorrect\|repair'
```

Set `pr` to each merged PR number for the commit query. The links below also
include regression PRs opened after that snapshot.

[Hardening ledger](hardening-ledger.md) holds individual red/green runs,
their test paths, and recovery instructions.

## Research, accounting, and journal

| Source | Behavior | Status |
| --- | --- | --- |
| [#13](https://github.com/glitch-trading/glitch-core/issues/13), `fb2ba88` | Backtest input alignment, invalid prices/signals, insolvent-equity recovery, short-history metrics, fill timing and costs. | The generated replacement properties pass on `fb2ba88` and frozen legacy. [Seven mutation reconstructions](hardening-ledger.md#archived-backtest-replacement) fail their targeted checks. Exact pre-fix replay is unverified because the original research gitlink is unavailable. |
| [#23](https://github.com/glitch-trading/glitch-core/issues/23), `690ae57` | Final covered open settles funding before exit. Later funding sees a flat position. | Same property red and green in #282. |
| [#26](https://github.com/glitch-trading/glitch-core/issues/26), `690ae57` | An insolvent control cannot discard candidate evidence. | Property passes on the fixed runner in #287. Pre-fix runner unavailable in Git history. The ledger records its frozen source hash. |
| [#33](https://github.com/glitch-trading/glitch-core/issues/33), `690ae57` | Wall and monotonic durations both bound tick capture, and gaps remain visible. | Commit introducing the collector already includes the fix. The pre-fix source hash is recorded in [the capture provenance](experiments/ticks-001-provenance.json). The generated wall deadline property passes in #297 and detects the missing wall clock under mutation. Exact historical replay still requires the source archive. |
| [#41](https://github.com/glitch-trading/glitch-core/issues/41), [#55](https://github.com/glitch-trading/glitch-core/pull/55) | A journal halt survives restart and blocks exposure increases until an eligible release. | Historical failure and passing generated admission property in #295 and #309. |
| [#42](https://github.com/glitch-trading/glitch-core/issues/42), [#56](https://github.com/glitch-trading/glitch-core/pull/56) | Public snapshot reads use venue-qualified assets and the matching venue baseline. | Historical failure and passing venue-qualified property in #310. |
| [#46](https://github.com/glitch-trading/glitch-core/issues/46), [#60](https://github.com/glitch-trading/glitch-core/pull/60), `d07cb6d` | EMA(3) cutoffs must be integer milliseconds, including values that align exactly as floats or decimals. | Same property red and green in #281. |
| [#48](https://github.com/glitch-trading/glitch-core/pull/48) | A malformed market must preserve other replication trials. | Same property red and green in #283. |
| [#48](https://github.com/glitch-trading/glitch-core/pull/48) | The short-window baseline remains exploratory even after a numerical pass. Coverage and market breadth remain in the denominator. | [Generated pre-fix and fixed comparison](hardening-ledger.md#exploratory-replication-classification). |
| `9ca2d64` | Apply an independent higher-fee stress case to each holdout. | Same property red and green in #291. |
| `9ca2d64` | Reject changed report inputs and unsupported declarations when resuming RWA reports. | Historical red and green in #298 for changed cached report inputs. |
| [#251](https://github.com/glitch-trading/glitch-core/pull/251), `747e0f6` | A paper FOK reserves one rounding quantum per share and honors the exact cash cap. | Same property red and green in #274. Boundary extension landed in #275. |
| [#251](https://github.com/glitch-trading/glitch-core/pull/251), `7d02cb7` | Reject malformed historical public depth query inputs. | [Generated depth-query property](hardening-ledger.md#polymarket-public-depth-queries) fails on the historical parent and passes on the fix. |
| [#266](https://github.com/glitch-trading/glitch-core/pull/266) | A duplicate binary reservation cannot debit cash twice, and verified no-fill cancellation releases it once. | [#296](https://github.com/glitch-trading/glitch-core/issues/296) adds generated retry and cancellation coverage and reruns the historical cash assertion. |

## Study registry ownership

The [source-boundary property](../tools/tests/historical_study_registry_test.py)
checks that the Python study binding delegates registry operations to the lab.
The test fails on `78e8a6c^`, which opens the registry directly and owns
registration and event reading. It passes on `78e8a6c` and current main.
To replay, export the revision's `crates/glitch-py/src/study.rs`, copy the
property into `tools/tests/`, and run it using pytest and Hypothesis.

## Archived spot dust exclusion

The [whale report](experiments/whales-001.md) records an unknown-direction
failure on a spot dust row. The generated properties pass on `0de7402`
and frozen legacy. [Two mutation reconstructions](hardening-ledger.md#archived-spot-dust-exclusion)
fail their targeted checks. Exact pre-fix replay is unverified because
the first committed analyzer already includes the correction.

## Retired product, build, and documentation

| Source | Behavior | Status |
| --- | --- | --- |
| [#5](https://github.com/glitch-trading/glitch-core/pull/5), [#6](https://github.com/glitch-trading/glitch-core/pull/6), `ed481ce` | Auth input validation returns an error on malformed input and credential diagnostics omit key material. | Historical failure and passing parsing and redaction properties in #326. Empty input remains a separate counterexample in #325. |
| `1ac96c2` | The heartbeat address header must carry the funder address, separate from the API-key header. | [Generated source-binding check](../tools/hardening/retired_heartbeat_headers_test.py) fails on `1ac96c2^` and passes on `1ac96c2`. Set `GLITCH_HISTORICAL_ROOT` to the archive and run the test with pytest and Hypothesis. The companion config change added disabled-by-default settings, and the strategy pointer targets a separate submodule. |
| [#11](https://github.com/glitch-trading/glitch-core/pull/11), `56e045a` | Repository CI selects only public packages on a checkout without the private strategy submodule. | The generated package coverage remains pending. Offline counterexample [#306](https://github.com/glitch-trading/glitch-core/issues/306): on the fix commit, Cargo still loads the missing private path dependency before running the selected package. |
| `3309c2f` | An already-verified upstream user takes the verified branch without another signup. | Same generated route property failed on `afa6f96` and passed on `3309c2f`. See [retired waitlist replay](#retired-waitlist-replay). |
| `afa6f96` | Forward referral identifiers and preserve verification state without showing the already-verified prompt. | Generated API property failed on `7a26b9d` and passed on `afa6f96`. Historical browser-state red and green in #397 for storage and panel choice. See [retired waitlist replay](#retired-waitlist-replay). |
| `3d69014` | The health subcommand runs independently of the API startup path. | Historical red and green in #327 for the standalone health subcommand. |
| `d471421` | An empty web public directory is present in the clean Docker build context. | Same clean-context property failed on `201b0a7` and passed on `d471421`. See [retired build replay](#retired-build-replay). |
| `201b0a7` | Docker build context excludes unavailable strategy crates and pins build tools. | [Generated planner and builder checks](../tools/hardening/retired_api_workspace_test.py) fail on `201b0a7^` because private members are missing and pass on `201b0a7` with the scoped manifest and pinned cargo-chef. Set `GLITCH_HISTORICAL_ROOT` to a clean archive and run the test with pytest and Hypothesis. This checks build inputs without starting Docker. |
| `6b43477` | Bootstrap supplies the domain default and preserves explicit configuration. | Same synthetic bootstrap property failed on `fe083e6` and passed on `6b43477`. See [retired build replay](#retired-build-replay). |
| `4f3c874` | Remove broken Optiver course references. | [The source property](../tools/hardening/retired_course_links_test.py) fails on `4f3c874^` and passes on `4f3c874`. It checks removal of the archived video and cross-references, without asserting a historical HTTP response. Set `GLITCH_HISTORICAL_ROOT` to an export of the selected revision and run with pytest and Hypothesis. |
| [#60](https://github.com/glitch-trading/glitch-core/pull/60), `01a5796` | Documentation uses stable references for unavailable artifacts. Four flagged dependency versions were updated. | The file-based lock-floor property failed on `0de7402` and passed on `01a5796`. See [dependency replay](#dependency-replay). The report-link property has historical red and green in #303. |
| [#250](https://github.com/glitch-trading/glitch-core/pull/250) | Existing workspace path dependencies satisfy Cargo deny's version requirement. | Generated checks failed on `65f3b0e` and passed on `b8198a9`. See [dependency replay](#dependency-replay). |

## Additional fixes found in merged PR commits

| Source | Behavior | Historical evidence |
| --- | --- | --- |
| [#50](https://github.com/glitch-trading/glitch-core/pull/50), `c204d86` | Persist the Polymarket journal checkpoint before recording synthetic acknowledgment evidence. | `68944e1` fails and `c204d86` passes in #368. |
| [#51](https://github.com/glitch-trading/glitch-core/pull/51), `8ec6083` | Require increasing edge for each new paper clip and block an addition when prior edge evidence is absent. | Both properties fail on `c204d86` and pass on `8ec6083` in #365. |
| [#247](https://github.com/glitch-trading/glitch-core/pull/247), `c6ad9f0` | Identify the reviewed halt before clearing it. | Historical failure and passing confirmation property in #321. |
| [#247](https://github.com/glitch-trading/glitch-core/pull/247), `c6ad9f0` | Reject acknowledgment and reconciliation while halted. | `793638e` fails and `c6ad9f0` passes in #364. |
| [#247](https://github.com/glitch-trading/glitch-core/pull/247), `c6ad9f0` | Tie the single-use send permit to the committed intent. | `793638e` returns unit and `c6ad9f0` passes the exact-identity property in #378. |
| [#248](https://github.com/glitch-trading/glitch-core/pull/248), [#252](https://github.com/glitch-trading/glitch-core/pull/252), [#253](https://github.com/glitch-trading/glitch-core/pull/253), [#265](https://github.com/glitch-trading/glitch-core/pull/265) | Version six local Cargo dependencies missed by the #250 check. | All six exact historical edges fail before and pass after in #369. |
| [#252](https://github.com/glitch-trading/glitch-core/pull/252), `32487f3` | Run synthetic research outside the source checkout from an installed wheel. | `44c601f` exits 2 and `32487f3` writes the report in #372. |
| [#253](https://github.com/glitch-trading/glitch-core/pull/253), `78e8a6c` | Route Rust lab bindings through the lab-owned study registry. | Ownership property and historical replay in #339. |
| [#269](https://github.com/glitch-trading/glitch-core/pull/269), `325ac7f` | Remove the duplicate statistics dependency that prevented Cargo from parsing the lab manifest. | `f77655b` fails and `325ac7f` passes with the same manifest property in #373. |

## Remaining historical source and coverage gaps

- [#13](https://github.com/glitch-trading/glitch-core/issues/13) needs the original
  `research` submodule revision to establish a pre-fix failure. [#15](https://github.com/glitch-trading/glitch-core/issues/15)
  has historical P&L replay in #393, percentage sizing in #395, flat
  reduce-only routing in #399, and the reconciliation completion fix in #386. The no-op graph exit
  in `4acb192:engine/src/runtime.rs` was retired at `fb2ba88` along with the
  graph interpreter. There is no equivalent graph entry point on the fixed
  side to use for a historical red/green replay.
- [#26](https://github.com/glitch-trading/glitch-core/issues/26) and [#33](https://github.com/glitch-trading/glitch-core/issues/33)
  need the pre-fix `replication.py` and `ticks.py` listed with SHA-256
  fingerprints in the ledger. Mutation failures provide supplemental evidence.
- The [#11](https://github.com/glitch-trading/glitch-core/pull/11) clean-checkout build
  still fails at the claimed fix. See the counterexample below.
- The [#212](https://github.com/glitch-trading/glitch-core/pull/212) follow-up separated
  the locked parity workspace from the binding build and restored Python
  parity discovery. Both historical properties are in #377.
- Review remaining feature-only diffs for behavior changes beyond their
  commit descriptions. A feature lacking a previously existing entry point
  does not by itself establish a historical defect.

## Retired CI package selection counterexample

The original fix changes the Cargo package selection without removing Cargo's
dependency on the missing private strategy manifest. The same workspace
loading error occurs on the parent and on `56e045a`, including when the
test command selects just one public package.

```sh
snapshot=$(mktemp -d)
git archive 56e045ab96b940b5ba69f3a8b1e4133c573470cf | tar -x -C "$snapshot"
(cd "$snapshot" && cargo test --offline --package glitch-core --no-run)
```

Cargo exits 101 because `data` has a path dependency on
`strategies/contrarian-close/Cargo.toml`. That file is absent in an export
without the private submodule. This reproduction concerns the retired
workspace and leaves the current workspace untouched.

## Retired waitlist replay

[#319](https://github.com/glitch-trading/glitch-core/issues/319) replays the original Axum
routes, request/response types, error mapping, and waitlist client from Git.
The [standalone harness](../tools/hardening/retired-waitlist/replay.rs) supplies
only the waitlist field of application state. It dispatches `POST /waitlist`
in-process, and the historical client sends HTTP requests to a Wiremock
listener bound to `127.0.0.1` on an ephemeral port. The runner clears proxy
environment variables and uses synthetic `example.test` identities and URLs.
The stub serves responses without redirects or any external signup service.

Use a clone with all four Git revisions and the repository's Rust toolchain.
Cargo needs the replay lockfile's dependencies in its local cache. If needed,
populate it once with `cargo fetch --locked --manifest-path
tools/hardening/retired-waitlist/Cargo.toml`. The replay itself builds in a
temporary export with `--locked --offline`. It sits outside workspace CI.

```sh
replay=tools/hardening/retired-waitlist/replay.sh
bash "$replay" 'afa6f96^' forwards
bash "$replay" afa6f96 forwards
bash "$replay" '3309c2f^' verified_identity
bash "$replay" 3309c2f verified_identity
bash "$replay" 3309c2f
```

Each property uses 64 generated cases with seed 319 and shrinks failures.
The referral failure reduced to `0@example.test` with code `0` and an
explicit `false` flag. The routing failure reduced to `A+0@Example.test`
with priority 1 and zero referrals.

| Property | Red (exit 101) | Green (exit 0) |
| --- | --- | --- |
| Forward a padded referral URL and serialize the upstream verification flag in the signup response. | `7a26b9d` omits both fields. | `afa6f96` forwards the trimmed referral and returns the upstream boolean. |
| Look up a normalized verified identity and preserve its referral, priority, and count without re-signing it up. | `afa6f96` records `POST` where the property expects only `GET`. The stub models the POST response as unverified. | `3309c2f` makes exactly one matching `GET` and returns the verified record. |

Both properties also pass together on `3309c2f`. The replay covers API output
and upstream routing. It does not evaluate browser local storage or rendering.

## Retired build replay

The [archived Docker setup properties](../tools/hardening/retired_docker_bootstrap_test.py)
need pytest and Hypothesis. Run against the historical export rather than a
live deployment directory.

```sh
snapshot=$(mktemp -d)
git archive "$rev" infra/docker webapp | tar -x -C "$snapshot"
GLITCH_HISTORICAL_ROOT="$snapshot" python -m pytest tools/hardening/retired_docker_bootstrap_test.py -k "$case"
```

For `case=bootstrap_creates`, use `6b43477^` or `6b43477`.
The historical parent lacks the bootstrap. The fix copies the synthetic
defaults, leaves generated existing domains intact, and declares a Compose
fallback. For `case=web_build_copy`, use `d471421^` or `d471421`.
The parent lacks the source directory of the Dockerfile copy step in a
clean export. The fix includes it. These tests do not start Docker.

## Dependency replay

The [dependency constraints properties](../tools/tests/historical_dependency_constraints_test.py)
read lockfile and manifest data directly. For Python, export `uv.lock` at
`01a5796^` or `01a5796` and run the test selected by `-k locked_versions`.
The historical parent fails the first repaired version floor. These floors
only record the versions from the historical repair. They make no claim
about current advisories.

For Rust, export `Cargo.toml` and `crates/` at `b8198a9^` or `b8198a9`
and select `-k cargo_path_dependencies`. The parent fails with an
unversioned `glitch-collect` → `glitch-data` path. Both replays copy
the same test to `tools/tests/` in the export and use the current
test environment. They do not install the historical dependencies.

## Frozen input and wheel CLI repairs

The [frozen source and wheel properties](../tools/tests/historical_freeze_and_wheel_test.py)
cover these fixes embedded in the Rust transition PRs. Each property reads
the original exported files, with no package build or dependency imports.

| Source | Historical failure | Passing revision |
| --- | --- | --- |
| [#253](https://github.com/glitch-trading/glitch-core/pull/253), frozen `data.py` and `batch.py` | `ab609cf` changed bytes covered by the original replication provenance. Its `batch.py` hash differs from the frozen digest. | `f4a68e5` and the archived files match both original hashes. |
| [#253](https://github.com/glitch-trading/glitch-core/pull/253), parity entry point | `f608b6b` directly imports `quant.lab_batch` from the wheel CLI. | `ab609cf` removes the checkout-only module import. |
| [#252](https://github.com/glitch-trading/glitch-core/pull/252), synthetic scenarios | `44c601f` directly imports `quant.polymarket_research` from the wheel CLI. | `32487f3` routes scenarios through the native binding. |

For a historical replay, export the revision with `git archive`, copy
the test to `tools/tests/`, and run it in the current test environment.
Select `-k historical_input_source_hashes` for the first row and
`-k wheel_cli` for the other two. Current main passes both properties.

## Retired auth parser replay

The [auth properties](../tools/hardening/retired_auth_probe.rs) use fabricated
values, the exported auth and input types, and a stand-in for the parent
crate's error variant. The [replay script](../tools/hardening/replay_retired_auth.sh)
compiles the source in isolation.

```sh
sh tools/hardening/replay_retired_auth.sh ed481ce^ invalid_base64_returns_error_without_panicking
sh tools/hardening/replay_retired_auth.sh ed481ce invalid_base64_returns_error_without_panicking
sh tools/hardening/replay_retired_auth.sh 63bc5cd^ debug_output_hides_fabricated_credential_values
sh tools/hardening/replay_retired_auth.sh 63bc5cd debug_output_hides_fabricated_credential_values
```

Invalid Base64 panics before `ed481ce` and returns an error afterward. The
parent of `63bc5cd` prints the synthetic fields in debug formatting. The
fixed formatter redacts them.

[Counterexample #325](https://github.com/glitch-trading/glitch-core/issues/325) records
the empty-input regression that survives `ed481ce`. Reproduce with
`sh tools/hardening/replay_retired_auth.sh ed481ce empty_key_is_rejected -- --ignored`.
No client or request is created.

## Retired health subcommand replay

The [health property](../tools/hardening/retired_api_health_test.py) directs
the standalone probe to a loopback-only fake endpoint. Generated successful
responses produce exit 0 and generated HTTP errors produce exit 1.

```sh
snapshot=$(mktemp -d)
git archive "$rev" api libs/core risk | tar -x -C "$snapshot"
git show 201b0a7:infra/docker/Cargo.api.toml > "$snapshot/Cargo.toml"
cargo build --manifest-path "$snapshot/Cargo.toml" --bin glitch-api
GLITCH_HISTORICAL_API="$snapshot/target/debug/glitch-api" python -m pytest tools/hardening/retired_api_health_test.py
```

The small workspace manifest adapts both exports to a checkout without the
retired private submodules. `d471421` exits 2 because it lacks the command.
`3d69014` passes with the same test. No container or service deployment is
started.

## Retired waitlist transport replay

The loopback-only [properties](../tools/hardening/retired_waitlist_probe.rs)
cover referral forwarding and the already-verified early return. The
[replay script](../tools/hardening/replay_retired_waitlist.sh) extracts
the original module without restoring it to the application.

```sh
sh tools/hardening/replay_retired_waitlist.sh afa6f96^ signup_preserves_generated_referral
sh tools/hardening/replay_retired_waitlist.sh afa6f96 signup_preserves_generated_referral
sh tools/hardening/replay_retired_waitlist.sh afa6f96 verified_identity_avoids_reposting
sh tools/hardening/replay_retired_waitlist.sh 3309c2f verified_identity_avoids_reposting
```

The parent of `afa6f96` omits the generated referral in its POST body.
The old API adapter supplies its two supported arguments. `afa6f96` forwards
the referral but re-POSTs an already-verified identity. `3309c2f` returns the
verified result from the synthetic GET and sends no POST in that case. These
tests exercise the retired upstream client. The old browser verification
presentation is outside their scope.
