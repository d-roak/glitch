use std::io::Write;
use std::path::{Path, PathBuf};

use glitch_core::MarketEvent;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tracing::{error, info, warn};

pub fn start_jsonl_sink(
    mut rx: broadcast::Receiver<MarketEvent>,
    output_dir: PathBuf,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        if let Err(e) = std::fs::create_dir_all(&output_dir) {
            error!(err = %e, "failed to create output dir");
            return;
        }

        info!(dir = %output_dir.display(), "JSONL sink started");

        loop {
            match rx.recv().await {
                Ok(event) => {
                    let venue = event.venue().to_string();
                    let path = output_dir.join(format!("{venue}.jsonl"));
                    if let Err(e) = append_jsonl(&path, &event) {
                        warn!(err = %e, venue = %venue, "failed to write event");
                    }
                }
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    warn!(skipped = n, "sink lagged, dropped events");
                }
                Err(broadcast::error::RecvError::Closed) => {
                    info!("broadcast channel closed, sink shutting down");
                    break;
                }
            }
        }
    })
}

fn append_jsonl(path: &Path, event: &MarketEvent) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let line = serde_json::to_string(event).map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    writeln!(file, "{line}")?;
    Ok(())
}
