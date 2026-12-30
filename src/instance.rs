//! Keep the scheduler and config writer exclusive to one app instance.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

pub const UPDATE_RESTART_FLAG: &str = "--restart-after-update";

/// Returns a held OS lock, or None if another instance owns it after the
/// allowed wait. Keep the file open until shutdown; never remove the lock
/// file, since another process could already have opened that file.
pub fn acquire(path: &Path, wait: Duration) -> io::Result<Option<File>> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Some(file)),
            Err(TryLockError::Error(err)) => return Err(err),
            Err(TryLockError::WouldBlock) => {
                let remaining = wait.saturating_sub(start.elapsed());
                if remaining.is_zero() {
                    return Ok(None);
                }
                thread::sleep(remaining.min(Duration::from_millis(50)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_instance_is_refused_and_lock_can_be_reacquired() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.lock");
        let first = acquire(&path, Duration::ZERO).unwrap().unwrap();
        assert!(acquire(&path, Duration::ZERO).unwrap().is_none());
        drop(first);
        assert!(acquire(&path, Duration::ZERO).unwrap().is_some());
    }

    #[test]
    fn update_restart_waits_for_the_old_instance_to_release() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.lock");
        let first = acquire(&path, Duration::ZERO).unwrap().unwrap();
        let release = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            drop(first);
        });
        let second = acquire(&path, Duration::from_secs(3)).unwrap();
        release.join().unwrap();
        assert!(second.is_some());
    }

    #[test]
    fn update_restart_does_not_wait_forever() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.lock");
        let _first = acquire(&path, Duration::ZERO).unwrap().unwrap();
        assert!(acquire(&path, Duration::from_millis(100))
            .unwrap()
            .is_none());
    }

    // Called by the parent test as a separate process. The ordinary test
    // runner does not acquire a lock or sleep here.
    #[test]
    fn lock_holder_process() {
        let Some(path) = std::env::var_os("CLAUDE_TIMER_RESET_LOCK_TEST") else {
            return;
        };
        let path = std::path::PathBuf::from(path);
        let _lock = acquire(&path, Duration::ZERO).unwrap().unwrap();
        std::fs::write(path.with_extension("ready"), b"ready").unwrap();
        thread::sleep(Duration::from_secs(15));
    }

    #[test]
    fn killing_a_process_releases_its_lock_without_deleting_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.lock");
        let test_module = module_path!().split_once("::").unwrap().1;
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("{test_module}::lock_holder_process")])
            .env("CLAUDE_TIMER_RESET_LOCK_TEST", &path)
            .spawn()
            .unwrap();

        let start = Instant::now();
        while !path.with_extension("ready").exists() && start.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_millis(30));
        }
        let ready = path.with_extension("ready").exists();
        let contender = acquire(&path, Duration::ZERO);
        // Reap the child before asserting, including on a timeout.
        let killed = child.kill();
        let exited = child.wait();
        assert!(ready, "child process never acquired the lock");
        assert!(contender.unwrap().is_none());
        killed.unwrap();
        exited.unwrap();
        assert!(path.exists(), "the persistent lock path should remain");
        assert!(acquire(&path, Duration::ZERO).unwrap().is_some());
    }

    #[test]
    fn cannot_acquire_a_lock_in_a_missing_directory() {
        let dir = tempfile::tempdir().unwrap();
        assert!(acquire(&dir.path().join("missing").join("app.lock"), Duration::ZERO).is_err());
    }
}
