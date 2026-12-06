use std::io;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    if let (Some(command), Some(source), Some(destination), None) =
        (args.next(), args.next(), args.next(), args.next())
        && command == "import-legacy"
    {
        let result =
            glitch_lab::legacy::import(&PathBuf::from(source), &PathBuf::from(destination))
                .and_then(|runs| {
                    serde_json::to_writer_pretty(io::stdout().lock(), &runs)?;
                    println!();
                    Ok(())
                });
        return match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("glitch-lab: {error}");
                ExitCode::FAILURE
            }
        };
    }

    eprintln!("Usage: glitch-lab import-legacy <checkout> <registry-directory>");
    ExitCode::FAILURE
}
