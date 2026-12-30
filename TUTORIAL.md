# Using ocs

[简体中文](TUTORIAL.zh-CN.md) · [Install and build](README.md)

## Find a conversation

1. Start with `ocs doctor`. It reports paths, executable discovery, schemas, WAL status, counts and parse warnings. Missing tools are optional. A warning produces a nonzero diagnostic exit status.
2. Run `ocs` for all projects, or `ocs .` to focus on the current directory and its Git repository. The nearest `.git` directory or file defines the root. `ocs -p DIR` restricts results to that directory and descendants. `--tool cc` selects an initial tab in the UI or limits non-interactive commands to that provider.
3. Press `/` and enter a query. `Enter` keeps the results and returns to navigation. Titles support fuzzy matching. Message bodies use literal phrase matching, including punctuation and CJK text. Directory, model, ID and notes are also searchable.
4. Try `tool:cx dir:atlas tag:bug >7d pagination`. It finds Codex sessions with a directory containing atlas, a bug tag and activity within the last seven days. Quote queries containing `>` in a shell.
5. Select a session to preview the first matching turn, then press `→` to browse other questions. `Enter` resumes in the original project. Exit the CLI to refresh the list.

![All tools](docs/screenshot-1.png)

## Controls

| Keys | Action |
| --- | --- |
| `Tab` / `Shift+Tab`, `1–5` | All, OpenCode, Claude Code, Codex, Antigravity |
| `↑↓` / `j k`, `Home End` | Select a group, session or question |
| `←`, `→`, `Enter` on a project | Collapse, expand, toggle |
| `F6` | Cycle through time order and, during search, relevance. Pins stay first |
| `/`, `Ctrl+U`, `Esc` | Start search, clear the input, dismiss a filter or go back |
| `c`, `F5` | Toggle current project, refresh the index |
| `→ ←`, `v`, `i` | Enter or leave turns, full preview, activity markers |
| `PgUp PgDn`, `Ctrl+U/D` | Scroll the preview while navigating |
| `Enter`, `o` / `Shift+Enter`, `Ctrl+E` | Resume, select a preset, fork (oc, cc, cx) |
| `n`, `h`, `s` | New session, handoff, usage (left/right changes period) |
| `r` / `Ctrl+R`, `p`, `t`, `m` | Rename, pin, comma-separated tags, note |
| `Ctrl+Y`, `y`, `b` | Copy raw ID, selected answer or a code block |
| `Space`, `Delete` | Mark sessions, review deletion. `y` confirms, `Esc` cancels |
| `F8`, `?`, `q` | Release or restore mouse capture, help, quit |

### Browse with the mouse

- Click a tab or pixel logo to select a tool. Click the same logo again to return to All. The search box shows live counts. Click `×` to clear it.
- Click a project row to collapse or expand it. Its count reflects the current filters. Click the sort label above the list to change the order. Session rows show the tool, age, pin and model when available. A turn number replaces the age for body matches.
- Click once to select a session, twice to resume. Right-click for session actions, including Fork for supported tools. The bottom buttons change during search, multi-selection and preview.
- Scroll the pane under the pointer, drag either scrollbar or drag the blue divider to resize the panes. Narrow windows stack the panes. Press `v` to enlarge the preview or `F8` to select text in the terminal.

Collapsing a project clears its marks and disables group deletion. Changing tools or filters clears all marks. Right-click **Delete session** to target just that session. Use **Delete marked** for a batch. Both actions require reviewing the list and pressing `y` to confirm.

On Linux and macOS, enable mouse reporting in your terminal. If clicks only select text, check the terminal settings and the `F8` toggle. When using tmux or SSH, ensure mouse events reach the terminal running ocs.

### Read and copy messages

The chronological preview opens at the latest turn or first search match. Press `→` to browse one question at a time and `←` to return. Times use the local time zone and are omitted when unavailable. Model and usage come from the session log. Click **Details** for paths, tags, notes, usage breakdown and activity markers.

The preview renders Markdown headings, lists, quotes, tables, inline code and code blocks. Common keywords, strings, numbers and comments are highlighted. Click **Copy** next to a message for its original text or next to a code block for just the code. The top **Copy** action and `y` copy the active turn’s reply.

![Single turn with usage details and code copying](docs/screenshot-2.png)

