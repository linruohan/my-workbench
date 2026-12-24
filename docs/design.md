# 个人工作台 · 设计与实现

状态：与代码 `0.1.27` 对齐（Rust + GPUI + gpui-kit）  
日期：2026-12-20  
范围：单人使用、Windows 优先的桌面应用；**所有业务数据仅保存在本机**

本文同时记录产品意图与当前落地方式。标注「已实现」的部分以代码为准；标注「未落地」的部分保留为后续方向，不应被理解为现有能力。技术栈已由 Tauri/React 整体迁移为 Rust/GPUI。

## 1. 定位

日常工作分散在任务应用、笔记应用和模型客户端里，任务、笔记与对话不共享对象。本应用把这几件事收进一个本地库与一套界面语言：

- 任务采用 Super Productivity 的计划日 / 时刻 / 截止模型；
- 知识库直接用用户自己的本机文件夹，Markdown 保持纯文本；
- Agent 以工作区文件夹为中心，经统一工具面管理任务、知识库与文件；
- 定时任务把「一句话指令 + 重复节奏」投递回当前工作区正在看的会话；
- 提醒、通知、主题、字体与模型配置都留在本机。

数据本地保存是硬性要求：不设云端账号，不把业务库上传到任何服务器。断网时除「请求外部模型 / 首次下载模型」外，主要能力完整可用。

## 2. 已实现能力

| 能力 | 用户感知 | 边界 |
| --- | --- | --- |
| **任务** | 今日、收件箱、已完成、计划、项目、子任务、标签、计时、重复、提醒 | 不承载长文知识 |
| **计划** | 按日期时间线汇总；日历 15 列（可跳过周末）；按小时时间表（全天 + 06–22） | — |
| **定时任务** | 每小时 / 每天 / 工作日 / 每周 / 每月 / 自定义；有指令时写进当前工作区会话并切过去 | 依赖应用在前台或刚启动后的轮询 |
| **知识库** | 本机目录建库；文件树、实时编辑、预览、文件名+正文扫描检索、快速打开、查找替换；`[[双向链接]]` 与反向链接 | SQLite FTS5 索引 / 嵌入检索未落地 |
| **会话** | 工作区、会话、审批、模型、工具、终端、子智能体、插件、MCP | 不直连仓储；写操作过领域函数 |
| **提醒 / 通知** | 计划与截止提醒、应用内通知中心、冷却与稍后提醒 | 系统 Toast 随 `systemNotifications` 开关 |
| **外观** | 浅色 / 深色 / 跟随系统、系统字体扫描、界面字体 | 网页字体偏好字段保留，WebView 未单独套用 |

设置是一棵中文树，由工作台宿主绘制：工作台（常规、通知、语音输入、工具、关于）、外观（工作台外观、会话外观）、模型座位、会话扩展（执行、环境、座位技能、工作区定时、工作台技能、插件、命令、个性化、记忆、子智能体、MCP、钩子）、数据。工作台技能目录在后台扫描，设置页渲染只读缓存。Hadron 只提供座位、用户、会话外观、执行、环境、座位技能与工作区定时页，这些页跟当前前台会话。主聊天座位在「模型座位」页。旧 `providers.json` 编辑器不再挂进这条主路径。侧栏「定时任务」把指令投进当前会话；「工作区定时」跑的是仓库 `.hadron/schedules` 作业，两套入口分开。左栏「会话」的导航 id 是 `session`，旧偏好里的 `agent` 仍能打开同一页。

## 3. 信息架构

侧栏按「任务 / 知识库 / 工作区会话」组织；设置与通知不占常驻第三栏。

```
工作台
├── 任务
│   ├── 今日 / 收件箱 / 已完成
│   ├── 计划
│   ├── 定时任务
│   └── 项目（收件箱 + 自建项目）
├── 知识库
├── 工作区
│   └── 会话（置顶 / 归档）
└── 底栏：本地账号 · 设置
```

任务视图内再切换列表 / 看板 / 统计。命令面板（`Ctrl+P` 或 `Ctrl+K`）跨任务、Hadron 会话、知识库文件、页面与项目检索，不占侧栏项。日常笔记就是知识库里的 Markdown。

## 4. 交互

### 4.1 快捷键

| 键 | 作用 |
| --- | --- |
| `Ctrl+P` / `Ctrl+K` | 打开全局命令面板。聊天区聚焦时 `Ctrl+K` 也打开命令面板；上一个座位用 `Ctrl+Alt+K` |
| `Ctrl+N` | 聚焦当前视图的快速输入 |
| `Ctrl+N`（设置内） | 不拦截 |
| `Esc` | 关闭最上一层宿主浮层（重命名 → 命令面板 → 通知 → 设置）；没有宿主浮层时交给 Hadron |

会话输入框内以 `/` 开头触发斜杠命令；CapsLock 按住说话由语音设置控制。

### 4.2 快速捕获

在今日、收件箱、计划、项目或定时任务视图中输入一句话，提交前解析：

| 片段 | 写入 |
| --- | --- |
| 今天 / 明天 / 周五 / 下周X / M月D日 | `dueDay`，并清空 `dueWithTime` |
| 上午 / 下午 / HH:mm | `dueWithTime`，并清空 `dueDay` |
| `提前N分钟` | 仅在同时解析出计划时刻时写 `remindAt`；仅支持 5 / 10 / 15 / 30 / 60 分钟 |
| `截止今天/明天/周五/下周X/M月D日` | `deadlineDay`（快速捕获不解析截止时刻） |
| `#项目名` | 匹配已有项目；不存在时自动创建 |
| 无日期 | 收件箱项目，两个计划字段都空 |

### 4.3 完成、重复与计时

- 完成时写 `doneOn`，并清除未触发的提醒。
- 重复不是独立配置表：`repeatCfgId` 字段直接存 `TimedSchedule` 的 JSON，可复用与定时任务相同的节奏模型与展示文案。只有主任务可重复。
- 当前只有一个计时任务；切换计时先把上一段结算到原任务，按本地日期累加到 `timeSpentOnDay`，`timeSpent` 为各日之和。
- 有子任务的父任务展示子任务汇总，不单独计时。

### 4.4 提醒与通知

