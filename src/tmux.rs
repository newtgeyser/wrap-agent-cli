use anyhow::{Context, Result};
use std::process::Command;

fn shell_quote(arg: &str) -> String {
    if arg.is_empty() {
        return "''".to_string();
    }
    let mut quoted = String::with_capacity(arg.len() + 2);
    quoted.push('\'');
    for ch in arg.chars() {
        if ch == '\'' {
            quoted.push_str("'\\''");
        } else {
            quoted.push(ch);
        }
    }
    quoted.push('\'');
    quoted
}

/// Check if a tmux session with the given name exists.
pub fn has_session(name: &str) -> bool {
    Command::new("tmux")
        .args(["has-session", "-t", name])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Create a new tmux session running Claude Code, and attach to it.
pub fn new_session(name: &str, cwd: &str, extra_args: &[String]) -> Result<()> {
    let mut claude_cmd = String::from("claude");
    for arg in extra_args {
        claude_cmd.push(' ');
        claude_cmd.push_str(&shell_quote(arg));
    }

    let env_var = format!("WAC_INSTANCE={}", name);

    let status = Command::new("tmux")
        .args([
            "new-session",
            "-s",
            name,
            "-c",
            cwd,
            "-e",
            &env_var,
            &claude_cmd,
        ])
        .status()
        .context("failed to run tmux")?;

    if !status.success() {
        anyhow::bail!("tmux new-session failed with status {}", status);
    }

    Ok(())
}

/// Send literal text to a tmux session (no Enter).
pub fn send_keys(name: &str, text: &str) -> Result<()> {
    let status = Command::new("tmux")
        .args(["send-keys", "-t", name, "-l", text])
        .status()
        .context("failed to run tmux send-keys")?;

    if !status.success() {
        anyhow::bail!("tmux send-keys failed");
    }

    Ok(())
}

/// Send Enter key to a tmux session.
pub fn send_enter(name: &str) -> Result<()> {
    let status = Command::new("tmux")
        .args(["send-keys", "-t", name, "Enter"])
        .status()
        .context("failed to run tmux send-keys Enter")?;

    if !status.success() {
        anyhow::bail!("tmux send-keys Enter failed");
    }

    Ok(())
}

/// List wac-managed tmux sessions (those with WAC_INSTANCE env var).
pub fn list_wac_sessions() -> Result<Vec<String>> {
    // First get all tmux sessions
    let output = Command::new("tmux")
        .args(["list-sessions", "-F", "#{session_name}"])
        .output()
        .context("failed to run tmux list-sessions")?;

    if !output.status.success() {
        // No tmux server running = no sessions
        return Ok(Vec::new());
    }

    let session_names: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|s| s.to_string())
        .collect();

    let wac_sessions: Vec<String> = session_names
        .into_iter()
        .filter(|session| is_wac_session(session))
        .collect();

    Ok(wac_sessions)
}

/// Check if a tmux session has the WAC_INSTANCE environment variable.
fn is_wac_session(name: &str) -> bool {
    Command::new("tmux")
        .args(["show-environment", "-t", name, "WAC_INSTANCE"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Kill a tmux session.
pub fn kill_session(name: &str) -> Result<()> {
    let status = Command::new("tmux")
        .args(["kill-session", "-t", name])
        .status()
        .context("failed to run tmux kill-session")?;

    if !status.success() {
        anyhow::bail!("tmux kill-session failed");
    }

    Ok(())
}
