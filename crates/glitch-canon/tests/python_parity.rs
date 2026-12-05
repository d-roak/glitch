#![allow(
    clippy::disallowed_types,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used
)]

use glitch_canon::{Indent, PyJson, Strict, sha256_hex};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

#[test]
fn million_values_against_cpython() {
    let mut python = Command::new("python3")
        .args([
            "-I",
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/oracle.py"),
        ])
        .stdout(Stdio::piped())
        .spawn()
        .expect("Python 3 is required for parity testing");

    let lines = BufReader::new(python.stdout.take().unwrap()).lines();
    let mut batches = 0;
    for line in lines {
        let line = line.unwrap();
        let (sorted_hash, tail) = line.split_once('\t').unwrap();
        let (ordered_hash, input) = tail.split_once('\t').unwrap();
        let value = Strict::value(input.as_bytes()).unwrap();
        let sorted = PyJson::legacy().encode(&value).unwrap();
        let ordered = PyJson::new(Indent::Compact, false).encode(&value).unwrap();
        assert_eq!(
            sha256_hex(sorted.as_bytes()),
            sorted_hash,
            "sorted batch {batches}"
        );
        assert_eq!(
            sha256_hex(ordered.as_bytes()),
            ordered_hash,
            "ordered batch {batches}"
        );
        batches += 1;
    }
    assert!(python.wait().unwrap().success());
    assert_eq!(batches, 1000);
}
