# wac

**Wrap Agent CLI**: run and script Claude Code instances from the command line.

`wac` manages Claude Code processes inside named `tmux` sessions and provides a synchronous
request/response interface on top of them.

This lets you treat Claude Code as a building block: start an instance, use the TUI, send it
instructions, get its response back as text, and orchestrate multiple agents from shell scripts
or other programs.

## How it works

Each `wac` session is a `tmux` session running `claude`. To support synchronous request/response (`wac inject`), `wac` installs a [Stop hook](https://docs.anthropic.com/en/docs/claude-code/hooks) into `~/.claude/settings.json`. When Claude finishes a response in a wac-managed session, the hook writes the assistant's output to `/tmp/wac-<name>.response`, which `wac inject` polls for.

```
wac inject my-agent "Summarize this repo"
  │
  ├─ sends text to tmux session "wac-my-agent"
  ├─ Claude processes the instruction
  ├─ Stop hook writes response to /tmp/wac-my-agent.response
  └─ wac reads the file and prints the response to stdout
```

## Requirements

- **Rust** (build only)
- **tmux**
- **claude** CLI
- **jq** (used by the Stop hook script)

## Build

```bash
cargo build --release
# binary: target/release/wac
```

## Quick start

```bash
# Install the Stop hook (also runs automatically on first `wac start`)
wac setup

# Start a session
wac start my-agent --cwd /path/to/project

# Send an instruction and wait for the response (default timeout: 300s)
wac inject my-agent "Analyze this repository and propose fixes."

# Send text without waiting for a response
wac send my-agent "Continue from the previous step."

# List wac-managed sessions
wac list

# Stop a session (tries /exit first, then force-kills after 5s)
wac stop my-agent
```

## Commands

| Command | Description |
|---------|-------------|
| `wac start <name> --cwd <dir> [-- <claude-args>]` | Start a named session. Extra args after `--` are passed to `claude`. |
| `wac inject <name> <instruction> [--timeout <secs>]` | Send an instruction and block until the response arrives. |
| `wac send <name> <text>` | Send text to a session (fire-and-forget). |
| `wac list` | List running wac-managed sessions. |
| `wac stop <name>` | Stop a session gracefully, with a force-kill fallback. |
| `wac setup` | Install the Stop hook into `~/.claude/settings.json`. |

## Example: scripting multiple agents

```bash
#!/bin/bash

wac start reviewer --cwd ./my-project -- --model sonnet
wac start writer   --cwd ./my-project -- --model sonnet

# Get a code review
review=$(wac inject reviewer "Review src/main.rs for bugs and style issues.")

# Feed the review to another agent to apply fixes
wac inject writer "Apply the following review feedback:\n\n$review"

wac stop reviewer
wac stop writer
```
