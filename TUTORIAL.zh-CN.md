# ocs 使用教程

[English](TUTORIAL.md) · [安装与构建](README.zh-CN.md)

## 找回一段对话

1. 运行 `ocs doctor` 查看本机有哪些数据源。缺少某个工具不影响浏览其他工具。结构或解析告警会显示在诊断结果和界面底部，诊断命令遇到告警会返回非零状态。
2. 运行 `ocs` 查看所有工具，或在项目内运行 `ocs .`。默认向上寻找最近的 `.git` 目录或文件。`ocs -p DIR` 严格限定目录和子目录。`--tool cc` 在界面中指定初始页，在非交互命令中限制数据源。
3. 按 `/` 搜索，按 `Enter` 保留结果并返回列表。标题支持模糊匹配，正文按连续短语搜索，支持中文、标点与长回复。也可搜目录、模型、会话 ID 或备注。
4. 例如 `tool:cx dir:atlas tag:bug >7d 边界条件` 查找最近 7 天有活动、目录包含 atlas、标签为 bug 的 Codex 会话。`>7d` 在此表示活动时间晚于 7 天前。在 shell 中请给含 `>` 的查询加引号。
5. 选中会话查看命中轮次，按 `→` 浏览其他提问。按 `Enter` 在原项目续接。退出 CLI 后会回到列表并刷新数据。

![四家混合列表](docs/screenshot-1.png)

## 键盘和鼠标

| 按键 | 操作 |
| --- | --- |
| `Tab` / `Shift+Tab`、`1–5` | 依次切换全部、OpenCode、Claude Code、Codex、Antigravity |
| `↑↓` / `j k`、`Home End` | 选择分组、会话或提问 |
| 项目行上的 `←`、`→`、`Enter` | 收起、展开、切换折叠状态 |
| `F6` | 切换时间顺序，搜索时还可按相关度排序。置顶优先 |
| `/`、`Ctrl+U`、`Esc` | 开始搜索、清空搜索输入、清除筛选或返回 |
| `c`、`F5` | 切换当前项目范围、刷新索引 |
| `→ ←`、`v`、`i` | 进入或返回对话、全屏预览、显示工具与推理标记 |
| `PgUp PgDn`、`Ctrl+U/D` | 在列表模式滚动预览 |
| `Enter`、`o` / `Shift+Enter`、`Ctrl+E` | 默认续接、选择预设、分叉（支持 oc、cc、cx） |
| `n`、`h`、`s` | 新建、接力、统计（左右切换日周月） |
| `r` / `Ctrl+R`、`p`、`t`、`m` | 重命名、置顶、编辑逗号分隔的标签、编辑备注 |
| `Ctrl+Y`、`y`、`b` | 复制原始 ID、所选回答、选择代码块复制 |
| `Space`、`Delete` | 多选、打开删除确认框。`y` 确认，`Esc` 取消 |
| `F8`、`?`、`q` | 释放或恢复鼠标、帮助、退出 |

### 用鼠标浏览

- 点击工具页或彩色像素 Logo 切换工具，再点同一 Logo 返回全部。搜索框右侧显示匹配数，点 `×` 清空搜索。
- 点击项目行展开或收起，项目名旁的数字是符合筛选条件的会话数。点列表右上角切换排序。会话行显示工具、相对时间、置顶星标，以及可用的模型名称。命中正文时会标出轮次。
- 单击选择会话，双击续接。右键打开操作菜单。底部按钮随搜索、多选和预览模式变化。支持分叉的工具会显示分叉入口。
- 滚轮作用于指针所在的窗格。拖动滚动条定位，拖动中间的蓝色竖线调整左右宽度。窄屏自动上下布局，按 `v` 放大预览。按 `F8` 可交还鼠标给终端选择文字。

收起项目会取消该项目内的勾选，也会禁用整组删除。切换工具或更改筛选会清空多选。右键“删除此会话”只针对右键选中的一条。批量删除请用底部“删除选中”。两种方式都要核对列表，再按 `y` 确认。

Linux 和 macOS 的终端需要启用鼠标报告（Mouse Reporting）。如果点击只会选择文字，请检查终端设置和 `F8` 状态。使用 tmux 或 SSH 时，鼠标事件也需要能传到运行 ocs 的终端。

### 阅读和复制对话

