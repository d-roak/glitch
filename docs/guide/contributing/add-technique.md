---
title: Add a technique
description: Declare and test a versioned technique for offline research.
order: 6
---

# Add a technique

- [ ] Choose the layer and implement its typed interface in
  [the Lab protocols](../../../python/src/glitch/lab/protocols.py). Use
  [point-in-time inputs](../concepts/point-in-time.md) and declare required
  instruments, intervals, history, and market inputs.
- [ ] Supply an explicit [technique specification](../../../python/src/glitch/lab/techniques.py)
  to the caller's registry. Give it a unique ID, positive version, closed
  parameter schema, and label source. Preserve existing study declarations.
- [ ] Test malformed parameters, insufficient history, and the decision
  timestamp boundary. The [registry tests](../../../python/src/glitch/lab/techniques_test.py)
  accept a declared decimal threshold of 0.12 and reject a float with the
  same displayed value.
- [ ] Record costs, controls, and trial results through the
  [research loop](../../research-loop.md). Preserve failures and keep live
  eligibility false.
