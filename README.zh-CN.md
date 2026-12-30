# ocs · Open Coding Sessions

[English](README.md) · [中文教程](TUTORIAL.zh-CN.md)

在一个终端里浏览 **OpenCode、Claude Code、Codex 和 Antigravity** 的本地历史。记得当时聊过什么，却忘了用的哪家工具？按 `/` 搜正文，命中后直接跳到对应轮次。

![项目树按目录分组，右侧时间线显示提问、回答和 SQL 代码块。截图使用模拟会话](docs/screenshot-1.png)

## 认识新版界面

- **找项目**　点击项目行展开或收起，按 `F6` 切换时间顺序。会话旁显示置顶标记、模型和最近活动时间。
- **找原话**　按 `/` 搜索对话正文。以图中的会话为例，搜索 `dir:atlas tiebreaker` 会跳到关于时间戳相同时如何排序的回答。点 `×` 清空搜索。
- **读代码**　按 `→` 逐条浏览提问，拖动分隔线调宽预览。Markdown 和代码高亮让回答更易读。点消息旁的「复制」获取原文，点代码块旁的「复制」只取代码。
- **继续工作**　双击会话续接，或用右键菜单分叉、重命名、跨工具接力和导出 Markdown。可用操作随工具变化，底部按钮随当前模式变化。

![按提问查看回答、模型和用量，单独复制 SQL 代码块。截图使用模拟会话](docs/screenshot-2.png)

## 快速开始

```sh
git clone --branch feat/rust-rewrite --single-branch https://github.com/duruoxian/ocs.git ocs-preview
cd ocs-preview
cargo build --release --locked
./target/release/ocs doctor
./target/release/ocs
```

Windows 使用 `.\target\release\ocs.exe`。仓库里的 `./ocs` 和 `.\ocs.ps1` 都通过 `cargo run` 启动开发版。浏览和搜索只需一个可执行文件，不依赖 fzf、Python 或外部 SQLite。续接需要相应工具。

本分支是 Rust 预览版。请使用上面的构建命令体验新版界面。默认分支 `main` 的安装脚本安装的是 Python 版。支持的构建目标为 Windows x86_64，以及 Linux 和 macOS 的 x86_64、ARM64。

## 从搜索到继续工作

```sh
ocs                              # 四家混合视图
ocs .                            # 当前项目，默认归并到 Git 根目录
ocs -p /work/atlas --tool oc     # 限定目录和工具
ocs -l --json                    # 摘要列表，包含带前缀的 key
ocs search "tool:cx dir:atlas 分页" --format tsv
ocs --show oc:ses_example
ocs --last 2 --print-cmd         # 只打印第 2 个最近会话的启动命令
ocs export cc:example -o chat.md
ocs handoff ag:example --recent 3 --changes -o next.md
ocs stats --period week
ocs completions powershell
```

用 `Tab` 或 `1–5` 切换工具，`↑↓` 选择，`→` 进入对话，`←` 返回。`Enter` 续接，`Ctrl+E` 分叉，`n` 新建，`h` 接力，`s` 查看统计，`?` 显示快捷键，`q` 退出。按 `F5` 刷新。配置、筛选、快捷键及导出格式见[使用教程](TUTORIAL.zh-CN.md)。

## 数据与操作范围

| 工具 | 来源 | 重命名与删除 |
| --- | --- | --- |
| `oc` OpenCode | 同时读 v2 和旧表，重复 ID 以 v2 为准 | 改原表标题。删除调用官方 CLI，可能连带删除子会话 |
| `cc` Claude Code | `~/.claude/projects` 中的主会话 JSONL | 本地别名。确认并复核身份后删除对应文件 |
| `cx` Codex | `~/.codex/sessions` 中的 JSONL | 本地别名。确认并复核身份后删除对应文件 |
| `ag` Antigravity | `conversation_summaries.db` 和可用的 FTS 分块 | 本地别名。禁止原生删除。默认打开项目目录，可配置 CLI 或导出接力 |

`ocs doctor` 显示路径、可执行文件、表结构、WAL 状态、会话数及解析告警。首次索引会读取历史，之后按源文件变化增量同步。全文以明文保存在本机 `~/.cache/ocs/index.db`，可关闭 ocs 后清除缓存并重建。别名、置顶、标签和备注单独保存在 `~/.local/share/ocs/meta.db`。请保护这两个目录和导出的文件。

浏览、搜索和导出都在本地完成。选择接力目标会把所选历史传给目标 CLI，后者可能发送给模型服务。可先导出 Markdown 检查内容。删除需要确认，全部视图禁止整组删除。

[MIT 许可证](LICENSE)
