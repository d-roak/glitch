---
title: Research data flow
description: Follow market observations from public collectors through paper replay to stored dashboard evidence.
order: 3
---

```text
Public collectors -> validated archive -> feeds supervisor
                                           |  ^ signals
                              selected rows|  |
                                           v  |
                                        Python runner
                                           |
                          supervisor uses signals for Rust paper replay
                                           |
                        +------------------+-----------------+
                        v                                    v
                  jobs.sqlite3                         research registry
                  feeds dashboard                      snapshot -> Lab dashboard
```

1. [Collectors](../../data-feeds.md) record market data and coverage. The requested replay window must be available in the archive.
2. Feeds reserves a trial in the registry before replay. The runner receives selected hourly rows and returns signals. Rust models paper fills and costs after feeds validates the signals.
3. Feeds stores detailed paper fills and equity in the jobs database and appends the outcome to the registry. A settled export lets Lab display the evidence as of the snapshot.

In the [synthetic hourly replay fixture](../../../python/tests/hourly_replay_test.py), buying and selling 0.24 units at 100 with a fee of 10 basis points costs 0.024 per fill. Starting equity of 100 becomes 99.952 before funding. This checks fee accounting. The fixture supplies no observed fills or evidence of expected returns.

See [dashboard backtest evidence](../../dashboard-research-evidence.md) for reservation, failure, and snapshot behavior.
