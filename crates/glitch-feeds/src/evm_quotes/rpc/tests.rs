#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    io::{BufRead, BufReader, Read as _, Write as _},
    net::{Ipv4Addr, TcpListener, TcpStream},
};

use serde_json::json;

use super::*;

const TARGET: &str = "0x0000000000000000000000000000000000000001";

fn config(endpoint: &str) -> String {
    format!("chain_id = 1\nendpoint = {endpoint:?}\ncontracts = [{TARGET:?}]")
}

fn request(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
}

#[test]
fn operator_configuration_rejects_unsafe_urls_and_unknown_fields() {
    for unsafe_url in [
        "http://example.com/",
        "https://127.1/",
        "https://2130706433/",
        "https://10.1.2.3/",
        "https://100.64.5.6/",
        "https://169.254.169.254/",
        "https://[::ffff:7f00:1]/",
        "https://[fd7a:115c:a1e0::1]/",
        "https://[fe80::1]/",
        "https://[2002:7f00:1::]/",
        "https://node.example.ts.net/",
        "https://example.localhost/",
        "https://user:password@example.com/",
        "https://example.com/#fragment",
    ] {
        assert!(matches!(
            Transport::parse(&config(unsafe_url)),
            Err(Failure::InvalidConfiguration)
        ));
    }
    for public in [
        "https://example.com/key?token=x",
        "https://1.1.1.1/",
        "https://[2606:4700::1111]/",
    ] {
        assert!(Transport::parse(&config(public)).is_ok());
    }
    let valid = config("https://example.com/key");
    assert!(Transport::parse(&format!("{valid}\nunknown = 1")).is_err());
    assert!(Transport::parse(&valid.replace(TARGET, "0x0")).is_err());
    assert!(Transport::parse(&valid.replace("chain_id = 1", "chain_id = 0")).is_err());
}

#[test]
fn read_gate_limits_rpc_methods_contracts_and_parameter_shapes() {
    let contracts = HashSet::from([TARGET.to_owned()]);
    let hash = format!("0x{}", "ab".repeat(32));
    let accept = |method, params| allowed_request(&request(method, params), &contracts);
    assert!(accept("eth_chainId", json!([])));
    assert!(accept("eth_blockNumber", json!([])));
    assert!(accept("eth_getBlockByNumber", json!(["0x12", false])));
    assert!(accept(
        "eth_call",
        json!([{"to": TARGET, "data": "0xabcd"}, "0x12"])
    ));
    assert!(accept(
        "eth_getLogs",
        json!([{"address": TARGET, "blockHash": hash, "topics": [hash]}])
    ));
    assert!(accept(
        "eth_call",
        json!([{"to": TARGET, "data": "0xabcd"}, {"blockHash": hash, "requireCanonical": true}])
    ));
    for selector in [
        json!({"blockHash": hash}),
        json!({"blockHash": hash, "requireCanonical": false}),
        json!({"blockHash": "0x12", "requireCanonical": true}),
        json!({"blockNumber": "0x12", "requireCanonical": true}),
        json!({"blockHash": hash, "requireCanonical": true, "extra": 1}),
    ] {
        assert!(!accept(
            "eth_call",
            json!([{"to": TARGET, "data": "0xabcd"}, selector])
        ));
    }

    assert!(!accept("eth_sendRawTransaction", json!(["0xabcd"])));
    assert!(!accept("eth_getBlockByNumber", json!(["latest", false])));
    assert!(!accept("eth_getBlockByNumber", json!(["0x12", true])));
    assert!(!accept(
        "eth_call",
        json!([{"to": TARGET, "data": "0xabcd"}, "latest"])
    ));
    assert!(!accept(
        "eth_call",
        json!([{"to": TARGET, "data": "0xabcd", "value": "0x0"}, "0x12"])
    ));
    assert!(!accept(
        "eth_call",
        json!([{"to": "0x0000000000000000000000000000000000000002", "data": "0xabcd"}, "0x12"])
    ));
    assert!(!accept(
        "eth_getLogs",
        json!([{"address": TARGET, "fromBlock": "0x0", "toBlock": "latest"}])
    ));
    assert!(!accept(
        "eth_getLogs",
        json!([{"address": [TARGET], "blockHash": hash, "topics": [hash]}])
    ));
}

fn mock_server() -> (TcpListener, Transport) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let mut transport = Transport::parse(&config("https://example.com")).unwrap();
    // Only the test can replace the endpoint and HTTPS client. The normal
    // operator parser always uses the production URL and DNS policy.
    transport.endpoint = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    transport.client = client_builder().build().unwrap();
    (listener, transport)
}

