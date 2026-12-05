use std::{
    io::{self, Write},
    path::Path,
    process::ExitCode,
};

use glitch_collect::ticks::verify_archive;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let Some(capture) = args.next().filter(|_| args.next().is_none()) else {
        eprintln!("Usage: verify-tick-archive CAPTURE_DIRECTORY");
        return ExitCode::from(2);
    };

    match run(Path::new(&capture)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(capture: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let report = verify_archive(capture)?;
    let mut stdout = io::stdout().lock();
    serde_json::to_writer_pretty(&mut stdout, &report)?;
    writeln!(stdout)?;
    Ok(())
}
