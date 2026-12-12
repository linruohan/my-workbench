# 实机性能基线脚本

§5 的两条实机基线在过去只有目标数字、没有可复现的测量手段。这里补上：

| 场景 | 目标 | 脚本 |
| --- | --- | --- |
| 5000 任务 + 1000 通知，静止 60 秒 | 空载 CPU < 2%（整机口径），无持续 `git status` | `idle_cpu.ps1` |
| 长文档（默认 1.5 万字）在 Live 模式滚动 5 秒 | 不出现 > 300ms 的重绘 | `scroll_fps.ps1` + `analyze_frames.py` |

两个脚本都**不需要人守着，也不需要窗口在前台**。

## 先准备数据

```powershell
cargo run -p wb-store --example seed_baseline -- "$env:TEMP\wb-baseline"
# 想改笔记长度（默认 1.5 万字）就在后面加一个字数参数：
# cargo run -p wb-store --example seed_baseline -- "$env:TEMP\wb-baseline" 20000
```

生成 5000 个「今日」任务、1000 条通知、一篇约 1.5 万字的 `vault/baseline-scroll.md`，
并把启动状态一起写好：

- `prefs.json`：`session.nav = knowledge`、`general.lastNotePath` 指向那篇笔记、
  `general.kbMode = live`；
- `workspaces.json`：一个空的 `workspace/` 目录当左栏工作区。

这两个文件缺一不可。少了 `workspaces.json`，应用会走「还没有工作区」空态并把主区
强制切到 Agent，启动页偏好根本不生效；少了 `lastNotePath`，打开应用只看到文件列表，
没有可滚的正文。数据只写在指定目录，不碰真实数据目录。

**笔记为什么默认 1.5 万字而不是 5000 字**：一格滚轮约走 3.8 个源码行，5000 字
（43 小节、约 470 行）在 25 格/秒下 5 秒刚好翻到底，60 格/秒更早。撞底之后继续发
滚轮，滚动位置不变但每格仍会重绘，后半段采到的全是空转帧——早期就是这样把
60 格/秒的 p95 抬到 115ms 的，而文档中段的真实 p95 只有 16.6ms。加长只增加小节数，
单小节内容密度不变，所以排版与语法高亮的单次成本与 5000 字文档一致。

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
用 `WM_MOUSEWHEEL` 让分栏右侧的预览列滚动 5 秒，然后停止应用、分析帧日志，并留下
`scroll-before.png` / `scroll-after.png` 供对比。

参数：`-ScrollSeconds`、`-WheelPerSecond`、`-Width`/`-Height`、
`-CursorX`/`-CursorY`（客户区比例，决定滚哪一栏）。

滚动结束后脚本会**再发一格滚轮并抓图**，用像素差异比例判断这一格是否让画面动了：
一格都没动说明 5 秒里已经翻到底，会打警告让你用更长的文档重跑。判据必须是像素，
不能比 PNG 文件字节——同一个画面两次 `Bitmap.Save` 的字节可以不同（实测撞底时两张图
字节不同、像素差 0.000%）。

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

### 测量口径

`analyze_frames.py` 输出帧数、p50/p95/p99/max 帧间隔，并把间隔按档位拆开：

| 档位 | 含义 |
| --- | --- |
| `< 10ms` | 同一批输入触发的连发帧，真正的渲染成本在这里 |
| `25–38ms` | 32ms 滚动联动节拍 |
| 按输入节奏等待 | 落在这个间隔附近（±25%）的，就是「在等下一个滚轮事件」 |
| `38–80ms` | 漏一拍，或两条事件被合并处理 |
| `80–300ms` | 多数是滚轮频率很低时的等待；扣掉等输入后剩下的才值得看 |
| `>= 300ms` | 肉眼可见的重绘卡顿，§5 的目标就是这一档为 0 |

三个容易读错的点：

1. **间隔不是渲染耗时。** GPUI 按需重绘，两次 `Render` 之间还包含「等下一个输入」。
   `<10ms` 那档才是单帧成本（实测 0.24–0.6ms）。
2. **`80–300ms` 这档会跟着滚轮频率变。** 10 格/秒时它占约 20%，正好等于 100ms 的
   事件间隔；同一份代码换个节奏跑，这档就变了，别当掉帧读。脚本会把实测节奏传给
   分析脚本（`--input-ms`），用它把这批间隔单独归到「按输入节奏等待」。
3. **分析窗口要锚在「滚动结束」上。** 滚动停后还有 600ms 等待与截图，那段时间
   几乎没有渲染、间隔全是空等。脚本用 `--trim-tail-seconds 0.9` 把尾部剔掉。

### 六个踩过的坑，改脚本时别踩回去

1. **`SetCursorPos` 不产生 `WM_MOUSEMOVE`。** GPUI 用自己收到的移动事件定位指针，
   只发滚轮会「帧在刷、内容不动」。第一版采样就是这样，前后截图完全一致。
2. **合成点击只有第一次能被界面接受。** 所以采样路径不能靠点击导航，只能靠 seed
   把「已打开那篇笔记」写进偏好。
3. **`SetForegroundWindow` 会「成功返回但什么也没发生」。** 前台被别的应用占着时，
   Windows 不允许后台进程抢焦点；于是滚轮全发给了前台那个窗口，采到的是「应用只在
   后台 tick 重绘」的假数据（同一份构建，帧数从 390 掉到 90）。现在改为
   `PostMessage(WM_MOUSEWHEEL)` 直接投给目标窗口，并用 `PrintWindow`
   （`PW_RENDERFULLCONTENT`）截图验证——两者都不要求窗口在前台。
4. **`Get-Content` 读正在被追加写的文件会看到过期长度。** 按行号截断日志会漏掉
   大段帧，窗口里只剩零星几帧、间隔显得全是慢帧。所以按「剔除末尾固定时长」锚定。
5. **文档太短会让读数全错。** 撞底后的帧是「在底部继续滚」的空转帧，不是阅读滚动。
   短文档（5000 字）在 25 格/秒下 5 秒就到头，这也是脚本加了撞底检测的原因。
6. **残留的 `wb-gluon` 守护进程会累积。** 主进程被杀后守护进程还在跑，累积三个后
   采样抖动明显变大。脚本只回收「本次运行新增」的守护进程，用户自己开着的实例不动。