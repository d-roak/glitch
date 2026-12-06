use super::*;
use crate::RequestBudget;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::thread;

#[test]
fn terminal_responses_are_never_retried() -> Result<(), Error> {
    for (status, response_headers) in [
        (429, "Retry-After: 45\r\n"),
        (451, ""),
        (307, "Location: /other\r\n"),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let endpoint = format!("http://{}/info", listener.local_addr()?);
        let fixture = listener.try_clone()?;
        let server = thread::spawn(move || -> std::io::Result<()> {
            let (mut stream, _) = fixture.accept()?;
            stream.set_read_timeout(Some(Duration::from_secs(3)))?;
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line)?;
            assert_eq!(line, "POST /info HTTP/1.1\r\n");
            let mut length = 0;
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line)?, 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.strip_prefix("content-length: ") {
                    length = value.trim().parse().map_err(std::io::Error::other)?;
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body)?;
            assert_eq!(body, br#"{"type": "meta", "dex": "xyz"}"#);
            write!(
                stream,
                "HTTP/1.1 {status} Fixture\r\n{response_headers}Content-Length: 0\r\nConnection: close\r\n\r\n"
            )
        });
        let dir = tempfile::tempdir()?;
        let mut client =
            PublicClient::with_endpoint(endpoint, Pacer::at(dir.path().join("state")))?;
        let mut budget = RequestBudget::default();
        let request = InfoRequest::Meta { dex: Some("xyz") };
        // In the event of a regression, close the listening socket once the fixture
        // responds so a second attempt cannot hide behind a read timeout.
        drop(listener);
        let result = client.post(&request, &mut budget.scope());
        server
            .join()
            .map_err(|_| std::io::Error::other("fixture thread failed"))??;
        match status {
            429 => assert!(matches!(result, Err(Error::RateLimited))),
            451 => assert!(matches!(result, Err(Error::GeoBlocked))),
            _ => assert!(matches!(result, Err(Error::HttpStatus(307)))),
        }
        assert_eq!(budget.requests(), 1);
        if matches!(status, 429 | 451) {
            assert!(client.post(&request, &mut budget.scope()).is_err());
            assert_eq!(budget.requests(), 1);
        }
    }
    Ok(())
}

#[test]
fn rejects_duplicate_response_keys_at_any_depth() {
    assert!(decode(br#"[{"nested":{"x":1,"x":2}}]"#).is_err());
    assert!(decode(br#"{"x":NaN}"#).is_err());
    assert!(decode(br#"{"x":1} {"x":2}"#).is_err());
}
