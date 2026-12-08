#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PrefixViolation {
    InvalidPrefix,
    OutputLength { expected: usize, actual: usize },
    Changed { index: usize },
}

/// Compare the outputs through the decision at `end - 1` under two
/// different suffixes and with the suffix removed altogether. Each run
/// starts from fresh state. Include warm-up and non-decision events as
/// explicit slots, for instance with `Option`.
pub(crate) fn check_prefix<I: PartialEq, O: PartialEq>(
    run: impl Fn(&[I]) -> Vec<O>,
    original: &[I],
    changed: &[I],
    end: usize,
) -> Result<(), PrefixViolation> {
    let prefix = original
        .get(..end)
        .filter(|prefix| end > 0 && changed.get(..end) == Some(*prefix))
        .ok_or(PrefixViolation::InvalidPrefix)?;

    let expected = run(original);
    if expected.len() != original.len() {
        return Err(PrefixViolation::OutputLength {
            expected: original.len(),
            actual: expected.len(),
        });
    }

    for inputs in [changed, prefix] {
        let outputs = run(inputs);
        if outputs.len() != inputs.len() {
            return Err(PrefixViolation::OutputLength {
                expected: inputs.len(),
                actual: outputs.len(),
            });
        }
        if let Some(index) = expected
            .iter()
            .zip(outputs.iter())
            .take(end)
            .position(|(before, after)| before != after)
        {
            return Err(PrefixViolation::Changed { index });
        }
    }

    Ok(())
}
