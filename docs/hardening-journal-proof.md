# Journal transition invariants

[The SMT model](../tools/hardening/proofs/journal_transition.smt2) transcribes
the state table and local guards from
[`glitch-journal`](../crates/glitch-journal/src/lib.rs). Run it with
`z3 tools/hardening/proofs/journal_transition.smt2`. Z3 4.15.4 returned
`sat` for six applicability queries and `unsat` for all six negated claims.

| Model claim | Scope |
| --- | --- |
| A halt blocks record and transition operations. | For any modeled client state, neither operation changes its history or produces a permit when the halt flag is active. |
| A terminal history is absorbing. | Rejection, verified fill, verified cancellation and venue rejection have no outgoing state-changing transition. |
| An absent client first becomes pending only upon admission. | Producing the first pending event requires completion of the admission transaction and issues its permit. |
| An operation without a completed commit appends nothing. | The atomic commit predicate gates both kinds of event appends, including an observation that repeats the current state. |
| A persisted client ID cannot receive another permit. | Admission requires an absent ID. |
| Whether a permit was issued agrees with whether its ID is persisted. | The relation holds for an initially absent ID and is preserved by each modeled operation. |

The construction treats SQLite transaction and lock behavior as inputs.
It does not prove atomic disk recovery, caller authentication,
operator halt release, or venue evidence. The Rust [state-table tests](../crates/glitch-journal/src/tests.rs)
and [crash recovery tests](../crates/glitch-journal/tests/recovery.rs)
exercise the implementation. [The invariant inventory](https://github.com/glitch-trading/glitch-core/pull/344)
tracks the remaining end-to-end obligations.
