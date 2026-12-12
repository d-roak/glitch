#![cfg(unix)]

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use glitch_canon::sha256_reader;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("worker I/O failed: {0}")]
    Io(#[from] io::Error),
    #[error("worker executable differs from the declared digest")]
    Digest,
    #[error("worker exceeded the time or output limit")]
    Limit,
    #[error("worker returned unsuccessfully: {0}")]
    Exit(ExitStatus),
}

const MAX_OUTPUT: u64 = 1024 * 1024;

pub fn open_executable(path: &Path) -> io::Result<File> {
    let source = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)?;
    let metadata = source.metadata()?;
    if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a regular worker executable",
        ));
    }
    Ok(source)
}

pub fn run_process(
    source: &Path,
    digest: &str,
    input: File,
    timeout: Duration,
) -> Result<Vec<u8>, Error> {
    let directory = tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()?;
    let executable = directory.path().join("worker");
    let mut image = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&executable)?;
    io::copy(&mut open_executable(source)?, &mut image)?;
    image.rewind()?;
    if sha256_reader(&image)?.0 != digest {
        return Err(Error::Digest);
    }
    image.set_permissions(std::fs::Permissions::from_mode(0o500))?;
    drop(image);

    let mut output = tempfile::tempfile()?;
    let mut command = Command::new(executable);
    command
        .env_clear()
        .process_group(0)
        .stdin(input)
        .stdout(output.try_clone()?)
        .stderr(Stdio::null());
    // SAFETY: the post-fork hook uses stack data and async-signal-safe limit calls.
    unsafe { command.pre_exec(cap_file_size) };
    let mut group = WorkerGroup::new(command.spawn()?);
    let started = Instant::now();
    loop {
        if output.metadata()?.len() >= MAX_OUTPUT || started.elapsed() >= timeout {
            return Err(Error::Limit);
        }
        if group.exited()? {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let status = group.finish()?;
    if output.metadata()?.len() >= MAX_OUTPUT || status.signal() == Some(libc::SIGXFSZ) {
        return Err(Error::Limit);
    }
    if !status.success() {
        return Err(Error::Exit(status));
    }
    output.rewind()?;
    let mut bytes = Vec::new();
    output.take(MAX_OUTPUT).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn cap_file_size() -> io::Result<()> {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: both calls use a live rlimit, and the change affects only the child.
    unsafe {
        if libc::getrlimit(libc::RLIMIT_FSIZE, &mut limit) != 0 {
            return Err(io::Error::last_os_error());
        }
        let cap = limit.rlim_cur.min(MAX_OUTPUT as libc::rlim_t);
        limit.rlim_cur = cap;
        limit.rlim_max = cap;
        if libc::setrlimit(libc::RLIMIT_FSIZE, &limit) != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

struct WorkerGroup {
    child: Child,
    pgid: libc::pid_t,
    armed: bool,
}

impl WorkerGroup {
    fn new(child: Child) -> Self {
        let pgid = child.id() as libc::pid_t;
        Self {
            child,
            pgid,
            armed: true,
        }
    }

    fn exited(&mut self) -> io::Result<bool> {
        loop {
            // SAFETY: waitid writes a siginfo_t and leaves the child unreaped, reserving its group ID.
            let (result, signal) = unsafe {
                let mut info: libc::siginfo_t = std::mem::zeroed();
                let result = libc::waitid(
                    libc::P_PID,
                    self.pgid as libc::id_t,
                    &mut info,
                    libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
                );
                (result, info.si_signo)
            };
            if result == 0 {
                return Ok(signal != 0);
            }
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(libc::ECHILD) {
                self.armed = false;
            }
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }

    fn finish(&mut self) -> io::Result<ExitStatus> {
        // SAFETY: spawn created this group and its leader has not been reaped.
        if unsafe { libc::killpg(self.pgid, libc::SIGKILL) } != 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::ESRCH) {
                return Err(error);
            }
        }
        self.armed = false;
        self.child.wait()
    }
}

impl Drop for WorkerGroup {
    fn drop(&mut self) {
        if self.armed
            && let Err(error) = self.finish()
        {
            eprintln!("study worker cleanup failed: {error}");
        }
    }
}

#[cfg(test)]
#[path = "process_test.rs"]
mod tests;