## Start, hand off and export

Right-click **Export transcript**, enter a new path and press `Enter` to save all questions, answers and activity summaries as Markdown. Existing files are never overwritten.

Select a project and press `n` to choose a tool and preset. On a session, press `h` and type the number of recent turns to keep (default 5). Enter `0` for all user requests and the last reply. Press `d` to include recorded file and line counts. Choose the clipboard, a file or a target tool and confirm with `Enter`.

Handoff includes the project path, title and selected conversation. Launching passes the text as an argument to the target CLI. It may be visible in process listings or sent to that tool’s model service. Export first to review sensitive text. For long prompts, select fewer turns or save to a file. `export` produces the full transcript, while `handoff` selects context. `-o` only creates new files.

```sh
ocs -l --format tsv
ocs -l --json
ocs search "tool:ag dir:atlas >7d pagination" --json
ocs --show cx:example --json
ocs export cc:example -o transcript.md
ocs handoff ag:example --recent 3 --changes -o next.md
ocs handoff ag:example --to cx --print-cmd
ocs handoff oc:example --to cc --preset fast --print-cmd
ocs new cc . --preset fast --print-cmd
ocs --resume oc:ses_example --fork --print-cmd
ocs stats --period month --json
ocs completions zsh
```

- `ocs -l --json` returns summaries. Reuse each `key` in other commands. `matched_turn` starts at 1. `--show KEY --json` and `export KEY --json` include full `turns`. Headerless TSV fields are key, update time in milliseconds, title, directory, model and matched turn.
- `--last [N]` orders by latest activity, ignoring pins. N defaults to 1. Bare IDs refer to OpenCode unless `--tool` selects another source. Deletion requires complete IDs.
- `stats --period day|week|month` attributes the whole session to its last activity date and groups by tool and project. Missing usage is shown as zero. Cache and reasoning counts may be subsets of totals. Use provider bills for exact charges.
- Generate completions for `bash`, `zsh`, `fish` or `powershell`. `--print-cmd` prints a launch without executing it and uses PowerShell syntax on Windows.

## Configuration

The optional file is `~/.config/ocs/config.toml` or `OCS_CONFIG`. Presets are argument arrays. Set `NO_COLOR` for a monochrome UI.

```toml
[ui]
lang = "auto"             # auto | zh | en
default_tab = "all"       # all | oc | cc | cx | ag
group_by_git_root = true
theme = "default"         # default | light | plain

[paths]
# opencode = "~/.local/share/opencode"
# claude = "~/.claude"
# codex = "~/.codex"
# antigravity = "~/.gemini/antigravity"

[binaries]
# codex = "/opt/bin/codex"

[presets.claude]
default = []
fast = ["--model", "haiku"]

[presets.codex]
default = []
```

Data paths in `[paths]` take precedence over environment variables and defaults. OpenCode uses `OPENCODE_DATA` then the `OPENCODE_DB` file. The other roots are `CLAUDE_CONFIG_DIR`, `CODEX_HOME` and `ANTIGRAVITY_DATA`. Antigravity also looks under `~/.gemini/antigravity-cli`. Its default executable is `agy` with `antigravity` as a fallback. Resume opens the project folder unless configured. Check your CLI help before setting top-level string arrays `ag_resume` and `ag_prompt` before the first TOML table. Include a `{id}` or `{prompt}` placeholder respectively. When step offsets are unavailable, the preview uses complete chunks.

## Cache and deletion

`OCS_CACHE_DIR` stores `index.db` and `OCS_DATA_DIR` stores `meta.db`. Defaults are `~/.cache/ocs` and `~/.local/share/ocs`. XDG config, data and cache locations are respected. The first scan creates a plaintext full-text index. The old temporary `filecache.json` is neither read nor automatically removed.

On upgrade, old indexes rescan sources once to recover available reply times. The index can be rebuilt. Back up `meta.db` separately to keep pins, tags and notes.

`ocs --delete cc:full-id` shows the targets and asks for confirmation. All disables group deletion. In a tool tab a group covers only visible sessions from that tool. For Claude and Codex, ocs rechecks the file path and refuses to delete transcripts with missing or conflicting native session IDs or unreadable records. The OpenCode CLI may also remove child sessions. Antigravity deletion is disabled. There is no undo.
