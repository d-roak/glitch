#![allow(clippy::unwrap_used)]

use super::*;
use std::io::Cursor;

const BOOK: &str = r#"{"received_ms":105,"frame":{"channel":"l2Book","data":{"coin":"xyz:GOLD","time":100,"levels":[[{"px":"120.0000000000000001","sz":"2","n":1},{"px":"119","sz":"1","n":1}],[{"px":"121","sz":"3","n":2}]]}}}"#;
const TRADES: &str = r#"{"received_ms":106,"frame":{"channel":"trades","data":[{"coin":"xyz:GOLD","time":104,"tid":2,"side":"A","px":"120","sz":"0.02","users":["buyer","seller"]},{"coin":"xyz:GOLD","time":102,"tid":1,"side":"B","px":"121","sz":"0.01"}]}}"#;
const CONTEXT: &str = r#"{"received_ms":107,"frame":{"channel":"activeAssetCtx","data":{"coin":"xyz:GOLD","ctx":{"markPx":"120.5","funding":"-0.000000000000000001"}}}}"#;

fn import(root: &Path, sources: &Sources, input: &str) -> Result<usize> {
    import_frames(root, sources, "xyz:GOLD", || Ok(110), Cursor::new(input))
}

fn payloads(root: &Path) -> Vec<String> {
    let db = rusqlite::Connection::open(root.join(super::super::ARCHIVE)).unwrap();
    let mut statement = db
        .prepare("SELECT payload FROM recording ORDER BY id")
        .unwrap();
    statement
        .query_map([], |row| {
            let bytes: Vec<u8> = row.get(0)?;
            Ok(String::from_utf8(bytes).unwrap())
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn archives_exact_books_trades_and_receipt_time_context() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let mut sources = Sources::load(None).unwrap();
    sources.recording.depth = 1;
    let ack = r#"{"received_ms":104,"frame":{"channel":"subscriptionResponse","data":{"method":"subscribe","subscription":{"type":"l2Book","coin":"xyz:GOLD"}}}}"#;
    let pong = r#"{"received_ms":108,"frame":{"channel":"pong"}}"#;
    let input = [ack, BOOK, TRADES, CONTEXT, pong].join("\n");
    assert_eq!(import(dir.path(), &sources, &input).unwrap(), 4);
    let rows = payloads(dir.path());
    let [book, buy, sell, context] = rows.as_slice() else {
        return Err("expected four records".into());
    };
    assert!(book.contains("120.0000000000000001"));
    assert!(!book.contains("119"));
    assert!(buy.contains(r#""side":"buy""#));
    assert!(sell.contains(r#""side":"sell""#));
    assert!(!sell.contains("users"));
    assert!(context.contains(r#""venue_ms":null"#));
    assert!(context.contains("-0.000000000000000001"));
    Ok(())
}

#[test]
fn rejects_an_entire_batch_on_bad_wire_or_clock() {
    let dir = tempfile::tempdir().unwrap();
    let sources = Sources::load(None).unwrap();
    let invalid = [
        BOOK.replace("xyz:GOLD", "BTC"),
        BOOK.replace(r#""px":"119""#, r#""px":"122""#),
        BOOK.replace(r#""sz":"1""#, r#""sz":"0""#),
        TRADES.replace(r#""side":"A""#, r#""side":"unknown""#),
        TRADES.replace(r#""sz":"0.02""#, r#""sz":0.02"#),
        CONTEXT.replace("-0.000000000000000001", "1e-18"),
        CONTEXT.replace("107", "111"),
        "{".into(),
    ];
    for bad in invalid {
        assert!(import(dir.path(), &sources, &format!("{BOOK}\n{bad}")).is_err());
    }
    assert!(import(dir.path(), &sources, &" ".repeat(MAX_BATCH as usize + 1)).is_err());
    assert_eq!(import(dir.path(), &sources, TRADES).unwrap(), 2);
    let older = TRADES.replace(r#""time":104"#, r#""time":101"#);
    assert!(import(dir.path(), &sources, &older).is_err());
    assert_eq!(payloads(dir.path()).len(), 2);
}

#[test]
fn explicit_gap_allows_a_fresh_snapshot_after_a_clock_reset() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let sources = Sources::load(None).unwrap();
    assert_eq!(import(root, &sources, BOOK).unwrap(), 1);
    let next = BOOK
        .replace("105", "108")
        .replace(r#""time":100"#, r#""time":90"#)
        .replace(r#",{"px":"119","sz":"1","n":1}"#, "");
    assert!(import(root, &sources, &next).is_err());
    let gap =
        br#"{"received_ms":107,"venue_ms":null,"event":{"kind":"gap","reason":"disconnect"}}"#;
    assert_eq!(
        append(
            root,
            &sources,
            "hyperliquid",
            "xyz:GOLD",
            110,
            gap.as_slice()
        )
        .unwrap(),
        1
    );
    assert_eq!(import(root, &sources, &next).unwrap(), 1);
    let rows = payloads(root);
    let [_, gap, next] = rows.as_slice() else {
        return Err("expected two snapshots and a gap".into());
    };
    assert!(gap.contains("disconnect"));
    assert!(!next.contains("119"));
    Ok(())
}

#[test]
fn receipt_cutoff_is_sampled_after_stdin_is_read() {
    struct Batch<'a> {
        data: Cursor<&'a str>,
        clock: &'a std::cell::Cell<i64>,
    }

    impl Read for Batch<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            self.clock.set(110);
            self.data.read(buffer)
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let sources = Sources::load(None).unwrap();
    let clock = std::cell::Cell::new(104);
    let input = Batch {
        data: Cursor::new(BOOK),
        clock: &clock,
    };
    assert_eq!(
        import_frames(dir.path(), &sources, "xyz:GOLD", || Ok(clock.get()), input).unwrap(),
        1
    );
}
