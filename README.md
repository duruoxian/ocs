# ocs · Open Coding Sessions

[简体中文](README.zh-CN.md) · [User guide](TUTORIAL.md)

Search local **OpenCode, Claude Code, Codex and Antigravity** sessions in one terminal. Press `/` to find a phrase across tools, jump to the matching turn, then resume in the original project.

![Collapsible project tree and conversation timeline with a SQL snippet, using sample sessions](docs/screenshot-1.png)

## Explore the new interface

- **Browse projects.** Click a project to expand or collapse it. Press `F6` to change the sort order. Each row shows pins, recent activity and the model when available.
- **Find a specific answer.** Press `/` to search message text. In the example above, `dir:atlas tiebreaker` jumps to the answer about sorting events with identical timestamps. The search box shows the match count. Click `×` to clear it.
- **Copy just the code.** Press `→` to browse questions. Drag the divider to widen the Markdown preview. Click **Copy** beside a message for the original text or beside a highlighted code block for the snippet alone.
- **Continue working.** Double-click to resume or right-click to fork, rename, hand off to another tool or export Markdown. The menu adapts to the tool and the bottom buttons change with the current view.

![A single question with model details, usage and a Copy button for the SQL block, using sample sessions](docs/screenshot-2.png)

## Quick start

```sh
git clone --branch feat/rust-rewrite --single-branch https://github.com/duruoxian/ocs.git ocs-preview
cd ocs-preview
cargo build --release --locked
./target/release/ocs doctor
./target/release/ocs
```

On Windows, use `.\target\release\ocs.exe`. Both `./ocs` and `.\ocs.ps1` run the development build through Cargo. The compiled browser includes its terminal UI and SQLite. It requires no fzf or Python. Resuming a session requires the corresponding tool.

This branch contains the Rust preview. Build from source using the commands above. The installers on `main` install the Python version. Build targets include Windows x86_64 and both x86_64 and ARM64 on Linux and macOS.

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
