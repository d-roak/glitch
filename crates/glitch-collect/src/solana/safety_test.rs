#![allow(clippy::unwrap_used)]

use super::*;
use crate::RequestBudget;
use std::io::{BufRead, BufReader, Read};
use std::net::TcpListener;
use std::thread;

const MINT: &str = "4vJ9JU1bJJE96FWSJKvHsmmFADCg4gpZQff4P3bkLKi";

#[test]
fn recorder_emits_only_the_three_allowed_requests() {
    let (mut recorder, server, _directory) = fixture(&[200, 200, 200]);
    let mut budget = RequestBudget::new(3).unwrap();
    let mut out = Vec::new();
    recorder
        .record(MINT, &mut budget.scope(), &mut out)
        .unwrap();
    let requests = server.join().unwrap();
    assert_eq!(
        requests
            .iter()
            .map(|request| request["method"].as_str())
            .collect::<Vec<_>>(),
        [
            Some("getAccountInfo"),
            Some("getTokenSupply"),
            Some("getTokenLargestAccounts")
        ]
    );
    for request in &requests {
        assert_eq!(
            request.pointer("/params/0").and_then(Value::as_str),
            Some(MINT)
        );
        assert_eq!(
            request
                .pointer("/params/1/commitment")
                .and_then(Value::as_str),
            Some("finalized")
        );
    }
    assert_eq!(
        requests
            .first()
            .and_then(|request| request.pointer("/params/1/encoding"))
            .and_then(Value::as_str),
        Some("base64")
    );
    let records: Vec<Value> = out
        .lines()
        .map(|line| serde_json::from_str(&line.unwrap()).unwrap())
        .collect();
    let responses: Vec<_> = records
        .iter()
        .map(|record| record["response"].as_str().unwrap().as_bytes())
        .collect();
    let [mint, supply, ranked]: [&[u8]; 3] = responses.try_into().unwrap();
    let features = glitch_data::solana::token_safety(MINT, mint, supply, ranked, 2).unwrap();
    assert_eq!(features.top_ten.amount, 190);
    assert_eq!(budget.requests(), 3);
}

#[test]
fn budget_and_http_429_stop_without_retry() {
    for (status, limit) in [(429, 3), (200, 1)] {
        let (mut recorder, server, _directory) = fixture(&[status]);
        let mut budget = RequestBudget::new(limit).unwrap();
        let mut out = Vec::new();
        let error = recorder
            .record(MINT, &mut budget.scope(), &mut out)
            .unwrap_err();
        assert!(matches!(
            (status, error),
            (429, Error::RateLimited) | (200, Error::BudgetExhausted)
        ));
        let mut fresh_budget = RequestBudget::new(3).unwrap();
        assert!(
            recorder
                .record(MINT, &mut fresh_budget.scope(), &mut out)
                .is_err()
        );
        assert_eq!(fresh_budget.requests(), 0);
        assert_eq!(budget.requests(), 1);
        assert_eq!(server.join().unwrap().len(), 1);
        assert_eq!(out.lines().count(), usize::from(status == 200));
    }
}

fn fixture(
    statuses: &[u16],
) -> (
    SolanaRecorder,
    thread::JoinHandle<Vec<Value>>,
    tempfile::TempDir,
) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let statuses = statuses.to_vec();
    let server = thread::spawn(move || {
        let replies: Vec<Value> = serde_json::from_str(include_str!(
            "../../../glitch-data/tests/fixtures/solana/revoked.json"
        ))
        .unwrap();
        statuses.into_iter().zip(replies).map(|(status, response)| {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            let mut length = 0;
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.strip_prefix("content-length: ") {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let response = response.to_string();
            write!(stream, "HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}", response.len()).unwrap();
            serde_json::from_slice(&body).unwrap()
        }).collect()
    });
    let directory = tempfile::tempdir().unwrap();
    let endpoint = format!("http://{address}");
    let transport =
        PublicClient::with_endpoint(endpoint.clone(), Pacer::at(directory.path().join("pace")))
            .unwrap();
    let recorder = SolanaRecorder {
        transport,
        endpoint,
        budget_exhausted: false,
        interval: Duration::ZERO,
        last_attempt: None,
    };
    (recorder, server, directory)
}
