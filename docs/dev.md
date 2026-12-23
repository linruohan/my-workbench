# 开发约定

## 环境

- Rust **nightly**（见根目录 `rust-toolchain.toml`；`wb-app` 用到 `let`-chains 等 nightly 语法）
- 工作区 `rust-version = 1.85`；`wb-hadron` 例外（edition 2021 / 1.93，跟随上游 hadron 依赖）
- 本机旁路仓库：`../gpui-kit`（Longbridge GPUI Kit 0.12）
- Windows：VS Build Tools（C++ 桌面开发）

## 常用命令

```bash
cargo run -p wb-app
cargo check --workspace
cargo test --workspace --exclude wb-hadron
cargo fmt
cargo clippy --workspace --exclude wb-hadron --all-targets -- -D warnings
```

> `wb-hadron` 的门禁单独放宽：`all` 仍是 `allow`（保持上游风格），打开 `correctness` / `suspicious` / `perf` / `style` 四组为 warn（见 `crates/wb-hadron/Cargo.toml`）；`--lib` 有依赖上游运行环境的测试，不随 workspace 一起跑。跨度改动时建议先单独 `cargo clippy -p wb-hadron --all-targets`，一次只看一组告警。
>
> **Git Bash 注意**：直接在 Git Bash 里 `cargo test/clippy` 会命中 `/usr/bin/link`（coreutils）而不是 MSVC 链接器，报 `link: missing operand`。请用 “x64 Native Tools Command Prompt” 打开，或先 `call vcvars64.bat` 再跑；只跑 `cargo fmt --check` 不受影响。

## Crate 边界

| Crate | 可依赖 | 禁止 |
| --- | --- | --- |
| `wb-domain` | 标准库 / serde / chrono | IO、gpui、网络 |
| `wb-paths` | 标准库 / dirs | 业务快照、gpui、网络 |
| `wb-store` | `wb-domain`、`wb-paths`、文件系统 | gpui、UI |
| `wb-host` | `wb-domain`、`wb-paths`、系统 API | gpui UI 组件、`wb-store` |
| `wb-agent` | domain / store / host | gpui |
| `wb-hadron` | hadron-* / gpui-kit；`portable-pty`、`chrono`、`tokio` 走工作区版本 | 工作台快照写入 |
| `wb-asr` | 本地 ASR 运行时 | 界面 |
| `wb-app` | 以上全部 + `gpui-kit` | — |

## `wb-hadron` 的改动边界

`wb-hadron` 是从上游 Hadron 的 GPUI 界面移植来的（8.9 万行，单文件最大 `app/actions.rs` 近 6000 行），属于有意的移植债，不追求「改干净」，只求改得可回溯：

- 上游镜像文件（`app/render/**`、`app/settings/**`、`theme/**` 等界面壳）：保持上游写法，只为编译、皮肤、门禁做最小改动；改之前先确认是不是上游本来就这样。
- 本地补丁：贴着工作台需求的新增能力（窗口可见性驱动退避、内嵌 Chamber、`render_sidebar_surface` 这类宿主接口）。改动点请就地写一行注释说明「为什么不是上游的写法」，并在 `docs/design.md` 第 6 节登记归属。
- 同步上游时按文件 `git diff` 迁移本地补丁，不要整目录覆盖。
- `gpui-kit` 必须钉死同一 rev（tree-sitter 0.26 / 0.27 冲突）；升级 `hadron-*` 依赖时要连带重验 `wb-hadron` 与 `gpui-kit` 三方版本。
- CI 侧（`.github/workflows/release.yml`）把构建超时放宽，避免 `wb-hadron` 编译拖垮整体门禁。

## 数据