提醒偏移：不提醒 / 到点 / 提前 5·10·15·30 分钟 / 提前 1 小时。

- 计划提醒挂在 `remindAt`，截止提醒独立存 `deadlineRemindAt`。
- 宿主每 15 秒扫描到期提醒与定时任务；到期后写通知、弹出提醒卡并打开通知中心。
- 同一次提醒被忽略后进入约 5 分钟冷却，不反复抢焦点。
- 通知来源包括任务提醒、截止提醒、定时任务与会话系统消息。
- 通知面板保留最近 500 条（先裁已关闭、再裁最旧），并按类型（任务 / 截止 / 日程 / 会话 / 系统）筛选；关闭超 7 天、投递超 30 天的记录在 tick 中自动清掉。
- 通知只有任务类带 `refType: "task"`，只有它们显示「打开」；会话 / 系统通知不会误跳任务。
- `systemNotifications` 开启时，应用内通知会同步弹出系统 Toast（Windows WinRT）。

## 5. 数据模型与持久化

### 5.1 运行时存储

运行时使用 `wb-store` 的 `MemoryWorkbenchRepository`：内存映射 + JSON 快照，界面在 `wb-app`（Rust + GPUI），没有 WebView/localStorage 参与。

- 主快照 `workbench.json`：任务 / 项目 / 标签 / 残留应用内笔记 / 通知 / 定时任务 / 旧 Agent 工作区与会话索引，每次改动去抖后由单后台线程整份写入（临时文件 + rename）。日常笔记在知识库目录，不进这份快照。
- 会话正文：按会话分片存 `agent_messages/<thread>.json`，保存时只重写正文有变化的会话分片（任务勾选、计时结算不碰聊天记录）；旧版 `agent_messages.json` 与快照里的 `agentMessages` 在启动时合并迁移，旧单文件改名 `agent_messages.migrated-<stamp>.json` 留档。
- 每天首次写入前留一份 `workbench.bak.<day>.json` / `agent_messages.bak.<day>.json`（各 7 天；会话备份是合并格式，分片损坏时按线程恢复）；解析失败的文件改名 `*.corrupt-<stamp>.json` 留档，再尝试最新一份备份。
- 手工备份写到 `exports/my-workbench-backup-<stamp>/`，带 `manifest.json`（每个文件的 sha256）；设置页恢复先校验再暂存，下次启动落地，旧文件移入 `pre-restore-<stamp>/`。
- 归档：设置 → 数据 → 「归档 6 个月前已完成的任务」把整棵都完成够久的任务树移出仓库（带删除墓碑，同步不复活），先落一份 `<data>/archive/done-tasks-<stamp>.json`（`archivedAt` / `cutoffMs` / `tasks`）；该目录不进手工 / 每日备份。

快照键：

| 键 | 内容 |
| --- | --- |
| `tasks` / `projects` / `buckets` | 任务、项目、项目桶（`active` / `backlog`） |
| `todayOrder` | 今日手排顺序 |
| `tags` / `taskTags` | 标签与任务标签关系 |
| `notes` | 快照里残留的应用内笔记（`bodyMd`）；界面与命令面板不再把它当作笔记入口 |
| `notifications` | 通知中心记录 |
| `timedTasks` | 定时任务与下次运行时刻 |
| `agentWorkspaces` / `agentThreads` | Agent 工作区与会话 |
| `agentMessages` / `agentApprovals` | Agent 消息与审批记录 |

SQLite 仓储仍是未落地项。当前桌面运行时只读写 JSON 快照，不假设生产库是 `workbench.db`。

### 5.2 任务

`Task` 关键字段：`projectId`、`parentId`、`title`、`notes`、`isDone` / `doneOn`、`dueDay` / `dueWithTime`、`deadlineDay` / `deadlineWithTime`、`remindAt` / `deadlineRemindAt`、`timeEstimate`、`timeSpent` / `timeSpentOnDay`、`repeatCfgId`；重复任务每次勾完会往 `completionLog` 追加一条（完成时间 + 当日 + 累计用时，保留 50 条），任务本身滚到下一次。

不变量放在 `wb-domain`。领域函数不读系统时钟，`now` 由调用方传入；墙钟在 `wb_store::now_ms`。

不变量包括：

- 设置 `dueWithTime` 时清空 `dueDay`，反之亦然；读取时时刻优先。
- 截止字段同理。
- 子任务不能写 `repeatCfgId`。
- 完成时清空提醒。
- 今日成员只看未完成且计划日 ≤ 今天，父任务已在今日时子任务不重复占行。

### 5.3 知识库

知识库正文不进入工作台快照，而是直接读写用户选择的本地目录：

- 支持的扩展：Markdown、常见图片、以及代码 / 配置 / 文本类文件（`wb_domain::is_kb_extension`）。
- 多个库根目录与最近使用记录保存在 `prefs.json`，不是业务快照。
- 日常笔记就是知识库 Markdown。快照里的 `notes` 只为旧数据留档；`note_list` / `note_get` / `note_search` 只读这些残留，写入工具不再出现在主工具面。命令面板和通用 `search` 都不列出它们。

### 5.4 配置与密钥

| 内容 | 位置 |
| --- | --- |
| 常规设置、Agent 个性化、记忆、钩子、子智能体、命令、MCP、技能开关、插件目录 | `prefs.json`。MCP、子智能体、钩子在设置页按列表增删，三份名单分开保存 |
| 主题 | `prefs.json` 的 `themeMode`；旧 `theme.json` 只在没有 prefs 时读一次 |
| 工作区列表与活动下标 | `workspaces.json`（临时文件 + rename；目录暂时不可达时条目保留并灰显，启动不回写） |
| 主聊天座位与模型 | 工作区 `.hadron/team.json`，定义在 `~/.hadron/team.json` |
| 旧供应商留档（主聊天不读） | `providers.json` |
| API Key | `credentials.json`（仅随请求发送给对应 Provider） |
| 本地模型 | `%APPDATA%\my-workbench\models\*` |
| Agent 超长输出 | 工作区 `.hadron\spill\*`（30 天启动清理） |

## 6. 系统架构

整仓为纯 Rust Cargo workspace，UI 使用 GPUI + 本地 `gpui-kit`：