fn receive(stream: &mut TcpStream) -> Value {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(stream);
    let mut length = None;
    loop {
        let mut line = String::new();
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = Some(value.trim().parse::<usize>().unwrap());
        }
    }
    let mut body = vec![0; length.unwrap()];
    reader.read_exact(&mut body).unwrap();
    serde_json::from_slice(&body).unwrap()
}

#[test]
fn http_wire_drives_pinned_quote_batch_and_429_stops_the_client() {
    use super::super::{MOCK_DIRECTIONS, MOCK_VENUES, Sample, calldata, sample};

    let (listener, mut transport) = mock_server();
    let venue = MOCK_VENUES.first().unwrap();
    let (input, output, sizes) = MOCK_DIRECTIONS.first().unwrap();
    let data = calldata(venue.abi, input, output, *sizes.first().unwrap()).unwrap();
    let hash = format!("0x{}", "11".repeat(32));
    let call = request(
        "eth_call",
        json!([{"to": TARGET, "data": data}, {"blockHash": hash, "requireCanonical": true}]),
    );
    let expected_call = call.clone();
    let server = thread::spawn(move || {
        for (method, params, result) in [
            ("eth_chainId", json!([]), json!("0x1")),
            ("eth_blockNumber", json!([]), json!("0x12")),
            (
                "eth_getBlockByNumber",
                json!(["0x12", false]),
                json!({"number": "0x12", "timestamp": "0x1234", "hash": hash.clone()}),
            ),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            assert_eq!(receive(&mut stream), request(method, params));
            let body = json!({"jsonrpc": "2.0", "id": 1, "result": result}).to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
        let (mut stream, _) = listener.accept().unwrap();
        assert_eq!(receive(&mut stream), expected_call);
        stream
            .write_all(b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
    });
    let chain_id = transport.chain_id;
    let batch = sample(
        &mut |value| transport.request(value),
        chain_id,
        std::slice::from_ref(venue),
        MOCK_DIRECTIONS,
    )
    .unwrap();
    assert_eq!(batch.block, "0x12");
    assert_eq!(batch.samples.len(), 6);
    assert!(batch.samples.iter().all(|row| matches!(
        row.sample,
        Sample::Unavailable {
            reason: Failure::RateLimited
        }
    )));
    server.join().unwrap();
    assert_eq!(transport.request(call), Err(Failure::RateLimited));
}

#[test]
fn rejects_redirects_and_oversized_http_responses() {
    for (wire, expected) in [
        (
            "HTTP/1.1 302 Found\r\nLocation: /other\r\nContent-Length: 0\r\n\r\n".to_owned(),
            Failure::Transport,
        ),
        (
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                MAX_RESPONSE + 1
            ),
            Failure::InvalidResponse,
        ),
    ] {
        let (listener, mut transport) = mock_server();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            assert_eq!(receive(&mut stream), request("eth_chainId", json!([])));
            stream.write_all(wire.as_bytes()).unwrap();
        });
        assert_eq!(
            transport.request(request("eth_chainId", json!([]))),
            Err(expected)
        );
        server.join().unwrap();
    }
}

#[test]
fn rejects_mixed_public_and_private_dns_answers() {
    let public = "1.1.1.1:0".parse().unwrap();
    let private = "[fd7a:115c:a1e0::1]:0".parse().unwrap();
    assert_eq!(public_dns_addresses(vec![public]).unwrap(), vec![public]);
    assert!(public_dns_addresses(vec![public, private]).is_err());
    assert!(public_dns_addresses(Vec::new()).is_err());
}

#[test]
fn rejects_chunked_bodies_over_the_cap() {
    let (listener, mut transport) = mock_server();
    let (release, wait) = std::sync::mpsc::channel();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        receive(&mut stream);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
            .unwrap();
        write!(stream, "{:x}\r\n", MAX_RESPONSE + 1).unwrap();
        stream.write_all(&vec![b' '; MAX_RESPONSE + 1]).unwrap();
        // Keep the connection open until the client rejects the chunk.
        wait.recv_timeout(Duration::from_secs(8)).unwrap();
    });
    assert_eq!(
        transport.request(request("eth_chainId", json!([]))),
        Err(Failure::InvalidResponse)
    );
    release.send(()).unwrap();
    server.join().unwrap();
}

#[test]
fn times_out_when_response_body_stalls() {
    let (listener, mut transport) = mock_server();
    transport.client = client_builder()
        .timeout(Duration::from_secs(1))
        .build()
        .unwrap();
    let (release, wait) = std::sync::mpsc::channel();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        receive(&mut stream);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{")
            .unwrap();
        wait.recv_timeout(Duration::from_secs(8)).unwrap();
    });
    assert_eq!(
        transport.request(request("eth_chainId", json!([]))),
        Err(Failure::Transport)
    );
    release.send(()).unwrap();
    server.join().unwrap();
}
