# 打包

当前以 Cargo 发布可执行文件为主：

```bash
cargo build -p wb-app -p wb-asr --release
```

产物（Windows）：

- `target/release/my-workbench.exe` — 主程序
- `target/release/wb-gluon.exe` — 守护进程（与主程序同目录；HTTP / HTTPS LocalQuark 经它补工作台工具）
- `target/release/hadron-forge-mcp.exe` — MCP 启动壳（与主程序同目录；含工作台工具）
- `target/release/wb-cli-shim.exe` — Claude / Copilot / Codex / OpenCode / Pi CLI 的 MCP 配置 shim（与主程序同目录；绝对路径座位也会先收到这份 shim）
- `target/release/wb-asr.exe` — SenseVoice 转写助手（与主程序同目录分发）
- sherpa-onnx shared 运行时 DLL（构建 `wb-asr` 时会拷到 `target/release/`，需一并打包）：
  - `sherpa-onnx-c-api.dll`
  - `sherpa-onnx-cxx-api.dll`
  - `onnxruntime.dll`
  - `onnxruntime_providers_shared.dll`

发版压缩包 `my-workbench-windows.zip` 解压后，上述 exe 与 DLL 全部位于同一层目录；CI 打包步骤会校验 `wb-asr.exe`、`sherpa-onnx-c-api.dll`、`onnxruntime.dll` 存在，缺失即失败。主题不随包分发：7 个 Hadron preset 内置于二进制，用户自定义主题仍存放在用户数据目录 `~/.hadron/themes/`。

可选后续：用 WiX / NSIS / cargo-packager 包装安装器；发版流程见 [`release.md`](release.md)。

依赖本地 `gpui-kit` 时，CI / 发版机需同时检出 `gpui-kit` 到相对路径 `../gpui-kit`，或在 `Cargo.toml` 中改为 crates.io 版本。