- 快照：`%APPDATA%\my-workbench\workbench.json`（任务 / 项目 / 标签 / 残留应用内笔记 / 通知 / 定时任务 / 旧 Agent 索引）
- 会话正文：`agent_messages/<thread>.json` 分片（与快照分开写，只重写有改动的会话分片；旧单文件 `agent_messages.json` 启动时合并迁移并改名 `agent_messages.migrated-<stamp>.json` 留档；旧版放在快照里的消息同样在启动时迁移过来）
- 偏好：`prefs.json`（含 `themeMode` / `uiFont` / `kbMode`）
- 旧主题文件：`theme.json`（只在没有 `prefs.json` 时读一次，不再回写）
- 主聊天座位：工作区 `.hadron/team.json` 与 `~/.hadron/team.json`
- CLI MCP shim：`cli-shims/`（`claude` / `copilot` / `codex` / `opencode` / `pi`、`workbench-mcp.json` 与绝对路径对照 `real-paths.json`）
- LocalQuark：`wb-gluon` 启动后写入本进程 team 覆盖层，把 HTTP / HTTPS 聊天请求转到内置代理，补上工作台工具
- 旧供应商留档：`providers.json`（主聊天座位在 `~/.hadron/team.json`）
- 密钥：`credentials.json`
- 语音 / OCR 模型：`models/<engine>/`
- 滚动备份：`workbench.bak.<day>.json` / `agent_messages.bak.<day>.json`（各留 7 天；会话备份是合并格式，用于分片损坏时按线程恢复）
- 归档：`archive/done-tasks-<stamp>.json`（设置页「归档 6 个月前已完成的任务」，不在备份清单与同步里）
- 损坏留档：`*.corrupt-<stamp>.json` / `prefs.corrupt-<stamp>.json`
- 手工备份：`exports/my-workbench-backup-<stamp>/`，含 `manifest.json`（sha256 清单）
- 恢复：设置页「从备份恢复…」校验清单后暂存 `<data>/restore-<stamp>/`，下次启动落地，旧文件移到 `pre-restore-<stamp>/`

JSON 字段名保持 camelCase，与历史 Tauri 快照兼容。

## 性能基线

热路径相关改动前后各跑一遍，用最小值（`bench_` 用例里已经取最小值）比较相对差：

```bash
cargo test -p wb-domain --lib -- --ignored --nocapture bench_
cargo test -p wb-store  --lib -- --ignored --nocapture bench_
cargo test -p wb-host   --lib -- --ignored --nocapture bench_
cargo test -p wb-app --bin my-workbench -- --ignored --nocapture bench_
# FTS5 触发线：2000 / 5000 / 10000 篇的冷热搜索（写几百 MB 临时文件，release 才有意义）
cargo test -p wb-host --lib --release -- --ignored --nocapture bench_search_vault_scaling
```

- 用例都带 `#[ignore]`，不进普通门禁；数字与口径记在 `docs/性能与缺陷分析-2026-12-09.md`。
- `wb-host` 的检索基准会往临时目录写约 16 MB 文件；本机杀毒软件会让同一二进制两次运行相差近一倍，所以看最小值与相对关系，别拿来当绝对承诺。
- 实机两条（空载 CPU / 滚动帧率）走 `scripts/baseline/`：`seed_baseline` 示例生成 5000 任务 + 1000 通知 + 1.5 万字长笔记（默认值，可用第二个参数改字数；**别用 5000 字**——5 秒滚动会翻到底，撞底后的帧不代表阅读滚动，`scroll_fps.ps1` 会检测并警告），`idle_cpu.ps1` 采 60 秒 CPU，`scroll_fps.ps1` 自动滚 5 秒后由 `analyze_frames.py` 统计帧间隔。帧日志靠 `WB_FRAME_LOG=<文件>` 打开（应用每次 `Render` 追加一行），不设环境变量时零开销。两个脚本都无人值守：seed 会写 `workspaces.json` / `lastNotePath` / `kbMode`，滚动脚本用 `PostMessage(WM_MOUSEWHEEL)` 直接投给目标窗口、再用 `PrintWindow` 截图验证，所以不要求窗口在前台（`SendInput` 只发给前台窗口，前台被别的应用占着时`SetForegroundWindow` 会「成功但无效果」，结果把滚轮发给了别的窗口）。细节见 `scripts/baseline/README.md`。

## 提交

提交前跑门禁：

```bash
cargo fmt --check && cargo clippy --workspace --exclude wb-hadron --all-targets -- -D warnings && cargo test --workspace --exclude wb-hadron
```