预览按时间顺序显示提问和回复，默认定位到最新一轮或首个搜索命中。按 `→` 可按提问查看单轮内容，按 `←` 返回。时间使用本地时区，来源缺少时间时留空。模型与用量取自会话记录。点击“详情”查看项目路径、标签、备注、用量明细和工具活动标记。

预览支持 Markdown 标题、列表、引用、表格、行内代码和代码块。代码块会为常见关键字、字符串、数值和注释着色。点击消息旁的“复制”可取得该条原文，代码块旁的“复制”只取代码。顶部“复制”和 `y` 复制当前轮次的回答。

![单轮预览、用量明细和代码复制](docs/screenshot-2.png)

## 新建、接力与导出

右键选择“导出完整对话”，输入新文件路径并按 `Enter`，即可将各轮提问、回复和活动摘要保存为 Markdown。已有文件不会被覆盖。

选中项目按 `n`，选择工具和预设。在会话上按 `h`，输入要保留的最近轮数（默认 5），或输入 `0` 保留全部用户提问和最后一次回复。按 `d` 切换文件和行数变更摘要。选择剪贴板、文件或要启动的工具，再按 `Enter`。

接力内容含项目路径、标题和所选对话。直接启动会将文本作为参数交给目标 CLI，可能被进程列表或模型服务看到。涉及敏感内容时先导出检查。参数过长时请减少轮数或导出文件。`export` 导出完整记录，`handoff` 导出选定范围，`-o` 只创建新文件。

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

- `ocs -l --json` 输出摘要数组，`key` 可直接用于后续命令，`matched_turn` 从 1 开始。`--show KEY --json` 和 `export KEY --json` 包含完整 `turns`。TSV 列依次是 key、更新时间（毫秒）、标题、目录、模型、命中轮次，无表头。
- `--last [N]` 按最近活动倒序选择，默认 1，不受置顶影响。无工具前缀的 ID 默认指 OpenCode，显式 `--tool` 可改变默认值。删除必须给出完整 ID。
- `stats --period day|week|month` 按会话最后活动时间归集整段会话的已记录用量，按工具和项目汇总。上游未提供的数值按 0 显示，缓存和推理可能是总数的子集。此统计不能代替账单。
- `completions` 支持 `bash`、`zsh`、`fish`、`powershell` 等 Shell。`--print-cmd` 仅展示命令，Windows 使用 PowerShell 语法。

## 可选配置

默认文件是 `~/.config/ocs/config.toml`，可由 `OCS_CONFIG` 指定。预设按参数数组传递，`NO_COLOR` 可关掉界面颜色。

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

数据路径按 `[paths]`、环境变量、默认位置的顺序解析。OpenCode 先看 `OPENCODE_DATA`，再看 `OPENCODE_DB` 文件。其他工具使用 `CLAUDE_CONFIG_DIR`、`CODEX_HOME`、`ANTIGRAVITY_DATA`。Antigravity 也探测 `~/.gemini/antigravity-cli`。默认使用 `agy` 或 `antigravity`，未配置续接参数时打开工作目录。确认本机 CLI 帮助后，可在首个 TOML 表之前设置顶层字符串数组 `ag_resume` 和 `ag_prompt`，分别包含 `{id}` 和 `{prompt}` 占位符。没有消息偏移信息的历史按分块展示。

## 缓存和删除

`OCS_CACHE_DIR` 指向存放 `index.db` 的目录，`OCS_DATA_DIR` 指向存放 `meta.db` 的目录。默认目录分别为 `~/.cache/ocs` 和 `~/.local/share/ocs`，也遵循 XDG 的 CONFIG、CACHE 和 DATA 路径变量。首次读取会将消息明文写入本地全文索引。旧版本临时目录中的 `filecache.json` 不再读取或自动删除。

旧版本索引首次升级时会重新读取来源，补齐可用的回复时间。索引可以重建，`meta.db` 中的置顶、标签和备注请单独备份。

`ocs --delete cc:完整ID` 逐条展示目标并等待确认。全部视图禁用整组删除。工具页上的分组操作只包括当前筛选可见的本工具会话。Claude 和 Codex 会话文件删除前会重新校验路径与身份。若文件缺少原生会话 ID、包含冲突的 ID 或有无法解析的记录，ocs 将拒绝删除。OpenCode 官方命令可能同时删除子会话。Antigravity 原生删除被禁用。删除无法通过 ocs 撤销。
