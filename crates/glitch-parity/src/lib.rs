//! Test-only helpers for comparing canonical outputs from migration adapters.

use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::Path;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vector {
    pub id: String,
    #[serde(rename = "fn")]
    pub function: String,
    pub input: Value,
    pub expected: Value,
}

pub fn load_vectors(path: &Path) -> io::Result<Vec<Vector>> {
    let invalid = |detail: String| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: {detail}", path.display()),
        )
    };
    let mut vectors = Vec::new();
    let mut ids = HashSet::new();
    for (index, line) in BufReader::new(File::open(path)?).lines().enumerate() {
        let vector: Vector = serde_json::from_str(&line?)
            .map_err(|error| invalid(format!("line {}: {error}", index + 1)))?;
        if vector.id.is_empty()
            || vector.function.is_empty()
            || !vector.input.is_object()
            || !ids.insert(vector.id.clone())
        {
            return Err(invalid(format!(
                "line {}: invalid or duplicate vector",
                index + 1
            )));
        }
        vectors.push(vector);
    }
    if vectors.is_empty() {
        return Err(invalid("no vectors".into()));
    }
    Ok(vectors)
}

pub fn assert_bit_exact(actual: &[u8], expected: &[u8]) -> Result<(), String> {
    if actual == expected {
        return Ok(());
    }
    let offset = actual
        .iter()
        .zip(expected)
        .position(|(left, right)| left != right)
        .unwrap_or(actual.len().min(expected.len()));
    Err(format!("canonical bytes differ at offset {offset}"))
}

/// Classification supplied by the adapter's output schema.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Exact,
    Money,
    Diagnostic,
}

/// Opt-in tolerance for one explicitly identified diagnostic of one function.
#[allow(clippy::disallowed_types)]
pub struct ToleranceSpec<'a> {
    function: &'a str,
    field: &'a str,
    absolute: f64,
}

#[allow(clippy::disallowed_types, clippy::float_arithmetic)]
impl<'a> ToleranceSpec<'a> {
    pub fn diagnostic(
        function: &'a str,
        field: &'a str,
        absolute: f64,
        schema: &[(&str, FieldKind)],
    ) -> Result<Self, &'static str> {
        if function.trim().is_empty()
            || field.trim().is_empty()
            || schema.iter().filter(|(path, _)| *path == field).count() != 1
            || !schema.contains(&(field, FieldKind::Diagnostic))
            || !absolute.is_finite()
            || absolute < 0.0
        {
            return Err(
                "tolerance requires a named function, an allowlisted diagnostic and a finite nonnegative bound",
            );
        }
        Ok(Self {
            function,
            field,
            absolute,
        })
    }

    pub fn matches(&self, function: &str, field: &str, actual: f64, expected: f64) -> bool {
        self.function == function
            && self.field == field
            && actual.is_finite()
            && expected.is_finite()
            && (actual - expected).abs() <= self.absolute
    }
}
