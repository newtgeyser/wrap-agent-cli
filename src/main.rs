mod hook;
mod inject;
mod tmux;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "wac", about = "Wrap Agent CLI - Manage Claude Code instances in tmux sessions")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Create a named tmux session running Claude Code
    Start {
        /// Session name
        name: String,
        /// Working directory for the session
        #[arg(long, default_value = ".")]
        cwd: String,
        /// Extra arguments to pass to claude
        #[arg(last = true)]
        extra_args: Vec<String>,
    },
    /// Send instruction and wait for Claude's response
    Inject {
        /// Session name
        name: String,
        /// Instruction to send
        instruction: String,
        /// Timeout in seconds
        #[arg(long, default_value_t = 300)]
        timeout: u64,
    },
    /// Send text to a session (fire-and-forget)
    Send {
        /// Session name
        name: String,
        /// Text to send
        text: String,
    },
    /// List running wac-managed tmux sessions
    List,
    /// Stop a session gracefully
    Stop {
        /// Session name
        name: String,
    },
    /// Install the Stop hook into ~/.claude/settings.json
    Setup,
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Start {
            name,
            cwd,
            extra_args,
        } => cmd_start(&name, &cwd, &extra_args),
        Commands::Inject {
            name,
            instruction,
            timeout,
        } => cmd_inject(&name, &instruction, timeout),
        Commands::Send { name, text } => cmd_send(&name, &text),
        Commands::List => cmd_list(),
        Commands::Stop { name } => cmd_stop(&name),
        Commands::Setup => cmd_setup(),
    }
}

fn validate_session_name(name: &str) -> Result<()> {
    if name.is_empty() {
        anyhow::bail!("session name cannot be empty");
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        anyhow::bail!(
            "invalid session name '{}': only letters, numbers, '_', '-', and '.' are allowed",
            name
        );
    }
    Ok(())
}

fn cmd_start(name: &str, cwd: &str, extra_args: &[String]) -> Result<()> {
    validate_session_name(name)?;

    // Auto-setup hook on first use
    if !hook::is_hook_installed()? {
        eprintln!("wac: Stop hook not found, installing...");
        hook::install_hook()?;
        eprintln!("wac: Stop hook installed.");
    }

    if tmux::has_session(name) {
        anyhow::bail!("tmux session '{}' already exists", name);
    }

    let cwd = std::fs::canonicalize(cwd)
        .map_err(|e| anyhow::anyhow!("invalid working directory '{}': {}", cwd, e))?;

    tmux::new_session(name, &cwd.to_string_lossy(), extra_args)?;
    Ok(())
}

fn cmd_inject(name: &str, instruction: &str, timeout: u64) -> Result<()> {
    validate_session_name(name)?;

    if !tmux::has_session(name) {
        anyhow::bail!("tmux session '{}' does not exist", name);
    }

    let response = inject::send_and_wait(name, instruction, timeout)?;
    print!("{}", response);
    Ok(())
}

fn cmd_send(name: &str, text: &str) -> Result<()> {
    validate_session_name(name)?;

    if !tmux::has_session(name) {
        anyhow::bail!("tmux session '{}' does not exist", name);
    }

    tmux::send_keys(name, text)?;
    tmux::send_enter(name)?;
    Ok(())
}

fn cmd_list() -> Result<()> {
    let sessions = tmux::list_wac_sessions()?;
    if sessions.is_empty() {
        eprintln!("No wac-managed sessions found.");
    } else {
        for s in sessions {
            println!("{}", s);
        }
    }
    Ok(())
}

fn cmd_stop(name: &str) -> Result<()> {
    validate_session_name(name)?;

    if !tmux::has_session(name) {
        anyhow::bail!("tmux session '{}' does not exist", name);
    }

    // Try graceful exit first
    tmux::send_keys(name, "/exit")?;
    tmux::send_enter(name)?;

    // Wait up to 5 seconds for session to close
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if !tmux::has_session(name) {
            eprintln!("Session '{}' stopped gracefully.", name);
            return Ok(());
        }
    }

    // Force kill
    eprintln!("Session '{}' didn't exit gracefully, killing...", name);
    tmux::kill_session(name)?;
    eprintln!("Session '{}' killed.", name);
    Ok(())
}

fn cmd_setup() -> Result<()> {
    hook::install_hook()?;
    eprintln!("wac: Stop hook installed successfully.");
    Ok(())
}
