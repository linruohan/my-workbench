# 打包

当前以 Cargo 发布可执行文件为主：

```bash
cargo build -p wb-app -p wb-asr --release
```

产物（Windows）：

- `target/release/my-workbench.exe` — 主程序
- `themes/` — 主题 JSON。发版压缩包根目录为 `my-workbench.exe` 与同级 `themes/`，程序优先从 exe 所在目录加载
- `target/release/wb-gluon.exe` — 守护进程（与主程序同目录）
- `target/release/hadron-forge-mcp.exe` — MCP 启动壳（与主程序同目录）
- `target/release/wb-asr.exe` — SenseVoice 转写助手（与主程序同目录分发）
- sherpa-onnx shared 运行时 DLL（构建 `wb-asr` 时会拷到 `target/release/`，需一并打包）：
  - `sherpa-onnx-c-api.dll`
  - `sherpa-onnx-cxx-api.dll`
  - `onnxruntime.dll`
  - `onnxruntime_providers_shared.dll`

发版压缩包 `my-workbench-windows.zip` 解压后，上述 exe、DLL 与 `themes/` 全部位于同一层目录；CI 打包步骤会校验 `wb-asr.exe`、`sherpa-onnx-c-api.dll`、`onnxruntime.dll` 存在，缺失即失败。

可选后续：用 WiX / NSIS / cargo-packager 包装安装器；发版流程见 [`release.md`](release.md)。

依赖本地 `gpui-kit` 时，CI / 发版机需同时检出 `gpui-kit` 到相对路径 `../gpui-kit`，或在 `Cargo.toml` 中改为 crates.io 版本。
