# ocs 🗂️

English | 简体中文（当前）

> **Open Coding Sessions** —— 浏览、搜索和继续 opencode / Claude Code / Codex 历史会话。
> **已用 Rust 重构**，提供原生可执行文件，启动更快，安装不再需要 Python。

![会话列表](docs/screenshot-1.png)

## 为什么需要它 👀

ocs 把三家编码 CLI 的历史会话放进一个可搜索的终端界面：

- 🗂️ 按项目或目录分组，组内按最近活动排序
- 🔀 在列表中切换工具，记住上次选择
- 🔍 搜索会话标题和聊天内容
- 👁️ 查看会话详情和对话预览
- 💬 对话视图：展开或收起 AI 回答
- ⏎ 在会话原工作目录里继续使用对应 CLI
- 🧹 重命名 OpenCode 会话、分叉继续、批量删除、复制会话 ID

![对话视图](docs/screenshot-2.png)

## 依赖 🧩

- **fzf ≥ 0.68**：交互式界面
- 至少一家工具有会话数据：opencode、Claude Code 或 Codex
- Linux、macOS 或 Windows 终端

发布的独立二进制已包含 Rust 依赖和 SQLite；安装、运行发布版不需要 Python 或 Rust。

## 安装 📦

### Linux / macOS

```sh
curl -fsSL https://raw.githubusercontent.com/duruoxian/ocs/main/install.sh | sh
```

支持 Linux x86_64、macOS Intel 和 Apple Silicon。

### Windows（PowerShell）🪟

```powershell
winget install junegunn.fzf
irm https://raw.githubusercontent.com/duruoxian/ocs/main/install.ps1 | iex
```

安装器会在需要时将 `%USERPROFILE%\.local\bin` 加入用户 PATH；如果提示有 PATH 变更，请重开终端。

### 从源码构建

```sh
cargo build --release
```

仓库中的 `ocs` 是开发启动脚本（调用 `cargo run`），`ocs.ps1` 是 PowerShell 对应入口。
普通使用请通过上面的安装命令安装预编译版本。

## 使用 ⌨️

```sh
ocs                 # 打开会话列表
ocs -h              # 完整帮助
ocs -p /path/to/dir # 只看指定目录（含子目录）
ocs --last [N]      # 直接继续最近第 N 个会话
ocs --show ID       # 查看会话（支持 oc:/cc:/cx: 前缀）
ocs --delete ID...  # 删除会话（需确认）
ocs -l              # 纯文本列表，适合管道和脚本
```

界面内：打字搜索，方向键浏览，`Enter` 继续，`→` / `←` 打开或退出对话视图，`ctrl-r`
重命名 OpenCode 会话，`ctrl-d` 删除，`ctrl-e` 分叉 OpenCode 会话，`ctrl-y` 复制会话 ID，
`esc` 退出。

## 数据与隐私 🔒

ocs 以只读方式读取 OpenCode SQLite 数据库，并解析 Claude Code 与 Codex 的 JSONL 会话文件。
为加快重复搜索，聊天文本会以 JSON 格式缓存在系统临时目录；不会发送到网络服务。
删除操作需要确认；Claude Code 和 Codex 的文件删除仅允许发生在各自会话目录中。

## 发布版本

GitHub Releases 提供 Linux x86_64、macOS Intel / Apple Silicon 和 Windows x86_64 独立二进制；
Linux ARM 用户可按上面的步骤从源码构建。发布工作流从版本标签构建各平台文件。

## License

MIT ♥️