```
wb-app（GPUI + gpui-kit）
├── 任务 / 计划 / 知识库 / 定时 / 通知 / 设置 / 命令面板
├── 嵌入 wb-hadron 聊天区与右侧栏
└── 调用 wb-agent / wb-store / wb-host
wb-hadron
├── 主聊天 UI、会话池、Hadron 设置与 Providers
wb-agent
├── 工作台工具分派、旧回合兼容、Provider HTTP
wb-store
├── MemoryWorkbenchRepository + workbench.json / prefs.json
wb-paths
└── 数据目录解析（`WB_DATA_DIR` / 重定向 / 默认目录）
wb-host
├── kb：目录选择、文件读写、扫描、reveal、Git 分支
├── model_http：模型请求（可代理）
├── speech / voice_ptt：本地 ASR 目录与剪贴板粘贴
├── shell / job：命令执行
└── fonts：系统字体扫描
wb-domain
└── 无 IO 领域规则（任务、定时、快速捕获、Agent 契约）
```

约定：

- 模型请求经 `wb-host::model_http` 发起，便于代理与超时控制。
- 宿主终端和 Hadron 终端共用工作区里的 `portable-pty` 0.9。`chrono` 与 `tokio` 也走同一份工作区依赖。
- 数据目录由 `wb-paths` 解析，`wb-store` 与 `wb-host` 共用。宿主不读 `prefs.json`：语音引擎、语言、录音设备和 HTTP 代理由界面或工具进程注入。
- 隔离靠领域函数、权限门与工具契约，而不是进程边界。
- 提醒与定时扫描在界面层约 15 秒轮询；应用未运行时不会触发。
- 知识库不落 SQLite FTS；检索以文件名扫描与命令面板为主。个人规模继续用 JSON 快照，FTS / SQLite 仍按既有触发线，不提前换库。
- JSON 快照字段保持 camelCase，兼容旧 Tauri 版本数据。
- `wb-hadron` 继续当移植层：只收嵌入 API，不重写 Chamber。下次升 `hadron-*` git rev 时再看上游 `field_cache` 是否有界，并重验 `gpui-kit` / tree-sitter pin。
- 启动与切工作区走同一条 Chamber 规则：先放数据目录下的空壳，默认会话只投影一次，再把它收成左栏/设置用的壳。启动同步投影默认会话，切工作区把这次投影放到后台。并行会话只替换聊天和右栏；Hadron 浮层跟前台会话，设置树由宿主绘制，座位与执行页也跟前台会话 Chamber。打开或关闭设置时，在后台读取 `chamber.json` 与 team 文件，再套进所有已打开的会话投影；从左栏点设置时，这次同步延后到 Chamber 点击回调返回之后。默认会话留在会话池里，左栏不提供关闭，避免壳还在用时把守护进程停掉。会话切换走左栏工作区列表，主区不再放会话标签栏。已打开的会话正常显示，未打开和归档的会话灰显；并行会话可在左栏菜单关闭，只卸会话池，磁盘 field 保留。切工作区时在后台停掉旧工作区已打开会话的守护进程；若切回来时该会话又打开了，停完后再拉起。
- 颜色与界面字体只写 `prefs.json`。`theme.json` 与 `chamber.json` 里的配色、强调色、界面字体只读兼容：嵌入后保存会丢掉 chamber 侧这些字段，代码字体仍由 chamber 写。

### 6.1 谁拥有什么数据

两套 Agent 运行时并存是既成事实。定位说清楚，才不会出现「同一份聊天记录两个地方都在写」：

| 链路 | 定位 | 拥有的数据 | 不负责 |
| --- | --- | --- | --- |
| `wb-hadron` + `hadron-*` | 主 Agent 页面、终端、右侧栏的 UI 与协议客户端 | 工作区 `.hadron/field.jsonl`（会话事件流）、`sessions/`（非默认会话目录，`archived.json` 记归档标记）、`spill/`（超长输出）、gluon 守护进程 | 任务/项目/通知，以及界面外的任何快照写入 |
| `wb-agent` | 工作台工具适配器 | 通过 `wb-store` 读写任务、通知与工具结果 | 主 Agent 页面的会话流（那是 hadron 的 field） |
| `wb-store` | 工作台业务快照 | `workbench.json`（任务/项目/标签/残留应用内笔记/通知/定时）、`prefs.json`；`agent_messages/` 只保留旧分片供读取 | 知识库正文（直接读写用户目录）、field |

由此得到几条硬约定：

