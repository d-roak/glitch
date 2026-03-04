use std::io::BufRead;
use std::path::Path;

use glitch_core::MarketEvent;

use crate::error::IoError;

/// Read all events from a JSONL file.
pub fn read_jsonl_events(path: &Path) -> Result<Vec<MarketEvent>, IoError> {
    if !path.exists() {
        return Err(IoError::NotFound(path.display().to_string()));
    }
    let file = std::fs::File::open(path)?;
    let reader = std::io::BufReader::new(file);
    let mut events = Vec::new();
    for line in reader.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let event: MarketEvent = serde_json::from_str(&line)?;
        events.push(event);
    }
    Ok(events)
}

/// Lazy iterator over JSONL events.
pub struct JsonlReader<R: BufRead> {
    reader: R,
    buf: String,
}

impl<R: BufRead> JsonlReader<R> {
    pub fn new(reader: R) -> Self {
        Self {
            reader,
            buf: String::new(),
        }
    }
}

impl<R: BufRead> Iterator for JsonlReader<R> {
    type Item = Result<MarketEvent, IoError>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            self.buf.clear();
            match self.reader.read_line(&mut self.buf) {
                Ok(0) => return None,
                Ok(_) => {
                    let trimmed = self.buf.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    return Some(serde_json::from_str(trimmed).map_err(IoError::Json));
                }
                Err(e) => return Some(Err(IoError::Io(e))),
            }
        }
    }
}
