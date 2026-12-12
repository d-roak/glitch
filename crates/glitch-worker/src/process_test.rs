#![allow(clippy::unwrap_used)]

use super::*;
use std::fs;
use std::path::PathBuf;

use glitch_canon::sha256_hex;
use tempfile::TempDir;

fn fixture(directory: &TempDir, program: &str) -> (PathBuf, String) {
    let source = directory.path().join("evaluator");
    let script = format!("#!/usr/bin/env python3\n{program}");
    fs::write(&source, &script).unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o700)).unwrap();
    (source, sha256_hex(script.as_bytes()))
}

#[test]
fn rejects_a_replaced_executable_before_it_can_run() {
    let directory = tempfile::tempdir().unwrap();
    let (source, digest) = fixture(&directory, "raise SystemExit(7)\n");
    let replacement = directory.path().join("replacement");
    fs::write(&replacement, "#!/bin/sh\nexit 9\n").unwrap();
    fs::set_permissions(&replacement, fs::Permissions::from_mode(0o700)).unwrap();
    fs::rename(replacement, &source).unwrap();
    let outcome = run_process(
        &source,
        &digest,
        tempfile::tempfile().unwrap(),
        Duration::from_secs(2),
    );
    assert!(matches!(outcome, Err(Error::Digest)));
}

#[test]
fn applies_kernel_file_size_limit_and_rejects_output_at_the_cap() {
    let directory = tempfile::tempdir().unwrap();
    let side_file = directory.path().join("kernel-limit");
    let program = format!(
        "import os, signal\n\
         signal.signal(signal.SIGXFSZ, signal.SIG_IGN)\n\
         with open({side_file:?}, 'wb', buffering=0) as f:\n    \
             f.write(b'x' * (4 * 1024 * 1024))\n\
         os.write(1, b'x' * (4 * 1024 * 1024))\n"
    );
    let (source, digest) = fixture(&directory, &program);
    let outcome = run_process(
        &source,
        &digest,
        tempfile::tempfile().unwrap(),
        Duration::from_secs(3),
    );
    assert!(matches!(outcome, Err(Error::Limit)));
    assert_eq!(fs::metadata(side_file).unwrap().len(), MAX_OUTPUT);
}

fn descendant_program(lock: &Path, tail: &str) -> String {
    format!(
        "import fcntl, os, time\n\
         read_fd, write_fd = os.pipe()\n\
         if os.fork() == 0:\n    \
             os.close(read_fd)\n    \
             with open({lock:?}, 'wb') as lock:\n        \
                 fcntl.flock(lock, fcntl.LOCK_EX)\n        \
                 lock.write(b'ready')\n        \
                 lock.flush()\n        \
                 os.write(write_fd, b'x')\n        \
                 time.sleep(20)\n    \
             os._exit(0)\n\
         os.close(write_fd)\n\
         assert os.read(read_fd, 1) == b'x'\n\
         {tail}\n"
    )
}

fn assert_descendant_released(lock: &Path) {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock)
        .unwrap();
    assert_eq!(fs::read(lock).unwrap(), b"ready");
    let deadline = Instant::now() + Duration::from_secs(3);
    while file.try_lock().is_err() {
        assert!(Instant::now() < deadline, "descendant still holds its lock");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn timeout_kills_worker_and_descendant() {
    let directory = tempfile::tempdir().unwrap();
    let lock = directory.path().join("descendant.lock");
    let (source, digest) = fixture(&directory, &descendant_program(&lock, "time.sleep(20)"));
    let outcome = run_process(
        &source,
        &digest,
        tempfile::tempfile().unwrap(),
        Duration::from_secs(2),
    );
    assert!(matches!(outcome, Err(Error::Limit)));
    assert_descendant_released(&lock);
}

#[test]
fn cleans_up_descendant_even_when_the_worker_exits_first() {
    let directory = tempfile::tempdir().unwrap();
    let lock = directory.path().join("descendant.lock");
    let (source, digest) = fixture(
        &directory,
        &descendant_program(&lock, r#"print('{"status":"completed","metrics":{}}')"#),
    );
    let outcome = run_process(
        &source,
        &digest,
        tempfile::tempfile().unwrap(),
        Duration::from_secs(3),
    );
    assert_eq!(
        outcome.unwrap(),
        b"{\"status\":\"completed\",\"metrics\":{}}\n"
    );
    assert_descendant_released(&lock);
}

#[test]
fn unwind_guard_kills_a_worker_group() {
    let directory = tempfile::tempdir().unwrap();
    let lock = directory.path().join("descendant.lock");
    let (source, _) = fixture(&directory, &descendant_program(&lock, "time.sleep(20)"));
    let child = Command::new(source).process_group(0).spawn().unwrap();
    let group = WorkerGroup::new(child);
    let deadline = Instant::now() + Duration::from_secs(3);
    while !matches!(fs::read(&lock), Ok(data) if data == b"ready") {
        assert!(Instant::now() < deadline, "descendant did not start");
        thread::sleep(Duration::from_millis(10));
    }
    let panic = std::panic::catch_unwind(move || {
        let _group = group;
        std::panic::resume_unwind(Box::new("test unwind"));
    });
    assert!(panic.is_err());
    assert_descendant_released(&lock);
}
