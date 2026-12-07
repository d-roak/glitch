use std::{io, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let usage = || {
        io::Error::other(
            "usage: capture-solana-pools OUTPUT MAX_REQUESTS (--discover | POOL [POOL ...])",
        )
    };
    let output = PathBuf::from(args.next().ok_or_else(usage)?);
    let budget = args.next().ok_or_else(usage)?.parse()?;
    let pools: Vec<_> = args.collect();
    if pools == ["--discover"] {
        glitch_collect::solana::capture_discovered(&output, budget)?;
    } else {
        glitch_collect::solana::capture(&output, &pools, budget)?;
    }
    Ok(())
}
