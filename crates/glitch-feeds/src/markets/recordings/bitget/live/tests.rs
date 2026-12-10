#![allow(clippy::indexing_slicing, clippy::unwrap_used)]

use super::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tokio_websockets::ServerBuilder;

fn capture<'a>(root: &'a Path, sources: &'a Sources, instrument: &'a str) -> Capture<'a> {
    Capture {
        root,
        sources,
        instrument,
        batch: Vec::new(),
        health: Health::default(),
    }
}

#[tokio::test]
async fn terminal_http_responses_do_not_reconnect() {
    for (status, reason) in [(429, "http_429"), (451, "http_451")] {
        let dir = tempfile::tempdir().unwrap();
        let sources = Sources::load(None).unwrap();
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let endpoint = format!("ws://{}/public", listener.local_addr().unwrap());
        let reply = async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0; 1024];
            let mut length = 0;
            while !request[..length].ends_with(b"\r\n\r\n") {
                assert!(
                    length < request.len(),
                    "request headers exceed fixture limit"
                );
                let received = stream.read(&mut request[length..]).await.unwrap();
                assert!(received > 0, "connection closed before the request headers");
                length += received;
            }
            assert!(request[..length].starts_with(b"GET /public HTTP/1.1\r\n"));
            stream.write_all(format!(
                "HTTP/1.1 {status} Blocked\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            ).as_bytes()).await.unwrap();
            assert!(
                timeout(Duration::from_millis(1_100), listener.accept())
                    .await
                    .is_err()
            );
        };
        let collect = capture(dir.path(), &sources, "BTCUSDT")
            .run(client(&endpoint).unwrap(), sleep(Duration::from_secs(2)));
        let (health, ()) = tokio::join!(collect, reply);
        let health = health.unwrap();
        assert_eq!(health.state, "blocked");
        assert_eq!(health.blocked_reason, Some(reason));
        assert_eq!(health.reconnect_count, 0);
        assert!(!health.completed());
    }
}

async fn session(listener: &TcpListener, product: &str) -> WebSocketStream<TcpStream> {
    let (stream, _) = listener.accept().await.unwrap();
    let (_, mut socket) = ServerBuilder::new().accept(stream).await.unwrap();
    let request = socket.next().await.unwrap().unwrap();
    let subscription: serde_json::Value = serde_json::from_str(request.as_text().unwrap()).unwrap();
    assert_eq!(
        subscription,
        json!({"op":"subscribe","args":[
            {"instType":product,"topic":"books","symbol":"BTCUSDT"},
            {"instType":product,"topic":"publicTrade","symbol":"BTCUSDT"}
        ]})
    );
    socket
}

fn depth(product: &str, action: &str, seq: i64, previous: i64, size: &str) -> Message {
    Message::text(
        json!({
            "arg":{"instType":product,"topic":"books","symbol":"BTCUSDT"},
            "action":action,"data":[{
                "seq":seq,"pseq":previous,"ts":200,"b":[["10",size]],"a":[["11","1"]]
            }]
        })
        .to_string(),
    )
}

#[tokio::test]
async fn resubscribes_and_rebuilds_after_sequence_gap() {
    let dir = tempfile::tempdir().unwrap();
    let sources = Sources::load(None).unwrap();
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let endpoint = format!("ws://{}/public", listener.local_addr().unwrap());
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let replay_frames = async {
        let product = "usdt-futures";
        let mut first = session(&listener, product).await;
        first.send(Message::ping("fixture")).await.unwrap();
        let pong = first.next().await.unwrap().unwrap();
        assert!(pong.is_pong());
        assert_eq!(&pong.as_payload()[..], b"fixture");
        for frame in [
            depth(product, "snapshot", 20, 0, "1"),
            depth(product, "update", 24, 19, "2"),
            depth(product, "update", 28, 25, "3"),
        ] {
            first.send(frame).await.unwrap();
        }
        let close = first.next().await.unwrap().unwrap();
        assert!(close.is_close());
        first.flush().await.unwrap();
        let mut second = session(&listener, product).await;
        second
            .send(depth(product, "snapshot", 1, 0, "4"))
            .await
            .unwrap();
        second.send(Message::text(json!({
            "arg":{"instType":product,"topic":"publicTrade","symbol":"BTCUSDT"},
            "action":"update","data":[{"i":"100","T":201,"S":"sell","p":"10.123456789012345678","v":"0.5"}]
        }).to_string())).await.unwrap();
        second.send(Message::text("{")).await.unwrap();
        assert!(second.next().await.unwrap().unwrap().is_close());
        second.flush().await.unwrap();
        let mut third = session(&listener, product).await;
        third.send(Message::close(None, "")).await.unwrap();
        let mut fourth = session(&listener, product).await;
        stop.send(()).unwrap();
        assert!(fourth.next().await.unwrap().unwrap().is_close());
    };
    let collect = capture(dir.path(), &sources, "BTCUSDT-PERP")
        .run(client(&endpoint).unwrap(), async { stopped.await.unwrap() });
    let (health, ()) = timeout(Duration::from_secs(15), async {
        tokio::join!(collect, replay_frames)
    })
    .await
    .unwrap();
    let health = health.unwrap();
    assert!(health.completed());
    assert_eq!(health.reconnect_count, 3);
    assert_eq!(health.records, 4);
    let (_, page) = super::super::super::replay(
        dir.path(),
        &sources,
        "bitget/BTCUSDT-PERP",
        "",
        now_ms().unwrap(),
    )
    .unwrap();
    let events = page["events"].as_array().unwrap();
    assert_eq!(events[2]["bids"][0]["size"], "2");
    assert_eq!(events[3]["reason"], "sequence");
    assert_eq!(events[4]["bids"][0]["size"], "4");
    assert_eq!(events[5]["price"], "10.123456789012345678");
    assert_eq!(events[5]["side"], "sell");
    assert_eq!(events[6]["reason"], "malformed");
    assert_eq!(events[7]["reason"], "disconnect");
    assert_eq!(events[8]["reason"], "capture_boundary");
}

#[test]
fn disabled_config_stops_before_touching_the_archive() {
    let sources = Sources::load(None).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let error = record(dir.path(), &sources, "BTCUSDT", 1).err().unwrap();
    assert!(error.to_string().contains("enabled instrument"));
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}

#[tokio::test]
async fn oversized_message_ends_the_session_before_decoding() {
    let dir = tempfile::tempdir().unwrap();
    let sources = Sources::load(None).unwrap();
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let endpoint = format!("ws://{}/public", listener.local_addr().unwrap());
    let mut capture = capture(dir.path(), &sources, "BTCUSDT");
    let collect = async {
        let (mut socket, _) = client(&endpoint).unwrap().connect().await.unwrap();
        capture.session(&mut socket).await.unwrap()
    };
    let oversized = async {
        let mut socket = session(&listener, "spot").await;
        socket
            .send(Message::text("x".repeat(MAX_FRAME as usize + 1)))
            .await
            .unwrap();
    };
    let (gap, ()) = timeout(Duration::from_secs(5), async {
        tokio::join!(collect, oversized)
    })
    .await
    .unwrap();
    assert!(matches!(gap, GapReason::Overflow));
    assert!(capture.batch.is_empty());
}
