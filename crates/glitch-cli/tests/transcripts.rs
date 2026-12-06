use std::io;
use std::process::{Command, Output};

fn invoke(args: &[&str]) -> io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_glitch-rs"))
        .env_clear()
        .args(args)
        .output()
}

#[test]
fn strategies_matches_python_stdout_and_status() -> io::Result<()> {
    let output = invoke(&["strategies"])?;
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        output.stdout,
        include_bytes!("../../../golden/cli/strategies.json")
    );
    assert!(output.stderr.is_empty());
    Ok(())
}

#[test]
fn root_and_command_help_succeed() -> io::Result<()> {
    for args in [&["--help"][..], &["strategies", "--help"][..]] {
        let output = invoke(args)?;
        assert_eq!(output.status.code(), Some(0));
        assert!(String::from_utf8_lossy(&output.stdout).contains("Usage:"));
        assert!(output.stderr.is_empty());
    }
    Ok(())
}

#[test]
fn invalid_arguments_exit_two_without_stdout() -> io::Result<()> {
    for args in [&["strategies", "--unknown"][..], &["unknown"][..], &[][..]] {
        let output = invoke(args)?;
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
    Ok(())
}
