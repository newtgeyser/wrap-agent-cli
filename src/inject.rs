use anyhow::{Context, Result};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::tmux;

/// Path to the response file for a given instance.
fn response_file(name: &str) -> PathBuf {
    PathBuf::from(format!("/tmp/wac-{}.response", name))
}

/// Path to the lockfile for a given instance.
fn lock_file(name: &str) -> PathBuf {
    PathBuf::from(format!("/tmp/wac-{}.lock", name))
}

/// A simple file-based lock.
struct FileLock {
    path: PathBuf,
}

impl FileLock {
    /// Acquire a lockfile, waiting up to `timeout` for it.
    fn acquire(path: PathBuf, timeout: Duration) -> Result<Self> {
        let start = Instant::now();
        loop {
            // Try to create the lockfile exclusively
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(_) => return Ok(FileLock { path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    // Check for stale lockfile (older than 10 minutes)
                    if let Ok(metadata) = fs::metadata(&path) {
                        if let Ok(modified) = metadata.modified() {
                            if modified.elapsed().unwrap_or_default() > Duration::from_secs(600) {
                                eprintln!("wac: removing stale lockfile {:?}", path);
                                let _ = fs::remove_file(&path);
                                continue;
                            }
                        }
                    }

                    if start.elapsed() > timeout {
                        anyhow::bail!(
                            "timed out waiting for lockfile {:?} (another inject may be running)",
                            path
                        );
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
                Err(e) => {
                    return Err(e).context(format!("failed to create lockfile {:?}", path));
                }
            }
        }
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Send an instruction and wait for the response.
pub fn send_and_wait(name: &str, instruction: &str, timeout_secs: u64) -> Result<String> {
    let timeout = Duration::from_secs(timeout_secs);

    // Acquire lockfile to serialize concurrent injects
    let _lock = FileLock::acquire(lock_file(name), timeout)
        .context("failed to acquire inject lock")?;

    // Delete any existing response file
    let resp_path = response_file(name);
    let _ = fs::remove_file(&resp_path);

    // Send the instruction
    tmux::send_keys(name, instruction)?;
    tmux::send_enter(name)?;

    // Poll for response file
    let start = Instant::now();
    loop {
        if start.elapsed() > timeout {
            anyhow::bail!("timed out waiting for response ({}s)", timeout_secs);
        }

        if resp_path.exists() {
            // Small delay to ensure the file is fully written
            std::thread::sleep(Duration::from_millis(100));

            let content = fs::read_to_string(&resp_path)
                .context("failed to read response file")?;

            // Clean up the response file
            let _ = fs::remove_file(&resp_path);

            return Ok(content);
        }

        // Check that the session is still alive
        if !tmux::has_session(name) {
            anyhow::bail!("tmux session '{}' exited while waiting for response", name);
        }

        std::thread::sleep(Duration::from_millis(500));
    }
}
