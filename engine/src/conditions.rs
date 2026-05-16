//! Boolean condition evaluators. Most variants are pure functions of
//! the current numeric / boolean node values; the three crossing
//! variants (`crosses_above`, `crosses_below`, `crossover`) need
//! previous-tick memory and so live as a `ConditionEvaluator` enum that
//! carries its own state.
//!
//! Evaluators return `None` while inputs are missing (sources still
//! warming up). The interpreter treats `None` as "trigger is not true"
//! when computing false→true transitions on action triggers.

use std::collections::HashMap;

use rust_decimal::Decimal;

use crate::graph::{Condition, NodeId};

#[derive(Debug, Clone)]
pub enum ConditionEvaluator {
    Lt {
        input: NodeId,
        value: Decimal,
    },
    Gt {
        input: NodeId,
        value: Decimal,
    },
    Between {
        input: NodeId,
        low: Decimal,
        high: Decimal,
    },
    CrossesAbove {
        input: NodeId,
        value: Decimal,
        prev: Option<Decimal>,
    },
    CrossesBelow {
        input: NodeId,
        value: Decimal,
        prev: Option<Decimal>,
    },
    Crossover {
        a: NodeId,
        b: NodeId,
        prev: Option<(Decimal, Decimal)>,
    },
    And {
        inputs: Vec<NodeId>,
    },
    Or {
        inputs: Vec<NodeId>,
    },
    Not {
        input: NodeId,
    },
}

impl ConditionEvaluator {
    pub fn for_condition(c: &Condition) -> Self {
        match c {
            Condition::Lt { input, value } => Self::Lt {
                input: input.clone(),
                value: *value,
            },
            Condition::Gt { input, value } => Self::Gt {
                input: input.clone(),
                value: *value,
            },
            Condition::Between { input, low, high } => Self::Between {
                input: input.clone(),
                low: *low,
                high: *high,
            },
            Condition::CrossesAbove { input, value } => Self::CrossesAbove {
                input: input.clone(),
                value: *value,
                prev: None,
            },
            Condition::CrossesBelow { input, value } => Self::CrossesBelow {
                input: input.clone(),
                value: *value,
                prev: None,
            },
            Condition::Crossover { a, b } => Self::Crossover {
                a: a.clone(),
                b: b.clone(),
                prev: None,
            },
            Condition::And { inputs } => Self::And {
                inputs: inputs.clone(),
            },
            Condition::Or { inputs } => Self::Or {
                inputs: inputs.clone(),
            },
            Condition::Not { input } => Self::Not {
                input: input.clone(),
            },
        }
    }

