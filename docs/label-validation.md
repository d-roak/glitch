# Label-interval validation

Freeze a research declaration before inspecting evaluation results. Use the
`label_intervals` splitter with all five fields specified, for example:

```toml
splitter = "label_intervals"

[validation]
groups = 6
test_groups = 2
initial_train_groups = 1
embargo_ms = 3600000
max_label_horizon_ms = 1200000
```

All fields enter the canonical declaration SHA-256. These values illustrate the
format only. Choose the embargo before looking at results, using at least the
declared maximum label horizon and allowing for feature dependence. Supply the
complete information interval from the first observation used for the label
through the last, including opening and settlement windows when applicable.
Input intervals are sorted by start time, with input order breaking ties.
Track the dataset and its provenance separately. Exchange candles or ticks
used in place of Chainlink or Binance settlement inputs are proxies.

## Index rules

- Partition rows into chronological groups. The last group holds the remainder.
  Walk-forward uses expanding training and tests the next group after the initial
  training groups. It has no post-test training rows to embargo.
- Purge whenever `train.start <= test.end && test.start <= train.end`. A shared
  endpoint is shared information. For each held-out group, also exclude training
  starts in `(latest_label_end, latest_label_end + embargo_ms]`. Test intervals
  and embargoes are unioned without filling gaps.
- CPCV enumerates the unordered choices of `k` held-out groups from `N` groups.
  There are `C(N,k)` splits and `C(N-1,k-1) = C(N,k) * k / N` paths because each
  group occurs in exactly that many splits. Assign the nth split occurrence of
  each group to the nth path. Paths share data and may share fitted models.
  Treat their outcomes as dependent.
- Empty training sets remain in the plan so an evaluator can record them as
  untestable. Reject malformed labels, timestamp overflow and plans above ten
  million row visits.

The closed-interval overlap and CPCV construction follow chapters 7 and 12 of
[López de Prado, *Advances in Financial Machine Learning* (2018)](https://agorism.dev/book/finance/ml/Marcos%20Lopez%20de%20Prado%20-%20Advances%20in%20Financial%20Machine%20Learning-Wiley%20%282018%29.pdf).
The millisecond embargo and its minimum are repository choices.

## Use from the research layer

Rust callers can invoke `StudyDeclaration::validation_plan`. In Python, pass
the UTF-8 bytes returned by encoding the canonical JSON from
`glitch._native.freeze_study` and the ordered timestamp pairs to
`glitch._native.plan_validation`. It returns the declaration hash and a JSON
index plan. The plan lists walk-forward and CPCV splits with zero-based training
indices and half-open test row ranges. Each path lists one CPCV split index per
group in chronological order. All values are integers.

Use `glitch.techniques.lookahead.assert_causal` on small immutable fixtures in
availability order. It compares all prefix outputs after extending the
available data with perturbed future rows and after truncating at each cutoff.
Group inputs with a shared availability timestamp. Each fixture and
perturbation exercises specific behavior and cannot prove causality for all
inputs.

The index plan supplies no scores. An evaluator still needs to record every
predeclared grid cell and failed trial in the ledger, report outcomes by block
and path, and measure path dependence before drawing statistical conclusions.
Previously inspected history remains exploratory.
