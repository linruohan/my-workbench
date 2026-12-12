# 实机性能基线脚本

§5 的两条实机基线在过去只有目标数字、没有可复现的测量手段。这里补上：

| 场景 | 目标 | 脚本 |
| --- | --- | --- |
| 5000 任务 + 1000 通知，静止 60 秒 | 空载 CPU < 2%（整机口径），无持续 `git status` | `idle_cpu.ps1` |
| 5000 字笔记在 Live/预览模式滚动 5 秒 | 不出现 > 300ms 的重绘 | `scroll_fps.ps1` + `analyze_frames.py` |

## 先准备数据

```powershell
cargo run -p wb-store --example seed_baseline -- "$env:TEMP\wb-baseline"
```

生成 5000 个「今日」任务、1000 条通知、一篇约 5000 字的 `vault/baseline-scroll.md`，
并写 `prefs.json` 让应用启动后停在知识库页。数据只在指定目录，不碰真实数据目录。

## 构建 release

基线必须在 release 上跑（`cargo build --release --bin my-workbench`）；debug 构建
`opt-level=1`，数字不能对外承诺。

## 空载 CPU

```powershell
powershell -ExecutionPolicy Bypass -File scripts\baseline\idle_cpu.ps1
```

启动后预热 12 秒（首帧、工作区扫描、守护进程拉起），再每秒采样主进程 CPU 60 秒，
输出 `mean_percent` / `p95_percent` / `max_percent`（整机口径）与 `single_core_pct`，
结果写入 `<数据目录>/idle-cpu.json`。

- 只统计主进程；`wb-gluon` 守护进程是独立进程，要单独看任务管理器。
- 「无持续 `git status`」由代码结构保证（扫描进后台 tick，窗口不可见即停），
  脚本不解析子进程；需要确认时同时看日志里的 `git` 调用。

## 滚动帧率

```powershell
powershell -ExecutionPolicy Bypass -File scripts\baseline\scroll_fps.ps1
```

启动后按提示打开 `baseline-scroll.md`、把鼠标放到正文，按 Enter。脚本会激活窗口、
把光标移到窗口中心，以 25 格/秒向下滚 5 秒，然后停止应用并分析帧日志。

帧日志来自 `WB_FRAME_LOG`：应用每次 `Render` 追加一行 `<相对微秒>\t<label>`，
相邻时间戳差就是帧间隔，不需要在代码里埋统计逻辑。

只想要日志、自己手动滚也可以：

```powershell
$env:WB_DATA_DIR = "$env:TEMP\wb-baseline"
$env:WB_FRAME_LOG = "$env:TEMP\wb-baseline\frames.log"
target\release\my-workbench.exe
# 手动滚动 5 秒后关掉应用
python scripts\baseline\analyze_frames.py "$env:TEMP\wb-baseline\frames.log" --last-seconds 6
```

`analyze_frames.py` 输出帧数、p50/p95/p99/max 帧间隔、>=300ms 的卡顿次数。
「Markdown 解析次数 = 1」仍以代码保证为准（预览只在内容变化时重排，滚动只走联动）。