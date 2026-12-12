---
title: Architecture
description: See which parts of glitch own research, paper accounting, data, and operator access.
order: 1
---

glitch is a crypto-first research and paper system. Collection includes RWA markets on crypto venues. Live eligibility is false.

The [manual execution decision](../../adr/phased-execution.md#manual-operator-execution)
records the planned private operator boundary. The research and paper paths
remain isolated from order submission.

```text
Python strategy code                 Native research tools
        |                                     |
        | signals via runner or PyO3          |
        v                                     v
Rust: validate data -> simulate fills and costs -> record evidence
```

[The Rust and Python split](core-and-strategies.md) maps the crates and explains where accounting runs. [Research data flow](research-data-flow.md) follows an attempt from archived data to the dashboard. [Storage](storage.md) describes the records that preserve that attempt.

[Compose topology](compose-topology.md) maps the running services. [Proxy request path](proxy-request-path.md) shows how dashboard requests reach them. [Strategy sandbox](strategy-sandbox.md) explains what authored Python can access and which components it must trust.
[EVM chain profiles](chain-profiles.md) describes the validated, block-specific rules for paper and shadow decisions.
[Offline ordering bids](ordering-bids.md) describes the mechanism-specific win curves and unsigned shadow evidence.
