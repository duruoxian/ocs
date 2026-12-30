# ocs · Open Coding Sessions

[简体中文](README.zh-CN.md) · [User guide](TUTORIAL.md) · [Download the latest release](https://github.com/duruoxian/ocs/releases/latest)

**ocs 2.0 is a native Rust application.** Search local **OpenCode, Claude Code, Codex and Antigravity** sessions in one terminal. Press `/` to find a phrase across tools, jump to the matching turn, then resume in the original project.

![Collapsible project tree and conversation timeline with a SQL snippet, using sample sessions](docs/screenshot-1.png)

## Explore the new interface

- **Browse projects.** Click a project to expand or collapse it. Press `F6` to change the sort order. Each row shows pins, recent activity and the model when available.
- **Find a specific answer.** Press `/` to search message text. In the example above, `dir:atlas tiebreaker` jumps to the answer about sorting events with identical timestamps. The search box shows the match count. Click `×` to clear it.
- **Copy just the code.** Press `→` to browse questions. Drag the divider to widen the Markdown preview. Click **Copy** beside a message for the original text or beside a highlighted code block for the snippet alone.
- **Continue working.** Double-click to resume or right-click to fork, rename, hand off to another tool or export Markdown. The menu adapts to the tool and the bottom buttons change with the current view.

![A single question with model details, usage and a Copy button for the SQL block, using sample sessions](docs/screenshot-2.png)

## Install or update

Download a binary from [GitHub Releases](https://github.com/duruoxian/ocs/releases/latest) or use the script for your platform to install into `~/.local/bin`. Builds cover Windows x64, Linux x64 and ARM64, and macOS on Intel and Apple Silicon. Browsing and searching need no Rust toolchain, Python or fzf. Resuming a session requires the corresponding CLI.

**Windows x64 · PowerShell**

```powershell
irm https://raw.githubusercontent.com/duruoxian/ocs/main/install.ps1 | iex
```

**Linux and macOS**

```sh
curl -fsSL https://raw.githubusercontent.com/duruoxian/ocs/main/install.sh | sh
```

Reopen your terminal, run `ocs --version` to check the version and `ocs doctor` to check data sources, then run `ocs`. The same scripts upgrade an earlier Python installation. On first launch, ocs builds a search index from your local session files.

### Build from source

```sh
git clone https://github.com/duruoxian/ocs.git
cd ocs
cargo build --release --locked
```

The executable is `target/release/ocs` on Linux and macOS or `target\release\ocs.exe` on Windows.

## Find a session

```sh
ocs                              # All tools
ocs .                            # Current project, grouped by Git root
ocs -p /work/atlas --tool oc     # Directory and tool filter
ocs -l --json                    # Summaries with qualified keys
ocs search "tool:cx dir:atlas pagination" --format tsv
ocs --show oc:ses_example
ocs --last 2 --print-cmd         # Preview the second most recent launch
ocs export cc:example -o chat.md
ocs handoff ag:example --recent 3 --changes -o next.md
ocs stats --period week
ocs completions bash
```

Use `Tab` or `1–5` to switch tools, `↑↓` to move, `→` for turns and `←` to return. Press `Enter` to resume, `Ctrl+E` to fork, `n` to start a session, `h` to hand off and `s` for usage. Use `F5` to refresh, `?` for help and `q` to quit. The [guide](TUTORIAL.md) covers filters, presets, shortcuts and output formats.

## What ocs reads and writes

| Tool | Source | Rename and deletion |
| --- | --- | --- |
| `oc` OpenCode | v2 and legacy SQLite tables, with v2 taking precedence | Updates the original title. Official CLI deletion can include child sessions |
| `cc` Claude Code | Main JSONL transcripts under `~/.claude/projects` | Local aliases. Deletes only a verified transcript after confirmation |
| `cx` Codex | JSONL files under `~/.codex/sessions` | Local aliases. Deletes only a verified transcript after confirmation |
| `ag` Antigravity | `conversation_summaries.db` with FTS chunks when available | Local aliases. No native deletion. Opens the folder by default, with configurable CLI and handoff options |

`ocs doctor` reports paths, executables, schemas, WAL activity, counts and parse warnings. The first run indexes history. Later runs check for changed sources. The local full-text cache at `~/.cache/ocs/index.db` contains plaintext and can be rebuilt after closing ocs. Keep `~/.local/share/ocs/meta.db` to preserve aliases, pins, tags and notes. Protect both directories and your exports.

Browsing, searching and exporting work locally. Selecting a handoff target passes history to that CLI, which may send it to a model service. Export Markdown first to review the text. Deletion requires confirmation. Group deletion is disabled in All.

[MIT license](LICENSE)