    /// Evaluate against the current node-value snapshots. Returns
    /// `None` until enough inputs are present.
    ///
    /// State (used by the crossing variants) is updated only when this
    /// returns `Some`, so a warming-up tick doesn't poison the prior
    /// sample.
    pub fn evaluate(
        &mut self,
        numeric: &HashMap<NodeId, Decimal>,
        boolean: &HashMap<NodeId, bool>,
    ) -> Option<bool> {
        match self {
            Self::Lt { input, value } => numeric.get(input).map(|v| *v < *value),
            Self::Gt { input, value } => numeric.get(input).map(|v| *v > *value),
            Self::Between { input, low, high } => {
                numeric.get(input).map(|v| *v >= *low && *v <= *high)
            }
            Self::CrossesAbove { input, value, prev } => {
                let cur = *numeric.get(input)?;
                let fired = match *prev {
                    Some(p) => p < *value && cur >= *value,
                    None => false,
                };
                *prev = Some(cur);
                Some(fired)
            }
            Self::CrossesBelow { input, value, prev } => {
                let cur = *numeric.get(input)?;
                let fired = match *prev {
                    Some(p) => p > *value && cur <= *value,
                    None => false,
                };
                *prev = Some(cur);
                Some(fired)
            }
            Self::Crossover { a, b, prev } => {
                let ca = *numeric.get(a)?;
                let cb = *numeric.get(b)?;
                let fired = match *prev {
                    Some((pa, pb)) => (pa <= pb && ca > cb) || (pa >= pb && ca < cb),
                    None => false,
                };
                *prev = Some((ca, cb));
                Some(fired)
            }
            Self::And { inputs } => {
                let mut all = true;
                for id in inputs {
                    let v = *boolean.get(id)?;
                    all &= v;
                }
                Some(all)
            }
            Self::Or { inputs } => {
                let mut any = false;
                for id in inputs {
                    let v = *boolean.get(id)?;
                    any |= v;
                }
                Some(any)
            }
            Self::Not { input } => boolean.get(input).map(|v| !*v),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    fn nmap(pairs: &[(&str, Decimal)]) -> HashMap<NodeId, Decimal> {
        pairs.iter().map(|(k, v)| ((*k).into(), *v)).collect()
    }

    fn bmap(pairs: &[(&str, bool)]) -> HashMap<NodeId, bool> {
        pairs.iter().map(|(k, v)| ((*k).into(), *v)).collect()
    }

    #[test]
    fn lt_basic() {
        let mut e = ConditionEvaluator::for_condition(&Condition::Lt {
            input: "x".into(),
            value: d("0"),
        });
        let empty = HashMap::new();
        assert_eq!(e.evaluate(&nmap(&[("x", d("-1"))]), &empty), Some(true));
        assert_eq!(e.evaluate(&nmap(&[("x", d("1"))]), &empty), Some(false));
    }

    #[test]
    fn between_inclusive() {
        let mut e = ConditionEvaluator::for_condition(&Condition::Between {
            input: "x".into(),
            low: d("0"),
            high: d("10"),
        });
        let empty = HashMap::new();
        assert_eq!(e.evaluate(&nmap(&[("x", d("0"))]), &empty), Some(true));
        assert_eq!(e.evaluate(&nmap(&[("x", d("10"))]), &empty), Some(true));
        assert_eq!(e.evaluate(&nmap(&[("x", d("11"))]), &empty), Some(false));
    }

    #[test]
    fn crosses_above_needs_prior_tick() {
        let mut e = ConditionEvaluator::for_condition(&Condition::CrossesAbove {
            input: "x".into(),
            value: d("100"),
        });
        let empty = HashMap::new();
        // First tick: no prior, can't fire.
        assert_eq!(e.evaluate(&nmap(&[("x", d("50"))]), &empty), Some(false));
        assert_eq!(e.evaluate(&nmap(&[("x", d("99"))]), &empty), Some(false));
        // Cross the threshold.
        assert_eq!(e.evaluate(&nmap(&[("x", d("101"))]), &empty), Some(true));
        // Still above; does not fire again.
        assert_eq!(e.evaluate(&nmap(&[("x", d("105"))]), &empty), Some(false));
    }

    #[test]
    fn crosses_below_fires_on_downward_break() {
        let mut e = ConditionEvaluator::for_condition(&Condition::CrossesBelow {
            input: "x".into(),
            value: d("100"),
        });
        let empty = HashMap::new();
        assert_eq!(e.evaluate(&nmap(&[("x", d("110"))]), &empty), Some(false));
        assert_eq!(e.evaluate(&nmap(&[("x", d("99"))]), &empty), Some(true));
        assert_eq!(e.evaluate(&nmap(&[("x", d("80"))]), &empty), Some(false));
    }

    #[test]
    fn crossover_fires_in_both_directions() {
        let mut e = ConditionEvaluator::for_condition(&Condition::Crossover {
            a: "a".into(),
            b: "b".into(),
        });
        let empty = HashMap::new();
        e.evaluate(&nmap(&[("a", d("1")), ("b", d("2"))]), &empty);
        let up = e.evaluate(&nmap(&[("a", d("3")), ("b", d("2"))]), &empty);
        assert_eq!(up, Some(true));
        let down = e.evaluate(&nmap(&[("a", d("1")), ("b", d("2"))]), &empty);
        assert_eq!(down, Some(true));
    }

    #[test]
    fn and_or_not_compose_booleans() {
        let mut and_e = ConditionEvaluator::for_condition(&Condition::And {
            inputs: vec!["x".into(), "y".into()],
        });
        let mut or_e = ConditionEvaluator::for_condition(&Condition::Or {
            inputs: vec!["x".into(), "y".into()],
        });
        let mut not_e = ConditionEvaluator::for_condition(&Condition::Not { input: "x".into() });
        let empty_n = HashMap::new();
        assert_eq!(
            and_e.evaluate(&empty_n, &bmap(&[("x", true), ("y", false)])),
            Some(false)
        );
        assert_eq!(
            and_e.evaluate(&empty_n, &bmap(&[("x", true), ("y", true)])),
            Some(true)
        );
        assert_eq!(
            or_e.evaluate(&empty_n, &bmap(&[("x", false), ("y", true)])),
            Some(true)
        );
        assert_eq!(not_e.evaluate(&empty_n, &bmap(&[("x", true)])), Some(false));
    }

    #[test]
    fn returns_none_while_inputs_missing() {
        let mut e = ConditionEvaluator::for_condition(&Condition::Lt {
            input: "x".into(),
            value: d("0"),
        });
        assert_eq!(e.evaluate(&HashMap::new(), &HashMap::new()), None);
    }
}
