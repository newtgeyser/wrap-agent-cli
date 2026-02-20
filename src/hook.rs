use anyhow::{Context, Result};
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const HOOK_SCRIPT: &str = r#"#!/bin/bash
[ -z "$WAC_INSTANCE" ] && exit 0

INPUT=$(cat)
STOP_ACTIVE=$(echo "$INPUT" | jq -r '.stop_hook_active')
[ "$STOP_ACTIVE" = "true" ] && exit 0

echo "$INPUT" | jq -r '.last_assistant_message' > "/tmp/wac-${WAC_INSTANCE}.response"
exit 0
"#;

/// Path to the hook script.
fn hook_script_path() -> Result<PathBuf> {
    let data_dir = dirs::data_dir()
        .ok_or_else(|| anyhow::anyhow!("could not determine data directory"))?;
    Ok(data_dir.join("wac").join("hooks").join("stop-signal.sh"))
}

/// Path to ~/.claude/settings.json
fn claude_settings_path() -> Result<PathBuf> {
    let home = dirs::home_dir()
        .ok_or_else(|| anyhow::anyhow!("could not determine home directory"))?;
    Ok(home.join(".claude").join("settings.json"))
}

/// The hook command string we expect in settings.json.
fn hook_command() -> Result<String> {
    Ok(hook_script_path()?.to_string_lossy().to_string())
}

/// Ensure jq is available because the stop hook script depends on it.
fn ensure_jq_available() -> Result<()> {
    match Command::new("jq")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => anyhow::bail!(
            "jq is required for wac hooks, but `jq --version` failed with status {}",
            status
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => anyhow::bail!(
            "jq is required for wac hooks but was not found in PATH; install jq and retry"
        ),
        Err(e) => Err(e).context("failed to check jq availability"),
    }
}

/// Check if the Stop hook is already installed in settings.json.
pub fn is_hook_installed() -> Result<bool> {
    let settings_path = claude_settings_path()?;
    if !settings_path.exists() {
        return Ok(false);
    }

    let content = fs::read_to_string(&settings_path)
        .context("failed to read settings.json")?;
    let settings: Value = serde_json::from_str(&content)
        .context("failed to parse settings.json")?;

    let cmd = hook_command()?;
    Ok(has_wac_hook(&settings, &cmd))
}

/// Check if settings JSON contains our hook.
fn has_wac_hook(settings: &Value, hook_cmd: &str) -> bool {
    settings
        .get("hooks")
        .and_then(|h| h.get("Stop"))
        .and_then(|s| s.as_array())
        .map(|matchers| {
            matchers.iter().any(|matcher| {
                matcher
                    .get("hooks")
                    .and_then(|h| h.as_array())
                    .map(|hooks| {
                        hooks.iter().any(|hook| {
                            hook.get("command")
                                .and_then(|c| c.as_str())
                                .map(|c| c == hook_cmd)
                                .unwrap_or(false)
                        })
                    })
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

/// Install the Stop hook: write the script and merge into settings.json.
pub fn install_hook() -> Result<()> {
    ensure_jq_available()?;
    install_hook_script()?;
    install_hook_settings()?;
    Ok(())
}

/// Write the hook script to disk.
fn install_hook_script() -> Result<()> {
    let path = hook_script_path()?;

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .context("failed to create hook directory")?;
    }

    fs::write(&path, HOOK_SCRIPT)
        .context("failed to write hook script")?;

    // Make executable
    let mut perms = fs::metadata(&path)?.permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&path, perms)?;

    Ok(())
}

/// Merge our hook into ~/.claude/settings.json.
fn install_hook_settings() -> Result<()> {
    let settings_path = claude_settings_path()?;
    let cmd = hook_command()?;

    let mut settings: Value = if settings_path.exists() {
        let content = fs::read_to_string(&settings_path)
            .context("failed to read settings.json")?;
        serde_json::from_str(&content)
            .context("failed to parse settings.json")?
    } else {
        // Create ~/.claude/ directory if needed
        if let Some(parent) = settings_path.parent() {
            fs::create_dir_all(parent)?;
        }
        Value::Object(serde_json::Map::new())
    };

    // Don't add if already present
    if has_wac_hook(&settings, &cmd) {
        return Ok(());
    }

    // Build our hook entry
    let our_matcher = serde_json::json!({
        "hooks": [{
            "type": "command",
            "command": cmd
        }]
    });

    // Merge into settings
    let obj = settings.as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("settings.json is not a JSON object"))?;

    let hooks = obj.entry("hooks").or_insert_with(|| Value::Object(serde_json::Map::new()));
    let hooks_obj = hooks.as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("'hooks' in settings.json is not an object"))?;

    let stop = hooks_obj.entry("Stop").or_insert_with(|| Value::Array(Vec::new()));
    let stop_arr = stop.as_array_mut()
        .ok_or_else(|| anyhow::anyhow!("'hooks.Stop' in settings.json is not an array"))?;

    stop_arr.push(our_matcher);

    // Write back
    let output = serde_json::to_string_pretty(&settings)?;
    fs::write(&settings_path, output)
        .context("failed to write settings.json")?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_has_wac_hook_empty() {
        let settings = json!({});
        assert!(!has_wac_hook(&settings, "/some/path/stop-signal.sh"));
    }

    #[test]
    fn test_has_wac_hook_present() {
        let settings = json!({
            "hooks": {
                "Stop": [{
                    "hooks": [{
                        "type": "command",
                        "command": "/some/path/stop-signal.sh"
                    }]
                }]
            }
        });
        assert!(has_wac_hook(&settings, "/some/path/stop-signal.sh"));
    }

    #[test]
    fn test_has_wac_hook_different_command() {
        let settings = json!({
            "hooks": {
                "Stop": [{
                    "hooks": [{
                        "type": "command",
                        "command": "/other/hook.sh"
                    }]
                }]
            }
        });
        assert!(!has_wac_hook(&settings, "/some/path/stop-signal.sh"));
    }

    #[test]
    fn test_has_wac_hook_preserves_existing() {
        let settings = json!({
            "hooks": {
                "Stop": [
                    {
                        "hooks": [{
                            "type": "command",
                            "command": "/existing/hook.sh"
                        }]
                    },
                    {
                        "hooks": [{
                            "type": "command",
                            "command": "/some/path/stop-signal.sh"
                        }]
                    }
                ],
                "PreToolUse": [{
                    "hooks": [{
                        "type": "command",
                        "command": "/other/pre-hook.sh"
                    }]
                }]
            }
        });
        assert!(has_wac_hook(&settings, "/some/path/stop-signal.sh"));
    }
}