- 通知只从 `wb-app` 发起（`AppState::push_notification`），`wb-hadron` 不写通知。
- 知识库正文以磁盘文件为准，缓存（预览、搜索结果）都只是派生数据，可随时丢弃重建。
- 主 Agent 页面的历史以 hadron 的 `sessions/` 为准。`workbench.json` 里的旧 Agent 线程和 `agent_messages/` 分片只读兼容，主聊天里的子智能体改为新开 Hadron 会话。
- 跨线程写快照只走 `wb_store::update_store()`（进程内串行化的读改写），不要 `load_store()` + `save_store()`。
- 界面改完数据后，磁盘增量合并与快照导出在后台做；15 秒 tick 同样走后台。启动时只同步读取活动工作区的会话列表，其余工作区与左栏会话列表的定期刷新都在后台读盘。打开会话后也在后台刷新左栏列表。切工作区时会话列表一律后台刷新，已读过的先用缓存。切工作区与关闭会话时，守护进程在后台停止。归档、删除、重命名先改左栏，写盘放到后台。设置 → 数据里的备份、恢复校验、目录迁移、从文件合并和旧任务归档也在后台做。等 `workbench.lock`、读 `workbench.json` 和写盘期间不占界面状态锁；合并期间如果界面改了仓库，丢掉这份过期结果再试。落盘时也会把磁盘上多出来的索引行并进即将写入的快照，避免子智能体刚写下的任务/会话被内存旧副本盖掉。合并失败写进标题栏，不再显示「已保存」。
- 界面改完偏好后，`prefs.json` 由单后台线程写入，只保留最新一份；写前吸收工具进程改过的跑表。写 `prefs.json` 时先复制内存偏好，等 `prefs.lock` 期间不占界面状态锁。15 秒 tick 也在后台吸收跑表。退出时同步写完内存里的最新偏好。切工作区与新增工作区时，`workspaces.json` 也在后台写；退出前同步写完当前列表。
- 知识库预览解析图片路径时先查已扫描的文件列表；列表就绪后不再探磁盘。新建笔记在后台落盘后再打开。新会话先在内存占住目录名，建目录交给后台投影。筛选文件树也在后台组装，渲染只读上一份结果。
- 启动只同步探测活动工作区是否可达，其余工作区放到后台。切工作区时的 `is_dir` 也在后台做，避免网络路径卡住点击。设置里添加技能目录、工具详情「打开位置」的 `is_file` 也不在界面线程探磁盘。语音预热和测试麦克风用已经扫好的引擎状态，枚举输入设备放到后台。设置页数据目录状态在后台读取，渲染只读缓存；打开数据目录也不在界面线程解析路径。知识库反链扫描复用列目录时建好的双链索引。工作区定时表在短时间内复用上次探测结果，渲染路径不每帧探磁盘。
- 命令面板的「会话」打开 Hadron 工作区会话，不再操作 `workbench.json` 里的旧 Agent 线程。
- 定时投递把提示词写成当前 Hadron 会话的 `Human`/`Message`，再唤醒该会话的 gluon；回复出现在主聊天里。
- 与主程序同目录的 `hadron-forge-mcp` 在 forge 工具之外再挂上 `task_*` 等工作台工具。ACP 座位直接拉起这份 MCP；Claude / Copilot / Codex / OpenCode / Pi 的 CLI 座位经启动时写入的 PATH shim 读到同一份配置。座位若把 CLI 写成绝对路径、`claude.cmd`，或 vendor 仍是已知 CLI 但文件改了名，启动时会收成裸名并记下原来的二进制，再走同一份 shim。LocalQuark 仍由 gluon 执行 forge 工具；`wb-gluon` 给本进程一份 team 覆盖层，把 HTTP / HTTPS 座位的 base URL 转到内置代理，在已有工具面上补工作台工具。


## 7. 会话设计

### 7.1 工作区与会话

- 主聊天的工作区就是用户选中的本机目录；会话正文在 `<repo>/.hadron/field.jsonl` 或 `.hadron/sessions/<id>/field.jsonl`。
- 会话可按工作区归档 / 置顶。命令面板打开的是这些 Hadron 会话。
- 旧 `AgentWorkspace` / `AgentThread` 与 `agent_messages/` 只读保留。主聊天不再新建这些线程，也不再打开网页会话。子智能体改为 Hadron 会话。

### 7.2 Provider 与模型

主聊天的模型由 Hadron 座位决定，在设置的 Providers 页增删座位、改 transport 与 model。工作区 `.hadron/team.json` 只保留 roster 覆盖，座位定义在 `~/.hadron/team.json`。

`providers.json` 仍保留旧的 `ProviderKind`（`builtin`、`openai-chat-completions`、`openai-responses`、`anthropic-messages`），只留档。设置主路径不再展示这份编辑器，避免看起来像在给主聊天换模型。

- 主聊天座位不读 `providers.json`。`model_ref` 形如 `providerId/modelId` 只属于这份留档。`wb-agent` 的旧回合入口不再对外导出，只在 crate 测试里保留。
- 设置 → 常规里的 HTTP 代理只影响工作台自己发出的请求，不读取系统环境变量。`wb-gluon` 会为 LocalQuark 聊天单独走内置代理，用来补工作台工具。
- 密钥不出现在工具参数与会话快照中。

### 7.3 工具面

内置工作台工具覆盖：`task_*`、`project_*`、`tag_*`、`timer_*`、残留笔记只读 `note_list` / `note_get` / `note_search`、`search`、`notification_*`、`ui_open`、`settings_*`、`memory_*`、`plugin_list`、`mcp_list`、`host_tool_*`、`subagent*`、`list_agents` / `send_message` / `interrupt_agent`、`goal_*`、`schedule_*`、`session_*`。这些工具经 `hadron-forge-mcp` 交给 ACP 座位，以及 Claude / Copilot / Codex / OpenCode / Pi 的 CLI 座位（含绝对路径和按 vendor 识别的改名程序）。HTTP 与 HTTPS LocalQuark 都经 `wb-gluon` 代理拿到同一份工具。

工作区工具覆盖：`read` / `read_image` / `write` / `edit` / `apply_patch` / `str_replace_editor`、`glob` / `grep`、`bash` / `pwsh` / `shell` / `working_directory`、`terminal_*`、`job_*`、`web_search` / `web_fetch`、`todo_write`、`ask_user_question`、`skill_list` / `skill_load`、`present`、`office_to_pdf`、`load_workspace_dependencies`。

逐项与 DSH 的对照、差异与未接入项见 [`tools.md`](tools.md)；新增工具必须同时更新该文件。

### 7.4 权限与审批

主聊天权限跟 Hadron 座位走。旧回合的 `confirm` / `session_auto` / `readonly` 只留给兼容层。

| 模式 | 语义 |
| --- | --- |
| `Ask`（默认） | 只交谈。工作台写工具直接拦住 |
| `Write` | 放行 forge 与带 `hadron_forge_wb_` 前缀的工作台工具；普通命令仍拒绝 |
| `Auto` | 非破坏性操作自动放行；执行类操作仍确认 |
| `Bypass` | 本座位工具全部放行 |

工作台宿主工具（`task_*` 等）由 `hadron-forge-mcp` 和 LocalQuark 代理自己执行，不经过 Hadron 的 forge 审批卡。这两条入口按当前工作区模式拦截：`Ask` 只放行读工具，写工具要先把权限调到 `write` / `auto` / `bypass`。

ACP 座位只把名字以 `hadron_forge_` 开头的 MCP 工具当成 forge 调用，`Write` 档会放行这类调用、拒绝其它命令。因此 MCP 列出的宿主工具带 `hadron_forge_wb_` 前缀（例如 `hadron_forge_wb_task_create`）；调用时仍接受原来的 `task_create`。LocalQuark 继续用原来的名字。

### 7.5 扩展管理

