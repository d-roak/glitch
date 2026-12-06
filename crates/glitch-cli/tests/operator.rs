#![cfg(all(target_os = "linux", target_pointer_width = "64"))]

use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Command, Output};

const fn instruction(code: u16, jf: u8, k: u32) -> libc::sock_filter {
    libc::sock_filter { code, jt: 0, jf, k }
}

fn block_network() -> io::Result<()> {
    // Load the syscall number, then kill the child on socket creation or connection.
    let kill = instruction(0x06, 0, libc::SECCOMP_RET_KILL_PROCESS);
    let mut instructions = [
        instruction(0x20, 0, 0),
        instruction(0x15, 1, libc::SYS_socket as u32),
        kill,
        instruction(0x15, 1, libc::SYS_socketpair as u32),
        kill,
        instruction(0x15, 1, libc::SYS_connect as u32),
        kill,
        instruction(0x15, 1, libc::SYS_bind as u32),
        kill,
        instruction(0x15, 1, libc::SYS_listen as u32),
        kill,
        instruction(0x06, 0, libc::SECCOMP_RET_ALLOW),
    ];
    let program = libc::sock_fprog {
        len: instructions.len() as u16,
        filter: instructions.as_mut_ptr(),
    };
    // SAFETY: the kernel copies the live filter, and both operations affect only this process.
    unsafe {
        if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
            || libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &program) != 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

fn invoke(args: &[&str]) -> io::Result<Output> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_glitch"));
    command.env_clear().args(args);
    // SAFETY: the child hook only installs a kernel filter using stack data.
    unsafe { command.pre_exec(block_network) };
    command.output()
}

#[test]
fn root_and_every_command_help_succeed_with_network_blocked() -> io::Result<()> {
    let root = invoke(&["--help"])?;
    assert_eq!(root.status.code(), Some(0));
    assert!(root.stderr.is_empty());
    let help = String::from_utf8_lossy(&root.stdout);
    let commands = help.split_once("Commands:\n").map(|(_, section)| section);
    let commands = commands.ok_or_else(|| io::Error::other("missing commands section"))?;
    let commands: Vec<_> = commands
        .lines()
        .take_while(|line| !line.trim().is_empty())
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert!(commands.contains(&"strategies"));
    for command in commands {
        let output = invoke(&[command, "--help"])?;
        assert_eq!(output.status.code(), Some(0), "{command}");
        assert!(output.stderr.is_empty());
        assert!(String::from_utf8_lossy(&output.stdout).contains("Usage:"));
    }
    Ok(())
}

#[test]
fn strategies_returns_json_with_fixed_catalog_metadata() -> Result<(), Box<dyn std::error::Error>> {
    let output = invoke(&["strategies"])?;
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout)?;
    assert_eq!(rows.len(), 21);
    assert!(rows.contains(&serde_json::json!({
        "name": "ema_vwap_3", "interval": "3m", "coin": "BTC", "coverage": "latest",
    })));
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
