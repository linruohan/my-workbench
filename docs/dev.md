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

> `wb-hadron` 的门禁单独放宽：它的 clippy 全关（见 `crates/wb-hadron/Cargo.toml`），且 `--lib` 有依赖上游运行环境的测试，不随 workspace 一起跑。
>
> **Git Bash 注意**：直接在 Git Bash 里 `cargo test/clippy` 会命中 `/usr/bin/link`（coreutils）而不是 MSVC 链接器，报 `link: missing operand`。请用 “x64 Native Tools Command Prompt” 打开，或先 `call vcvars64.bat` 再跑；只跑 `cargo fmt --check` 不受影响。

## Crate 边界

| Crate | 可依赖 | 禁止 |
| --- | --- | --- |
| `wb-domain` | 标准库 / serde / chrono | IO、gpui、网络 |
| `wb-store` | `wb-domain`、文件系统 | gpui、UI |
| `wb-host` | `wb-domain`、`wb-store`、系统 API | gpui UI 组件 |
| `wb-agent` | domain / store / host | gpui |
| `wb-app` | 以上全部 + `gpui-kit` | — |

## 数据

- 快照：`%APPDATA%\my-workbench\workbench.json`（任务 / 项目 / 标签 / 笔记 / 通知 / 定时任务 / Agent 索引）
- 会话正文：`agent_messages.json`（与快照分开写；旧版放在快照里的消息会在启动时迁移过来）
- 偏好：`prefs.json`（含 `themeMode` / `uiFont` / `kbMode`）
- 主题镜像：`theme.json`（与 prefs 同步，兼容旧数据）
- Provider：`providers.json`
- 密钥：`credentials.json`
- 语音 / OCR 模型：`models/<engine>/`
- 滚动备份：`workbench.bak.<day>.json` / `agent_messages.bak.<day>.json`（各留 7 天）
- 损坏留档：`*.corrupt-<stamp>.json` / `prefs.corrupt-<stamp>.json`
- 手工备份：`exports/my-workbench-backup-<stamp>/`，含 `manifest.json`（sha256 清单）
- 恢复：设置页「从备份恢复…」校验清单后暂存 `<data>/restore-<stamp>/`，下次启动落地，旧文件移到 `pre-restore-<stamp>/`

JSON 字段名保持 camelCase，与历史 Tauri 快照兼容。

## 提交

提交前跑门禁：

```bash
cargo fmt --check && cargo clippy --workspace --exclude wb-hadron --all-targets -- -D warnings && cargo test --workspace --exclude wb-hadron
```