| 组件 | 管理方式 | 存储 |
| --- | --- | --- |
| 个性化 | 写给会话的长期偏好 | `prefs.json` |
| 记忆 | 手动增删的短事实，可被 `/memory` 读写 | `prefs.json` |
| 子智能体 | 名称、描述、system prompt、工具子集 | `prefs.json` |
| 技能 | 本地目录扫描 + 插件内技能；可启停 | `prefs.json` 记录目录与禁用项 |
| 斜杠命令 | 内置命令 + 自定义命令 | 内置在 domain，自定义在 `prefs.json` |
| 钩子 | 任务完成 / 提醒触发 / 会话开始 | `prefs.json` |
| MCP 服务器 | 本地或 HTTP 端点，可启停 | `prefs.json` |
| 插件 | 选择本地插件目录，加载技能 / 命令 / 子智能体 / 钩子 / MCP | 目录内清单 + `prefs.json` 启用状态 |

### 7.6 输入与运行体验

- 图片附件按会话保存；支持多模态挂载，超出上限的旧图仍可 `read_image` 重读。
- 纯文本模型通道（如本机 OpenCode）在需要看图时回退到本地 PaddleOCR 识图。
- 语音输入：SenseVoiceSmall (INT8)、QwenCTC (Qwen3-ASR)；模型在数据目录 `models/<engine>`，打开「语音输入」开关后可选引擎、查看逐文件完整性校验并一键下载（大小 + SHA-256）。SenseVoice 经 `wb-asr` 子进程推理，QwenCTC 由进程内 `ort` 跑 Whisper 式 log-mel + CTC 贪心解码。按住 CapsLock 说话，释放后写回当前输入框，焦点不在可编辑区时走剪贴板粘贴。
- 输入历史、斜杠建议、上下文用量圆环、消息队列、终端面板与工作区 rail 都在会话视图内。

## 8. 定时任务

`TimedTask`：`title`、`command`、`schedule`、`enabled`、`lastRunAt`、`nextRunAt`。

- 预设：每小时、每天、工作日、每周、每月；自定义支持 `every + unit`（分 / 时 / 日 / 周 / 月 / 年）、执行时刻与结束日期。
- `schedule_*` Agent 工具与界面共用同一模型，接受 RRULE 子集（FREQ / INTERVAL / BYDAY / UNTIL）。
- 到期后：写系统通知 → 构建提示词 → 写入当前 Hadron 工作区的前台会话并唤醒守护进程 → 把该会话切到前台。
- 这与设置里的「工作区定时」（`.hadron/schedules`）不是同一套：前者是工作台待办节奏，后者是仓库作业。
- 没有可用 Hadron 工作区时只发通知，不另开旧的 wb-agent 线程。
- 应用关闭期间错过超过宽容期的触发会推进到下一次未来时点并记为跳过；面板仍提供「立即执行」和「跳过本次」。

## 9. 知识库

- 根目录：用户可添加多个本机文件夹，记录当前库、最近库与排序偏好（`prefs.json`）。
- 文件树：在当前目录新建 Markdown、重命名当前文件、移除库根、在资源管理器中显示；按名称过滤与排序。
- 编辑：三态对齐 winc 的 Source / Split / Preview：分栏（左源码右预览）、仅源码、仅预览；工具栏三段切换 + `Ctrl+1/2/3` 直达、`Ctrl+E` 循环，选择写入 `prefs.json` 的 `kbMode`，下次启动沿用。
- 曾试过 winc 的「就地编辑」（Typora 式，光标所在块显示原文）：在 GPUI 上按它的排版模型重建了一版（顶层块切分 + 逐块渲染 + 活动块编辑器），实测后可用性不及分栏态（块间跳动需等待去抖重排，视觉连续性不如同屏双栏），已移除；`kbMode` 里的历史值 `fuse` / `edit` 会回落到分栏。若将来重拾，需先评估块级排版层。
- 预览与源码互相定位：切成仅预览时滚动对齐到光标所在块；预览里选中一段后按「定位源码」（`Ctrl+Shift+E`）回到源码对应行。
- 预览重渲染在后台线程完成，输入快于转换时只保留最新一版；切模式、勾选任务和标题定位复用最近一版预览，不再在界面线程重读嵌入笔记。同一篇文档记住预览滚动位置，切走再切回不回到顶部。
- 查找替换、快速打开（`Ctrl+P`）、命令面板按文件名 / 路径检索、Git 分支显示。
- 打开笔记与自动保存：读盘和写盘在后台完成，编辑器填值和切文件落盘仍走界面线程。编辑后 700ms 后台写盘，临时文件 + rename 原子替换；磁盘被外部改过时另存 `*.conflict-<时间戳>.md`，失败保留 dirty / error 状态。切文件、`Ctrl+S` 和退出前同步写完当前篇。

## 10. 外观与性能

- 主题：浅色 / 深色 / 跟随系统；只写 `prefs.json` 的 `themeMode`。旧 `theme.json` 只在还没有 prefs 时读一次，之后不再回写。
- 主题桥接 `wb_hadron::theme_config` 把 preset 展开成 `gpui_kit::ThemeConfig` 时，**颜色与 `highlight`（编辑器底色、行号、状态色、语法色）一起给**：`Theme::apply_config` 只在 `highlight` 存在时才替换 gpui-kit 默认的 Default Light 高亮主题，漏了它知识库源码、JSON 文本框这类 `Editor` 会在深色界面里继续用白底 + 浅色语法色（源码模式与渲染预览对不上）。
- 全局 `Theme` 只有一个写入方：宿主（`wb-app` 的外观页 / 标题栏齿轮）负责颜色、界面字体/字号与 active preset；chamber 在嵌入模式下只投影代码字体（`apply_theme_and_typography_for(.., false)`），也不再调 `theme::set_active_preset`，改由宿主每次应用主题时调 `wb_hadron::theme::sync_embedded_preset(name)` 让 chamber 的取色 helper（`bg_surface` / 语法色等）跟随同一个 preset。嵌入设置卡里不再展示 Color theme preset / Primary accent / 自定义主题引擎这三处颜色入口，避免两套 prefs 打架。
- 知识库预览的标题彩虹色与 callout 从全局 `Theme` 基色取：`theme_config` 经 serde `"base.*"` 键把 preset 点缀色注入基色（`ThemeConfigColors` 的基色字段私有，只能这么写），六级标题依次映射 primary/magenta/yellow/green/cyan/blue，callout 按语义取 info/success/warning/primary/danger。源码面板用界面字体 + 全局字号（Obsidian 同款），等宽字体只留给预览里的代码块。
- 系统字体经 Rust `font-kit` 扫描，应用于界面字体与内嵌网页默认字体；搜索支持中文名与文件名别名。
- Agent 消息与 Markdown 实时预览使用窗口化渲染；长列表按需渲染。
- 动画短、可关；`prefers-reduced-motion` 归零。
- 性能预算沿用：视图切换首帧 ≤ 100ms、命令面板 ≤ 80ms、完成 / 排期乐观更新 ≤ 50ms；以本地实测为准。

