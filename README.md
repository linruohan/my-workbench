# 个人工作台 (my-workbench)

本地优先的桌面个人工作台（**Rust + GPUI + gpui-kit**）。任务、定时任务、知识库、Agent、提醒与通知共用一套本机数据，不设云端账号，业务数据只落本机。

当前版本 `0.1.27`。

| 文档 | 说明 |
| --- | --- |
| [`docs/design.md`](docs/design.md) | 产品与架构设计 |
| [`docs/dev.md`](docs/dev.md) | 日常开发约定 |
| [`docs/packaging.md`](docs/packaging.md) | 打包与发版操作 |
| [`docs/release.md`](docs/release.md) | 发布标准 |
| [`docs/tools.md`](docs/tools.md) | Agent 工具面 |

## 结构

```
crates/wb-app      GPUI 窗口与界面（入口二进制 my-workbench）
crates/wb-domain   无 IO 的领域规则
crates/wb-store    内存仓储 + workbench.json / prefs.json 持久化（theme.json 只读导入）
crates/wb-host     原生能力（kb、shell、HTTP、PTT、OCR ONNX、字体）
crates/wb-agent    工作台工具分派、旧回合兼容、Provider
crates/wb-asr      SenseVoice 独立助手进程（避开与 OCR 的 CRT 冲突）
crates/wb-hadron   聊天区与右侧栏（从 Hadron 移植的 GPUI 界面）
```

Hadron 后端（事件场、权限门禁、按哈希编辑与 MCP、守护进程）不随仓库拷贝，直接以 git
依赖取自 [`linruohan/hadron`](https://github.com/linruohan/hadron)，版本锁在根
[`Cargo.toml`](Cargo.toml) 的 `rev` 上。UI 底座 `gpui-kit` 同样来自 git 依赖。

每个被纳管仓库的运行数据在 `<repo>/.hadron/`；并行会话各自使用
`.hadron/sessions/<id>/`，互不干扰。

## 功能概览

- **任务**：今日 / 收件箱 / 已完成 / 计划 / 项目；列表·看板·统计；快速捕获；今/明/清排期；提醒与通知中心
- **定时任务**：每小时/每天/工作日/每周/每月预设、启停、立即执行、到期投递到当前会话。仓库作业另在设置 → 工作区定时
- **知识库**：本机目录建库、文件树、Markdown 编辑与预览
- **AI 聊天**：Hadron 多会话并行、工作区隔离、助手消息 Markdown、Providers 座位、斜杠工具（`/task_list` 等）
- **设置**：主题、HTTP 代理、语音 PTT / SenseVoice 状态、Providers、数据目录
- **命令面板**：`Ctrl+P` / `Ctrl+K`（任务、项目、知识库、会话、页面）

数据目录：`%APPDATA%\my-workbench\`（`workbench.json`、`prefs.json` 等），与旧 Tauri 版本兼容；
仓库级运行数据在 `<repo>/.hadron/`。

## 开发

环境要求：Rust（仓库通过 [`rust-toolchain.toml`](rust-toolchain.toml) 指定 nightly，
rustup 会自动切换）、Visual Studio Build Tools（C++ 桌面开发）、可访问 GitHub
（首次构建需拉取 `hadron` 与 `gpui-kit` 的 git 依赖）。

```bash
cargo build -p wb-asr            # 语音转写助手（与 wb-app 同目录即可被发现）
cargo run -p wb-app              # 启动桌面应用
cargo build -p wb-app -p wb-asr --release  # 发布构建（同时产出 wb-gluon / hadron-forge-mcp / wb-cli-shim）
cargo fmt --check && cargo clippy --workspace --exclude wb-hadron --all-targets -- -D warnings
cargo test --workspace --exclude wb-hadron   # wb-hadron 的测试依赖上游运行环境
```

发版门禁见 [`.cursor/rules/commit-gate.mdc`](.cursor/rules/commit-gate.mdc)。
