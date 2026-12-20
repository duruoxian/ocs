# ocs 🗂️

> **Open Coding Sessions** — browse, search, and resume opencode / Claude Code / Codex sessions.
> Rewritten in Rust for fast startup and easy native-binary distribution.

English | [简体中文](README.zh-CN.md)

![Session list](docs/screenshot-1.png)

## Why 👀

The three coding CLIs — **opencode**, **Claude Code**, and **Codex** — each make their past
sessions hard to find. ocs brings them together in one searchable terminal interface:

- 🗂️ Sessions grouped by project or directory, newest first
- 🔀 Switch between tools from the list; your last choice is remembered
- 🔍 Search session titles and conversation text
- 👁️ Session details and conversation preview
- 💬 Conversation view with expandable answers
- ⏎ Resume in the session's original working directory
- 🧹 Rename OpenCode sessions, fork and resume, bulk-delete, or copy a session ID

![Conversation view](docs/screenshot-2.png)

## Requirements 🧩

- **fzf ≥ 0.68** for the interactive picker
- Session data from at least one of opencode, Claude Code, or Codex
- Linux, macOS, or Windows terminal

The standalone ocs binary includes its Rust dependencies and SQLite; Python and Rust are not
required to install or run a release build.

## Install 📦

### Linux / macOS

```sh
curl -fsSL https://raw.githubusercontent.com/duruoxian/ocs/main/install.sh | sh
```

Supported release binaries: Linux x86_64, macOS x86_64, and macOS Apple Silicon.

### Windows (PowerShell) 🪟

```powershell
winget install junegunn.fzf
irm https://raw.githubusercontent.com/duruoxian/ocs/main/install.ps1 | iex
```

The installer adds `%USERPROFILE%\.local\bin` to the user PATH if needed. Reopen the terminal
when it reports a PATH change.

### Build from source

```sh
cargo build --release
```

The `ocs` shell script in the checkout is a development launcher (`cargo run`); `ocs.ps1` is the
PowerShell equivalent. Use the installers above for a prebuilt release binary.

## Usage ⌨️

```sh
ocs                 # open the session picker
ocs -h              # full command help
ocs -p /path/to/dir # limit sessions to this directory and its descendants
ocs --last [N]      # resume the Nth most recent session
ocs --show ID       # inspect a session (oc:/cc:/cx: prefixes are supported)
ocs --delete ID...  # delete sessions, after confirmation
ocs -l              # plain-text list for pipes and scripts
```

In the picker, type to search, use the arrow keys to browse, `Enter` to resume, `→` / `←` for
conversation view, `ctrl-r` to rename an OpenCode session, `ctrl-d` to delete, `ctrl-e` to fork
an OpenCode session, and `ctrl-y` to copy its ID. Press `esc` to quit.

## Data and privacy 🔒

ocs reads OpenCode's SQLite database in read-only mode and parses Claude Code and Codex JSONL
session files. Conversation text is cached locally as JSON in the operating system's temporary
folder to speed up repeated searches. It is not sent to a network service. Deletions require
confirmation; Claude Code and Codex files are only removed from their respective session
folders.

## Releases

GitHub Releases provide standalone binaries for Linux x86_64, macOS x86_64 / Apple Silicon, and
Windows x86_64. Linux ARM users can build from source using the instructions above. The release
workflow builds platform assets from the tagged source.

## License

MIT ♥️