### 10.1 热路径优化（已落地）

- **任务派生数据**：`wb-domain` 一次扫描建 `child_index` / `child_counts_by_parent`；「今日」排序的位置比较改用哈希表索引，列表渲染复用预计算结果，避免在比较与逐行渲染里全量扫任务。
- **保存调度**：单后台写线程，仅保留最新快照，连续编辑合并为一次落盘；退出时同步写一次内存最新状态，规避后台快照与落盘之间的竞态。`prefs.json` 同样走单后台写线程，界面路径不再等 `prefs.lock`。
- **原子写入**：`wb-store` 用单次 rename 替换目标文件。`theme.json` 不再随每次保存重写。
- **后台唤醒**：托盘不可用时不启动轮询；知识库实时联动仅在知识库页面启用，空闲唤醒间隔 32ms → 400ms。
- **知识库搜索**：按代次取消过期扫描，`wb-host` 支持中途停止，连续输入不会叠加全库扫描；面板内搜索直接复用已缓存的文件列表，不再每次输入重走整库。
- **知识库预览**：不再在 `render()` 里同步重排；编辑后 150ms 去抖、后台线程转换、代次只让最新一版落地，滚动联动的大纲按内容哈希缓存。实机基线（release，1.5 万字长文档滚 5 秒）：25 格/秒 p50/p95 = 0.55/33.1ms，40 格/秒 p95 = 32.6ms，60 格/秒 p50/p95 = 0.59/16.6ms，三档 ≥300ms 重绘均为 0 次（p95 在 33ms 附近就是 32ms 联动节拍本身）。测量方法见 `scripts/baseline/`。
- **任务页派生数据**：`stats` / `child_counts` / `tags_by_task` 与 `data_revision` 绑定缓存，渲染只借用；标签不再逐行加锁。
- **任务页筛选结果**：`filtered_tasks()` 按（数据代次、导航、项目 / 标签、今天）缓存，行渲染直接借用 `&Task`，重绘不再克隆整页任务。
- **拖拽排序**：今日列表拖动根任务写 `today_order`，看板列内拖拽写 `boardOrder`；跨列不改状态，仍走「移入」，避免误拖改完成状态。
- **通知**：保留最近 500 条，标题栏只读 `unread_count()`，不再每帧克隆通知正文；已在 15 秒的 tick 中清掉关闭超 7 天 / 投递超 30 天的旧通知，面板可按类型筛选。
- **知识库检索**：停手 150ms 才开始扫，被取代的代次一次走盘都不做；文件正文进进程内缓存（按 `(len, mtime)` 校验，保存时主动失效），64 个以上文件并行扫（上限 3 线程），结果按文件列表顺序归并。列目录时顺手把 `(len, mtime)` 带进搜索入口（`KbFileStamp`），热路径不再逐文件 `metadata()`：2000 篇的热搜索从 85ms 降到 3ms。缓存上限 64MB / 10k 文件（原来 2048 文件，5000 篇的库会来回抖动、热搜索退化回全量读盘）；列表戳只在 2 秒内被无条件信任，超过窗口先 stat 一次校验，内容没变仍然不读盘。
- **保存**：单写线程 + 200ms 合并；会话正文独立文件并按版本号跳过重写，改动任务时不再克隆、序列化整份聊天记录。
- **Agent 台账**：`agent_events` / `timed_runs` 按线程 / 任务分桶 `VecDeque`，追加与裁剪都是 O(1)。
- **后台轮询**：`wb-hadron` 连续空转后轮询从 400ms 退到 2s / 5s，工作区与进程树扫描同步降频；窗口隐藏 / 最小化时扫描全停、轮询降到 2s；任何 field 变化或 push 立刻恢复。
- **定时页**：任务列表按 `data_revision` 缓存，排序只算下标（`timed_order_indices`）再借用缓存，不再每帧克隆整份任务；详情页已执行历史按（代次, 任务 id）缓存。
- **工作区切换 / 冷启动**：启动与切换工作区都只建一个默认会话 chamber——“active”会话的 field 就是工作区默认 field，它同时充当左栏/设置用的壳 chamber。启动先放数据目录空壳，再 `open_session("active")` 投影一次并收回壳；不再先对真实工作区 `prepare_embedded`、再在 `open_session` 里做第二遍。切工作区时默认会话的 field 投影放到后台，投影完成后再建 Chamber 并收成壳；若还要恢复指定会话，等默认会话入池后再打开。首次加入工作区时即使下标仍是 0，只要会话池是空的也会绑定默认会话。
- **文件树 / @ 补全**：chamber 构建不再同步跑 `git ls-files`（三条 git 子命令 + 每文件 `stat`，大仓库上是切换 / 开会话的卡顿源）；`file_tree_paths` / `completion_files` 先空，由后台 tick 的 `WorkspaceScan` 在 `background_executor` 填充，首帧约 400ms 后落地，扫描仍收录 gitignored 折叠项（供 `@` 提到 `target/`、`.hadron/` 这类整目录）。
- **会话切换 / 打开会话**：已打开的会话直接前置。尚未入池的会话把 `ensure_session_name` 与 `prepare_embedded_at` 放到后台，投影完成后再建 Chamber；启动绑定默认会话仍同步投影，保证首帧有壳。切工作区绑定默认会话也走后台投影。打开会话后的左栏列表刷新放到后台。切工作区时会话列表一律后台刷新，已读过的先用缓存。`open_session` 把守护进程探测/拉起放到后台线程（Windows 上创建 `wb-gluon` 进程有开销），点击/切换立即返回；订阅线程带退避重连（`rpc_client::run_subscriber`），守护进程稍后就绪即可收 push，退出时按 field 统一收尾。chamber 构建时把 `has_commits`（一次 git 子进程）与 plan 的 landed commits（每个哈希一次 `git merge-base`）也交给后台扫描：`git_ready` 首帧按 `.git` 是否存在初判（`git_ready_verified=false`，扫描后校正），`plan_landed_commits` 先空、约 400ms 后随 `scan.plan_landed_commits` 就位。自动更新检查改为每进程一次（`UPDATE_CHECKED`），不再每次建 chamber 都 spawn `git ls-remote`。
- **通知面板**：面板行按 `data_revision` 缓存，开着时每帧只克隆真正要显示的 20 行，筛选条直接读缓存。
- **项目与标签计数**：统计页才取项目列表；标签页页头用 `tag_count()` 计数，不再为取一个数字克隆整份标签。
- **多设备合并**：`wb-store::sync::merge_snapshot` 按 id + `updated_at` 合并，删除靠墓碑传播（`tombstones`，90 天 / 4000 条上限），用时与完成日志取大 / 并集，冲突保留本机并另存外部那份。启动合并 `workbench.peer.json`、设置页手动导出 / 合并；全程无网络与账号。
- **工作区列表**：`workspaces.json` 原子写（临时文件 + rename），解析失败改名 `workspaces.corrupt-<stamp>.json`。目录「此刻可达」是 `WorkspaceEntry::offline` 现算的状态，**不进配置**：移动硬盘 / 网络盘没挂上时启动一次，条目保留、左栏灰显「（路径不可用）」且拒绝激活，而不是被过滤后回写掉；启动路径也不再重写该文件（只在用户显式增删 / 切换时落盘；增删 / 切换的写盘在后台，退出前同步写完）。启动只同步探测活动工作区是否可达，其余工作区与点击切换时的探测放到后台。
- **计时器**：`checkpoint_timer` 用 `wb_domain::clamp_timer_elapsed` 收敛间隔——超过 45 秒说明进程被挂起过（合盖睡眠 / 休眠），只补一个 tick（15 秒），与启动恢复的 20 秒上限同口径。
- **会话名 / 投影缓存**：`read_session_name` 按 `(len, mtime)` 缓存（改名主动失效）；`prepare_embedded_at` 按「field `(len, mtime)` + team 文件戳」缓存最近两份 `ChamberView`。冷启动不再为同一默认 field 准备两份 Chamber。
- **`[[链接]]` 索引**：`wb_domain::WikilinkIndex` 在文件列表变化时建一次哈希表，列目录后的建表和未筛选文件树都放到后台，编辑按键与反向链接扫描都走它；胜负规则与 `resolve_wikilink` 一致（完整相对路径 > 裸文件名、同级取先）。2000 篇 × 30 链接：线性 26.3ms → 建索引 1.88ms + 查询 1.89ms（`bench_wikilink_index_2000_files`，dev）。
- **标签页计数**：`TasksPane::tag_count_cache` 按 `data_revision` 缓存 `(Tag, 计数)`，不再每帧为每个标签遍历 `task_tags`。
- **文件上限**：知识库文件树 / 链接解析 / 反向链接 `KB_FILE_LIMIT = 10_000`，命令面板文件列表 2000；命令面板的正文搜索仍是 400 篇冷扫描，待索引化。
- **定时任务错过**：tick 先把超过 90 秒宽容期的任务推进到下一次未来时点并记 `Skipped`（通知里写下次时间），不再停在「已错过」等用户手动点。
- **列表虚拟化**：任务列表 / 计划页、知识库文件树、右栏文件树都换成 gpui 虚拟列表（`gpui_kit::ListState` + `gpui_kit::list`），只构造视口内的行。行模型先摊平成数据再渲染：任务页的「某一天」组头也是一行（两种列表共用一个 `ListState`，`Task` 装箱）；知识库树按 `tree_sig + 展开集合 + 是否筛选` 缓存 `KbTreeRow`；右栏文件树每帧摊平 `FileTreeRow`（含 git 状态），行数用 `Cell` 记录（`terminal_pane` 是 `&self`）。`ListState.reset` 只在行数变化时调用。
- **选中行定位**：任务列表与知识库树在选中变化（命令面板 / 通知跳转）时 `scroll_to_reveal_item`，下一帧再按测量后的行高修正一次；知识库打开文件时会把父目录链补进展开集合，否则树里没有这一行。
- **命令面板正文搜索**：复用列目录结果（entries + `(len, mtime)` 戳）走 `search_kb_indexed_cancellable`，不再每次按键重扫目录；搜索代次用 `Arc<AtomicU64>`，被取代的扫描在下一个文件前退出，根目录变了才回落到 `search_kb_content_cancellable`。2000 篇基准：扫盘 30ms（且只覆盖前 400 篇）→ 索引 3.0ms。
- **旧模型回合**：`wb-agent` 的回合循环与 `providers.json` 只留在测试里，主路径不再导出 `run_model_turn`。定时投递只写 Hadron field 并唤醒守护进程。
- **磁盘合并**：tick 在后台合并磁盘快照、吸收跑表并导出；合并失败会写进保存状态，标题栏显示失败原因，并且不会用内存旧副本盖盘。
- **右栏文件树缓存**：`sys::FileTreeCache` 按（paths 置脏、过滤词、忽略开关）缓存树的构建结果与 `repo_root`，扫描完成 / 增删文件 / 过滤词变化才重建；文件树页可见时的每帧只剩摊平（chamber 渲染分支是 `&self`，缓存用 `RefCell`）。
- **任务行内容指纹**：`TaskRowsCache.signature`（行 id / updated_at / 勾选 / 缩进 / 组头的指纹）；`sync_list_len` 行数不变但指纹变了时改走 `remeasure_items(0..len)`——只把区间标回未测、保留滚动锚，改标题 / 勾选 / 换视图长度巧合相同时行高不再沿用旧测量。
- **归档会话读书不污染缓存**：`wb-hadron` 的启动 / `/clear` / `/resume` 归档加载走专属线程 `wb-archive-load`，且用 `model::read_events_uncached`（`io::read_new`）读归档 field，不走上游带进程级缓存的 `io::read_events`；启动时不再同步读全部归档，先空缓存后台填。左栏「会话名」走 `session::scan_last_session_name` 逐行扫，同样不碰上游缓存。
- **prefs 多设备合并**：数据目录里出现 `prefs.peer.json` 时启动逐字段合并进当前偏好设置（Value 层三路：对方改过的字段才参与，本机还是默认值就取对方，冲突保本机并把对方整份另存 `prefs.peer-conflict-<stamp>.json`），源文件改名 `prefs-peer-applied-<stamp>.json` 留档，摘要进通知中心。已知限制：对方改回默认值的字段不覆盖本机；数组两边都改过时保本机。
- **会话正文分片**：正文按会话存 `agent_messages/<thread>.json`（线程 id percent-encode 成安全文件名）；保存时仓库带出 `dirty_message_threads`，只重写（或删除）这些分片，整份重写只发生在旧单文件迁移、合并脏数据与写盘失败重试时。旧 `agent_messages.json` 加载时合并、保存时迁移并把旧文件改名 `agent_messages.migrated-<stamp>.json` 留档；每日备份 `agent_messages.bak.<day>.json` 仍是合并格式（单分片损坏按线程从备份恢复），手工备份 / 恢复 / 迁移目录都包含分片目录。设置 → 数据提供「清理 30 天前的会话正文」（保留最近上下文，清前数据在每日备份里）。
- **会话池上限**：`open_sessions` 上限 6；打开新会话前淘汰最久未用的非前台会话（`evict_lru_session` → `close_open_session`，只关界面并停守护进程，磁盘上的 field 保留，再点开可恢复）。左栏菜单也可手动关闭已打开的并行会话，效果相同。
- **知识库外部变化**：切到知识库页与 15 秒 tick 时后台重扫文件列表并重建双链索引（2 秒节流）；外部编辑器 / 网盘新建、删除、改名后，文件树、`[[链接]]` 索引、反向链接与搜索在 1–2 秒内跟上；内容与戳完全一致时不 bump `listing_rev`、不重建索引。

