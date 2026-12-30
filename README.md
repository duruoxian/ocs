# ocs · Open Coding Sessions

English · [简体中文](README.zh-CN.md)

Find an earlier coding conversation and pick up where you left off, even if all you remember is a phrase from the answer.

## New interface · Rust preview

Browse local sessions from **OpenCode, Claude Code, Codex and Antigravity** in one terminal. Click a pixel logo to filter by tool. Click it again to see all four.

![Collapsible project tree and conversation timeline with a SQL snippet, using sample sessions](docs/rust-projects.png)

- **Browse projects.** Click a project to expand or collapse it. Press `F6` to change the sort order. Each row shows pins, recent activity and the model when available.
- **Find a specific answer.** Press `/` to search message text. In the example above, `dir:atlas tiebreaker` jumps to the answer about sorting events with identical timestamps. The search box shows the match count. Click `×` to clear it.
- **Copy just the code.** Press `→` to browse questions. Drag the divider to widen the Markdown preview. Click **Copy** beside a message for the original text or beside a highlighted code block for the snippet alone.
- **Continue working.** Double-click to resume or right-click to fork, rename, hand off to another tool or export Markdown. The menu adapts to the tool and the bottom buttons change with the current view.

![A single question with model details, usage and a Copy button for the SQL block, using sample sessions](docs/rust-conversation.png)

### Try the preview

With Git and [Rust](https://rustup.rs/) installed, run these commands in a Windows, Linux or macOS terminal. They build the preview in its own directory and keep any installed `ocs` in place.

```sh
git clone --branch feat/rust-rewrite --single-branch https://github.com/duruoxian/ocs.git ocs-preview
cd ocs-preview
cargo run --release --locked
```

[Preview source](https://github.com/duruoxian/ocs/tree/feat/rust-rewrite) · [Guide and shortcuts](https://github.com/duruoxian/ocs/blob/feat/rust-rewrite/TUTORIAL.md)

## Python version on main

The screenshots, dependencies and installation instructions below apply to the Python version on `main`, which supports OpenCode, Claude Code and Codex.

![Session list](docs/screenshot-1.png)

## Why 👀

The three coding CLIs — **opencode**, **claude code**, **codex** — each make their past
sessions painfully hard to find: official commands only show the current directory, or just
an ID and a title. Getting back to something you discussed days ago means digging through memory.

ocs gives all of them the ZCode experience:

- 🗂️ **Single-tool view**: the facade shows only the current tool's logo and its sessions
  (grouped by directory, newest first within each group)
- 🔀 **Clickable tool rows**: three rows at the top of the list — click or press Enter to
  switch between the three tools; your last choice is remembered. Uninstalled tools are
  still switchable (they just say "no sessions yet")
- 🔍 **Fuzzy search**: not just titles — the **full conversation content** is searchable
  (find an English-titled session with a Chinese keyword)
- 👁️ **Live preview**: session details plus every question you asked, on the right, as you move
- 💬 **Conversation view**: shows only your questions; click one to expand its AI answer, click again to collapse
- ⏎ **Jump back in**: Enter resumes the session (in its original directory); when the CLI
  exits you're back in the list to pick the next one
- 🧹 Housekeeping: rename (opencode), bulk delete, fork & resume, `ctrl-y` to copy a session ID

![Conversation view](docs/screenshot-2.png)

## Dependencies 🧩

| What | Notes |
|---|---|
| Python 3.8+ | Standard library only, no pip dependencies |
| [fzf](https://github.com/junegunn/fzf) ≥ 0.68 | The UI (`--wrap=word` needs ≥ 0.68; also uses `--info-command`, `execute`/`reload`, `--track`) |
| opencode / claude code / codex | The data sources — **you only get what you have installed** (`~/.local/share/opencode/`, `~/.claude/`, `~/.codex/`) |
| Terminal | Any modern terminal on Linux (best mouse/copy experience on **Konsole**); macOS Terminal.app / iTerm2; Windows Terminal |

## Install 📦

### Linux / macOS

```bash
git clone https://github.com/duruoxian/ocs.git
cd ocs
./install.sh          # installs to ~/.local/bin/ocs and wires up your shell PATH
```

On macOS the only extra step is `brew install fzf` (the clipboard uses the built-in
`pbcopy`; the OSC background-color probe works natively).

### Windows (PowerShell) 🪟

Windows runs the same `ocs` Python script through a thin `ocs.ps1` launcher:

```powershell
winget install Python.Python.3.12     # if you don't have Python yet
winget install junegunn.fzf
cd ocs
./install.ps1
```

Windows differences: select text by **dragging and right-click → Copy** directly (no F8
hand-off needed); `ctrl-y` goes through `clip`; clicking a tool row switches the list
immediately while the logo updates after a restart.

## Usage ⌨️

```bash
ocs        # open the session list (this is the everyday command)
ocs -h     # full help / tutorial
```

Keys:

| Key | Effect |
|---|---|
| Type | Filter (searches titles **and** conversation content) |
| `↑` `↓` | Move; live preview on the right |
| Click/Enter a tool row | Switch opencode / claude code / codex (last choice remembered) |
| `Enter` / double-click | Resume the selected session; back to the list when it exits |
| `→` / `←` | Open / leave the conversation view (click a question row to expand/collapse its answer) |
| `ctrl-r` | Rename session (opencode) |
| `ctrl-d` | Delete (on a group header = the whole group; `tab` multi-select = bulk delete) |
| `ctrl-e` | Fork & resume a copy (opencode) |
| `ctrl-y` | Copy the session ID to the clipboard |
| `Right-click` / `F8` | Hand the mouse to the terminal (drag to select, right-click to copy); `F8` to switch back |
| `esc` | Quit |

Command line:

```bash
ocs -p /path/dir     # only sessions under this directory (subdirectories included)
ocs --last [N]       # resume the Nth most recent session without opening the list
ocs --show ID        # inspect a session in the terminal (oc:/cc:/cx: prefixes; id prefixes work)
ocs --delete ID...   # delete sessions (confirmation first)
ocs -l               # plain-text list (for pipes/scripts)
```

## Under the hood 🔧

- **Data**: opencode is read straight from its SQLite database (WAL, read-only — running
  opencode is never disturbed); claude code / codex sessions are parsed from their JSONL
  files (mtime+size cache, broken lines/files skipped); rename/delete for opencode goes
  through its official CLI, the other two delete their session files (with a realpath guard
  confined to each tool's own directory)
- **UI**: a single fzf instance with `execute`/`reload` — everything happens inside the
  interface; `--track` keeps the cursor stable across refreshes; the logo facade lives in
  the fzf header, so switching tools simply restarts fzf
- **Logos**: opencode's official pixel wordmark (background adapts to your terminal via an
  OSC 11 probe) plus the official Claude / OpenAI brand marks (baked from Wikimedia SVGs) —
  all three normalized to 8 rows
- **Colors**: amber group headers, truecolor grays — and deliberately no cyan (some terminal
  themes render it as a blinding green)
- **Testing**: interactions and mouse flows are regression-tested with real events in an
  isolated Xvfb environment

More day-to-day details in the [tutorial](TUTORIAL.md) (中文版见 [使用教程](TUTORIAL.zh-CN.md))。

## License

MIT ♥️
