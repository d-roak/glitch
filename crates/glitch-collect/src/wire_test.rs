use super::*;
use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn bodies_match_python_json_dumps() -> Result<(), Box<dyn std::error::Error>> {
    let requests = [
        InfoRequest::Meta { dex: None },
        InfoRequest::Meta { dex: Some("xyz") },
        InfoRequest::SpotMeta,
        InfoRequest::CandleSnapshot {
            req: CandleWindow {
                coin: "é🚀\u{7f}",
                interval: "1h",
                start_time: 1,
                end_time: 2,
            },
        },
        InfoRequest::FundingHistory {
            coin: "BTC",
            start_time: 1,
            end_time: 2,
        },
        InfoRequest::Portfolio { user: "0xfixture" },
        InfoRequest::ClearinghouseState { user: "0xfixture" },
        InfoRequest::UserFunding {
            user: "0xfixture",
            start_time: 1,
            end_time: 2,
        },
        InfoRequest::UserFillsByTime {
            user: "0xfixture",
            start_time: 1,
            end_time: 2,
            aggregate_by_time: false,
        },
    ];
    // Build the expected dictionaries independently of the Rust schema.
    let script = r#"
import json
a = "0xfixture"
for payload in [
    dict(type="meta"),
    dict(type="meta", dex="xyz"),
    dict(type="spotMeta"),
    dict(type="candleSnapshot", req=dict(coin="é🚀\x7f", interval="1h", startTime=1, endTime=2)),
    dict(type="fundingHistory", coin="BTC", startTime=1, endTime=2),
    dict(type="portfolio", user=a),
    dict(type="clearinghouseState", user=a),
    dict(type="userFunding", user=a, startTime=1, endTime=2),
    dict(type="userFillsByTime", user=a, startTime=1, endTime=2, aggregateByTime=False),
]:
    print(json.dumps(payload))
"#;
    let expected = Command::new("python3")
        .args(["-I", "-B", "-c"])
        .arg(script)
        .stdin(Stdio::null())
        .output()?;
    assert!(expected.status.success());
    let mut actual = Vec::new();
    for request in requests {
        actual.write_all(&request.body()?)?;
        actual.push(b'\n');
    }
    assert_eq!(
        String::from_utf8(actual)?,
        String::from_utf8(expected.stdout)?
    );
    Ok(())
}