实测基准与改动清单见 [`开发报告.md`](../开发报告.md) 第 11 节。

## 11. 已落地与未落地

已落地：任务全主路径、看板与统计、看板列内与今日列表拖拽排序、计划时间线、计划日历 15 列与跳过周末、按小时时间表、重复、计时、提醒与通知中心、定时任务、标签导航与按标签筛选、知识库本机目录与三态编辑、`[[双向链接]]` 与反向链接、知识库正文扫描检索（侧栏 / 命令面板）、Hadron 会话与工作区、Providers 座位、工具面、权限审批、技能 / 记忆 / 钩子 / 命令 / 子智能体 / 插件 / MCP、终端与后台任务、图片附件与内置 OCR ONNX、语音 PTT 与 `wb-asr` SenseVoice、系统字体、浅色/深色/跟随系统主题、系统 Toast、系统托盘（关闭最小化 / 托盘退出）、一键备份核心 JSON（带 sha256 清单）、从备份校验恢复、数据目录迁移（重定向 / `WB_DATA_DIR`）。

未落地：SQLite FTS5 索引（实测触发线见 10.1 与性能文档 4.0.7：release 冷搜 2000 篇 0.42s、5000 篇 0.70s、10000 篇 2.05s，个人库常态不在其上）、嵌入检索、SQLite 生产库、Windows ACL 沙箱、PTC `run_code`、workflow / ralph / Cordis、多设备同步的定时 / 自动合并（现在是启动合并 + 设置页手动导出与合并，协议见 `docs/sync.md`）、插件远程市场。

