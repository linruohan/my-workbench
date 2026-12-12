# 实机性能基线脚本

§5 的两条实机基线在过去只有目标数字、没有可复现的测量手段。这里补上：

| 场景 | 目标 | 脚本 |
| --- | --- | --- |
| 5000 任务 + 1000 通知，静止 60 秒 | 空载 CPU < 2%（整机口径），无持续 `git status` | `idle_cpu.ps1` |
| 5000 字笔记在 Live/预览模式滚动 5 秒 | 不出现 > 300ms 的重绘 | `scroll_fps.ps1` + `analyze_frames.py` |

两个脚本都是**全自动**的：不需要点任何控件，也不需要人守着按回车。

## 先准备数据

```powershell
cargo run -p wb-store --example seed_baseline -- "$env:TEMP\wb-baseline"
```

生成 5000 个「今日」任务、1000 条通知、一篇约 5000 字的 `vault/baseline-scroll.md`，
并把启动状态一起写好：

- `prefs.json`：`session.nav = knowledge`、`general.lastNotePath` 指向那篇笔记、
  `general.kbMode = live`；
- `workspaces.json`：一个空的 `workspace/` 目录当左栏工作区。

这两个文件缺一不可。少了 `workspaces.json`，应用会走「还没有工作区」空态并把主区
强制切到 Agent，启动页偏好根本不生效；少了 `lastNotePath`，打开应用只看到文件列表，
没有可滚的正文。数据只写在指定目录，不碰真实数据目录。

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

脚本把窗口调到 1790x995（默认窗口 1280 宽时分栏态的预览列只剩一条缝），预热后
把**真实鼠标移动事件**送到分栏右侧的预览列，以 25 格/秒向下滚 5 秒，然后停止应用、
分析帧日志，并留下 `scroll-before.png` / `scroll-after.png` 供对比。

参数：`-ScrollSeconds`、`-WheelPerSecond`、`-Width`/`-Height`、
`-CursorX`/`-CursorY`（客户区比例，决定滚哪一栏）。

**两个踩过的坑**，改脚本时别踩回去：

1. `SetCursorPos` 只挪光标，不产生 `WM_MOUSEMOVE`。GPUI 用自己收到的移动事件定位
   指针，所以只发滚轮会出现「帧在刷、内容不动」。必须先 `SendInput` 一条
   `MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE`（归一化到 0..65535）。
2. 合成点击只有第一次能被界面接受（之后 GPUI 不再响应该位置），所以采样路径不能
   依赖点击导航，只能靠 seed 把「已打开那篇笔记」写进偏好。

帧日志来自 `WB_FRAME_LOG`：应用每次 `Render` 追加一行 `<相对微秒>\t<label>`，
相邻时间戳差就是帧间隔，不需要在代码里埋统计逻辑。

只想要日志、自己手动滚也可以：

```powershell
$env:WB_DATA_DIR = "$env:TEMP\wb-baseline"
$env:WB_FRAME_LOG = "$env:TEMP\wb-baseline\frames.log"
target\release\my-workbench.exe
# 手动滚动 5 秒后关掉应用
python scripts\baseline\analyze_frames.py "$env:TEMP\wb-baseline\frames.log" --last-seconds 5
```

`analyze_frames.py` 输出帧数、p50/p95/p99/max 帧间隔，并把间隔按档位拆开：

| 档位 | 含义 |
| --- | --- |
| `< 10ms` | 同一批输入触发的连发帧，真正的渲染成本在这里 |
| `25–38ms` | 32ms 滚动联动节拍，或滚轮节奏本身 |
| `38–80ms` | 一次节拍被错过（偶发） |
| `80–300ms` | 偏慢（多在滚动结束后的空闲段，间隔里几乎全是等待） |
| `>= 300ms` | 肉眼可见的重绘卡顿，§5 的目标就是这一档为 0 |

**间隔不是单帧渲染耗时**：GPUI 按需重绘，两次 `Render` 之间还包含「等下一个输入」。
所以分析窗口要取滚动那一段（`--last-seconds $ScrollSeconds`），把尾巴上的空闲
等待剔掉，否则 p95/p99 会被 100ms 级的等待抬高，看起来像掉帧。

「Markdown 解析次数 = 1」仍以代码保证为准（预览只在内容变化时重排，滚动只走联动）。