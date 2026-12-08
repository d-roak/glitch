use glitch_collect::RequestBudget;
use glitch_collect::coinbase::{Backfill, CoinbaseClient};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [product, interval, start, end, budget, directory] = args.as_slice() else {
        return Err("usage: backfill-coinbase PRODUCT GRANULARITY_S START_UTC_S END_UTC_S MAX_REQUESTS DIRECTORY".into());
    };
    let request = Backfill::new(
        product.to_string_lossy().parse()?,
        interval.to_string_lossy().parse()?,
        start.to_string_lossy().parse()?,
        end.to_string_lossy().parse()?,
    )?;
    let mut budget = RequestBudget::new(budget.to_string_lossy().parse()?)?;
    let summary =
        CoinbaseClient::new()?.backfill(Path::new(directory), request, &mut budget.scope())?;
    println!("{}", serde_json::to_string(&summary)?);
    Ok(())
}