## 12. 风险与约束

| 风险 | 处理 |
| --- | --- |
| 今日被做成标签或状态 | 领域层禁止 `TODAY` 标签；今日只看计划字段 |
| 计划日与时刻同时有值 | 写入时互斥；读取时时刻优先 |
| 提醒依赖应用进程 | 当前接受该边界；文档与验收不承诺退出后提醒 |
| 快照文件损坏 | 坏文件改名留档 + 从滚动备份恢复；手工备份带 sha256 清单，恢复前校验 |
| 密钥进入快照 / 日志 | 旧供应商密钥单独存 `credentials.json`，按请求附加；主聊天座位密钥走 Hadron 配置 |
| Agent 绕过领域不变量 | 工具只调领域函数与仓储方法，不直接改快照 |
| 工作区工具越界 | 路径 jail 在工作区 `rootPath`；shell / job 进程树硬杀 |
| 语音 / OCR 模型体积大 | 按需下载、显示进度、可取消；资源与运行时不随安装包膨胀 |
| 本地免费通道依赖第三方网关 | 失败时明确报错，不回退静默扣费 |
| 范围滑向云同步 / 多人协作 | 以本文第 1、2 节边界为准 |

## 13. 参考

- 任务模型与「今日」规则：Super Productivity（计划日 / 时刻互斥、收件箱、项目桶、工时按日）。
- Agent 宿主 / 工具 / 插件形态：ZCode（思想对齐，协议与实现自研）。
- 工具面细节：DeepSeek Harness `dsh-tool-*`，逐项见 [`tools.md`](tools.md)。
- 本地优先：Ink & Switch, *Local-first software*；本应用进一步收紧为「无云端业务库」。
- 桌面壳：Rust + GPUI + gpui-kit；主聊天：Hadron；本地推理：ONNX Runtime（OCR）与 `wb-asr` SenseVoice。

内容由AI生成

---
AIGC:
  Label: "1"
  ContentProducer: 001191340100MA8QP9WJ5400000
  ProduceID: e95c7b28-3bce-4272-a52a-ac93343d88da:b2a66d78-937a-4e00-a137-84044341f4ef
  ReservedCode1: ""
  ContentPropagator: 001191340100MA8QP9WJ5400000
  PropagateID: e95c7b28-3bce-4272-a52a-ac93343d88da:b2a66d78-937a-4e00-a137-84044341f4ef
  ReservedCode2: ""
---
