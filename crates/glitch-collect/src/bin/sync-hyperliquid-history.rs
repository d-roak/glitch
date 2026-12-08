use std::{
    error::Error,
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use glitch_collect::{
    Network, PublicClient, RequestBudget,
    hyperliquid_history::{Capture, Feed, HOUR, Interval},
};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let output = args
        .next()
        .filter(|_| args.next().is_none())
        .ok_or("usage: sync-hyperliquid-history NEW_OUTPUT_DIRECTORY")?;
    let output = PathBuf::from(output);
    let now = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
    let mut client = PublicClient::new(Network::Mainnet)?;
    let mut budget = RequestBudget::new(2)?;
    let mut capture = Capture {
        client: &mut client,
        budget: &mut budget.scope(),
    };
    fs::create_dir_all(
        output
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(std::path::Path::new(".")),
    )?;
    fs::create_dir(&output)?;
    for (feed, span, subdir) in [
        (
            Feed::candles("BTC", Interval::Minute)?,
            24 * HOUR,
            "candles",
        ),
        (Feed::funding("BTC")?, 7 * 24 * HOUR, "funding"),
    ] {
        capture.sync(feed, feed.latest_window(now, span)?, &output.join(subdir))?;
    }
    Ok(())
}
