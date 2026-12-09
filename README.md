# koala

基于 Rust 的终端 AI Agent，支持通用扩展、历史会话恢复、模型与思考档位切换、
四级工具权限和中英文界面。通过 ReAct 循环调用工具，提供 Plan 模式、Todo、skills、
上下文压缩、子 Agent 和后台任务。

通过版本化 extension 协议接入外部工具和上下文，内置精炼的 Agent 私有记忆。

## 快速开始

### Homebrew 安装（macOS 14+，Apple Silicon）

```bash
brew install KMMoonlightQ/tools/koala
koala
```

无需安装 Rust。首次运行 `koala` 自动创建 `~/.koala/config.toml`，并在界面内引导填写服务地址、API Key 和模型名。填写后按 Ctrl+S 保存并进入对话；已有完整配置会直接打开对话。

输入 `/quit` 退出。更新执行 `brew update` 后再执行 `brew upgrade KMMoonlightQ/tools/koala`。
已有配置和会话保存在程序安装目录之外，升级会保留。

iTerm2 用户可运行一次 `koala setup-iterm2` 安装 Koala 专用快捷键，需要 Python 3。[快捷键设置](docs/guide.md#iterm2-快捷键设置)

### 从源码构建

需要支持 Rust 2024 edition 的 Rust 工具链（含 Cargo），以及支持流式响应和工具调用的
OpenAI 兼容 Chat Completions 端点。

在项目根目录执行：

```bash
cargo build --release
./target/release/koala            # 首次启动在界面内配置模型，然后进入对话
```

也可以安装到 Cargo 的可执行文件目录，后续直接使用 `koala`：

```bash
cargo install --path .
koala --help
```

使用此方式需将 Cargo 的可执行文件目录加入 `PATH`。下文示例使用 `koala`；
未安装时可替换为项目内的 `./target/release/koala`。

## 日常使用

首次启动填写服务商、模型和连接信息，按 Ctrl+S 保存。输入问题后按 Enter 发送。`/plan` 切换规划模式，`/permissions` 调整审批等级，`/sessions` 恢复会话，`/quit` 退出。

默认只自动读取工作区内的普通文件。工作区外读取和敏感文件访问会请求确认。交互模式首次发现项目指令或 `.koala/skills/` 时会询问是否信任。也可以用全局配置 `agent.trusted_projects` 提前授权项目。

- [配置与环境变量](docs/guide.md#配置) · [完整配置示例](config.example.toml)
- [工具权限](docs/guide.md#工具权限) · [会话恢复](docs/guide.md#会话恢复) · [记忆](docs/guide.md#记忆)
- [快捷键](docs/guide.md#快捷键与输入) · [对话命令](docs/guide.md#对话内命令)
- [Agent 架构](docs/guide.md#agent-架构) · [MCP 服务器](docs/guide.md#mcp-服务器) · [扩展开发](docs/guide.md#extension-开发与安装)

## 开发

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```
