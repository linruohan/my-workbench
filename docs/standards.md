# 代码规范

## 1. 语言与类型

- Rust，工作区 `edition` 与 `rust-version` 以根 `Cargo.toml` 为准；`wb-app` 使用 nightly 语法，见 `rust-toolchain.toml`。
- 共享类型放 `wb-domain`；界面状态就近定义，不导出无用类型。
- 用枚举表达互斥状态；外部数据（模型响应、文件内容、快照 JSON）先校验再使用。
- 异步与后台任务显式处理失败，不吞 `Result`；面向用户的错误转成中文可读文案。

## 2. 领域与架构

- `wb-domain` 必须纯：不引 GPUI / 文件系统 / 网络，不取系统时间（`now` 由调用方传入）。墙钟用 `wb_store::now_ms`。
- 所有不变量先落领域函数，再落 UI：计划日与时刻互斥、截止同理、今日、逾期、重复推进、提醒窗口、定时下次运行、工具权限门、知识库扩展白名单。
- 界面不直接改快照；通过仓储方法或领域函数。跨线程写快照只走 `wb_store::update_store()`。
- 原生能力只做 IO 与进程 / 窗口管理，不写业务规则。
- 依赖方向：`wb-app → wb-hadron / wb-agent / wb-store / wb-host / wb-domain / wb-paths`；`wb-agent → domain / store / host`；`wb-store → domain / paths`；`wb-host → domain / paths`；`wb-domain` 不反向依赖。宿主不依赖仓储。
- 主聊天会话流由 Hadron（`.hadron/field.jsonl`）拥有。`wb-agent` 只做工作台工具适配；旧回合循环与 `providers.json` 只在测试里编译，旧 `agentThreads` / `agent_messages` 只读。快照里的应用内笔记只读留档，主工具面不提供写入。
- SQLite 仓储未接入生产路径，新增生产功能不得依赖它。`portable-pty`、`chrono`、`tokio` 走工作区依赖，宿主终端和 Hadron 终端共用同一份 PTY。

## 3. 文件与模块

- 单文件聚焦单一职责。界面模块明显膨胀时按「视图 / 面板 / 纯逻辑」拆到同名目录，减少功能耦合。
- 一个目录一个特性：`app/`、`views/tasks/`、`views/knowledge/`、`views/knowledge/preview/`、`views/task_form/`、`views/timed/`、`views/model_settings/`、`views/settings/`、`command_palette/`。左栏导航 id 在 `app/nav.rs` 收成类型化动作；宿主浮层 Esc 只关最上一层。左栏同步在 `app/nav_ui.rs`，空态在 `app/empty.rs`，宿主浮层在 `app/overlays.rs`，宿主设置树在 `app/settings_shell.rs`。托盘、保存与导航切换在 `app/lifecycle.rs`，定时刷新与按住说话轮询在 `app/tick.rs`，chamber 回调注入在 `app/chamber.rs`；会话池在 `app/sessions/`，守护进程收尾在 `sessions/gluon.rs`，工作区切换在 `sessions/workspace.rs`，左栏导航与会话归档在 `sessions/nav.rs`，会话重命名在 `sessions/rename.rs`。工作区条目、列表读写与测试分别在 `app/workspace/entry.rs`、`persist.rs`、`tests.rs`。命令面板目录与正文搜索分别在 `command_palette/catalog.rs`、`search.rs`。常规、外观与通知设置页分别在 `settings/general.rs`、`appearance.rs`、`notify.rs`；设置面板构造与渲染分别在 `settings/pane.rs`、`mod.rs`，设置页组装与工具目录引导在 `settings/pages.rs`。语音页渲染在 `settings/voice_ui.rs`，引擎、语言与录音分组在 `settings/voice_groups.rs`，引擎卡片在 `settings/voice_engines.rs`，Agent 设置动作在 `settings/agent.rs`，Agent 设置页与组装分别在 `settings/agent_pages.rs`、`agent_assemble.rs`，MCP / 子智能体 / 钩子的字段解析与列表页分别在 `settings/ext_config.rs`、`ext_pages.rs`，技能页与列表行分别在 `settings/skills.rs`、`skill_rows.rs`。数据目录操作、数据页与关于页分别在 `settings/data.rs`、`data_page.rs`、`about.rs`。本机工具页、列表行、详情弹窗与状态文案分别在 `settings/tools_ui.rs`、`tools_rows.rs`、`tools_dialog.rs`、`tools_meta.rs`。应用状态的导航、启动载入与后台快照写入分别在 `state/nav.rs`、`state/load.rs`、`state/save.rs`。任务表单装载、保存、删除与复制分别在 `task_form/load.rs`、`actions.rs`。定时任务打开、执行与到期推进在 `timed/actions.rs`。知识库预览同步与滚动控件分别在 `knowledge/preview_sync.rs`、`preview_scroll.rs`，查找条与底栏分别在 `knowledge/find_bar.rs`、`status_bar.rs`，侧栏与正文分别在 `knowledge/sidebar.rs`、`knowledge/body.rs`，测试与基线在 `knowledge/tests/`、`knowledge/bench.rs`。定时任务文案、列表与详情分别在 `timed/chrome.rs`、`timed/list.rs`、`timed/detail.rs`，弹窗在 `timed/composer.rs`。任务表单控件与标签子任务分别在 `task_form/widgets.rs`、`task_form/tags.rs`。模型拉取、弹窗、详情与模型行分别在 `model_settings/fetch.rs`、`dialogs.rs`、`detail.rs`、`models.rs`，供应商选择与连接字段提交在 `model_settings/actions.rs`，模型弹窗渲染与校验写入分别在 `model_form/render.rs`、`save.rs`。任务页标题栏、看板、日历与统计分别在 `tasks/chrome.rs`、`tasks/board.rs`、`tasks/calendar.rs`、`tasks/stats.rs`，标签编辑在 `tasks/tags.rs`，标签列表在 `tasks/tag_list.rs`，项目弹窗与任务弹窗分别在 `tasks/dialogs.rs`、`tasks/task_dialog.rs`，列表筛选与提醒默认值在 `tasks/query.rs`，任务面板构造、动作与项目操作分别在 `tasks/pane.rs`、`pane_actions.rs`、`pane_project.rs`。知识库文件树的建树摊平、行渲染与面板同步分别在 `knowledge/tree.rs`、`tree_row.rs`、`tree_pane.rs`，测试按树与预览拆在 `knowledge/tests/`。知识库预览的 wiki 链接与标题定位分别在 `knowledge/preview/wiki/href.rs`、`heading.rs`。
- 工作台工具按族拆在 `wb-agent/src/execute/`，共用路径与解析在 `execute/helpers/`，任务解析、排期提醒与计时分别在 `helpers/tasks.rs`、`helpers/schedule.rs`、`helpers/timer.rs`，本机调用在 `helpers/host.rs`；其中工作区工具再按文件 / shell / 扩展拆在 `execute/workspace/`，文件工具再按编辑 / 媒体 / 搜索拆在 `execute/workspace/files/`；工具测试按族拆在 `execute/tests/`。旧回合循环拆在 `wb-agent/src/turn/`，回复解析、落盘、工具调用与审批分别在 `turn/reply.rs`、`turn/apply.rs`、`turn/tools.rs`、`turn/approval.rs`。斜杠命令目录、历史压缩、排队与内置回复分别在 `turn/slash/`。会话检索与记忆待办分别在 `execute/session/query.rs`、`execute/session/memory.rs`。任务工具按任务本身与项目 / 标签 / 计时拆在 `execute/tasks/items.rs`、`execute/tasks/catalog.rs`。
- 领域规则按工具目录拆在 `wb-domain/src/agent/`，权限门在 `agent/gate.rs`，宿主工具按族拆在 `agent/tools/host/`，工作区工具在 `agent/tools/workspace.rs`。任务重复、文案与筛选分别在 `wb-domain/src/task/repeat.rs`、`labels.rs`、`query.rs`；定时计划文案、下次运行与计划构造分别在 `wb-domain/src/timed/schedule/labels.rs`、`next.rs`、`make.rs`。任务与定时的测试分别在 `wb-domain/src/task/`、`wb-domain/src/timed/`。共享类型按任务 / 定时 / 通知拆在 `wb-domain/src/types/`，偏好按常规与语音拆在 `wb-domain/src/prefs/`。快速捕获的日期与时刻记号在 `wb-domain/src/quick_capture/tokens.rs`。
- 快照读写按加载 / 保存 / 会话分片 / 偏好 / 备份 / 对端合并拆在 `wb-store/src/persist/`，偏好再按对端合并与主题镜像拆在 `persist/prefs/`，会话分片再按读取与写入拆在 `persist/messages/`，备份再按恢复与迁移拆在 `persist/backup/`，测试按偏好 / 备份 / 分片 / 快照拆在 `persist/tests/`；仓储按任务 / 项目 / 标签 / 笔记通知 / 定时 / 旧会话 / 消息拆在 `wb-store/src/repository/`，快照分桶与墓碑裁剪在 `repository/snapshot.rs`，快照导出与导入在 `repository/snapshot_io.rs`，仓储测试按通知 / 快照 / 旧会话拆在 `repository/tests/`；多设备合并按墓碑与任务字段拆在 `wb-store/src/sync/`，测试按墓碑与字段合并拆在 `sync/tests/`。
- LocalQuark 代理按 HTTP 读写 / 聊天注入 / 响应解析拆在 `wb-app/src/local_quark_proxy/`。CLI shim 的安装与 PATH 在 `wb-app/src/cli_shim/`，绝对路径座位改写在 `cli_shim/adopt.rs`。shim 进程的真实启动、参数改写与 Pi 覆盖目录分别在 `wb-app/src/bin/wb-cli-shim/launch.rs`、`rewrite.rs`、`pi.rs`。
- 本机工具目录按清单 / 获取 / 探测 / 落盘 / 调用拦截拆在 `wb-host/src/tools/`，探测再按路径查找、命令执行、上下文与清单探测拆在 `tools/probe/`。模型 HTTP 按列表解析与流式回合拆在 `wb-host/src/model_http/`。MCP 客户端按 HTTP / stdio / 帧拆在 `wb-host/src/mcp/`。shell 按 PATH 查找与后台任务拆在 `wb-host/src/shell/`。技能目录按遍历与摘要拆在 `wb-host/src/catalog/`。知识库按 git / 搜索拆在 `wb-host/src/kb/`，正文缓存在 `kb/search/cache.rs`，搜索测试与基线在 `kb/search_tests.rs`、`kb/bench.rs`。按住说话按剪贴板与键盘钩子拆在 `wb-host/src/voice_ptt/`，录音采集与 WAV 写入分别在 `voice_record/capture.rs`、`wav.rs`。领域知识库按双链与正文查找拆在 `wb-domain/src/kb/`。OCR 按目录 / 内置引擎 / 命令行回退拆在 `wb-host/src/ocr/`。语音模型按目录 / 下载 / 转写拆在 `wb-host/src/speech/`，目录再按文件清单与就绪状态拆在 `speech/catalog/`，常驻识别进程按启动与协议拆在 `speech/asr_proc/`，文件哈希在 `speech/hash.rs`，Qwen CTC 前端按梅尔 / WAV / 引擎加载与解码拆在 `speech/qwenctc/`。交互终端按打开 / 读写 / 输出泵 / shell / 工作目录拆在 `wb-host/src/terminal/`。
- 纯逻辑（解析、排序、分组、格式化）优先放 `wb-domain` 或同目录辅助函数，面板只负责渲染与交互。
- 通用提示与目录选择放 `views/mod.rs`；只出现一次的组件不提前抽象。
- 数据目录解析集中在 `wb-paths`。快照、偏好与工作区列表的读写集中在 `wb-store` 与 `app/workspace/`。宿主用到的语音引擎、语言、录音设备和 HTTP 代理由调用方注入，宿主不读 `prefs.json`。

## 4. 命名与注释

- 变量 / 函数 / 类型英文；界面文案中文；文件名反映职责（`tasks/render.rs`、`timed_deliver.rs`）。
- 函数级注释用中文说明「做什么、边界、失败行为」；显而易见的赋值不注释。
- 复杂不变量在领域函数旁写「为什么」，不写「改了什么」。
- 注释跟随代码更新，过期注释直接删。

## 5. GPUI 与样式

- 面板是 GPUI `Entity`；渲染走 `Render`，交互走窗口事件与 `cx` 更新。
- 组件不直接拼数据目录路径；通过 `wb-store` / `AppState` / prefs 封装。
- 列表与长消息窗口化；动画短、可关。
- 颜色、间距、圆角只用主题令牌与 `style` 辅助，不在热路径硬编码一套平行色板。
- 交互必须有键盘路径与可见焦点；危险操作二次确认。
- 拖拽必须提供非拖拽替代路径（菜单 / 按钮）。

## 6. 数据与安全

- 主聊天座位在 `~/.hadron/team.json` 与工作区 `.hadron/team.json`。旧供应商密钥只存 `credentials.json`，不入快照、日志、URL、工具参数。
- 快照升级在仓储归一化处补默认值；旧 `workbench.json` 不得导致崩溃。
- 写入本机文件前校验路径归属（知识库根 / 工作区 `rootPath`）；不跟随用户输入任意绝对路径。
- Markdown 预览按不可信输入处理；外部网页内容不得直接注入主界面。
- 工作区工具的路径 jail、shell / job 进程树与 MCP 配置必须同步评估。

## 7. 测试

- 领域规则必须有单元测试：互斥字段、今日、逾期、重复、提醒、统计、定时、知识库路径、权限门。
- 仓储测试覆盖快照 round-trip 与旧数据归一化。
- 缺陷修复先写复现用例。
- 不把真实模型调用作为门禁；外部调用用假实现。`wb-hadron` 里依赖上游运行环境的测试不随 workspace 一起跑。

## 8. 性能

- 视图切换首帧 ≤ 100ms；命令面板 ≤ 80ms；完成 / 排期乐观更新 ≤ 50ms（本地实测）。
- 避免在渲染路径做全量排序 / 扫描；派生结果按 `data_revision` 或内容指纹缓存。
- 今日排序、子任务统计等派生数据先在 `wb-domain` 一次扫描建索引再复用；禁止在排序比较或逐行渲染中再扫全量任务。
- 保存走单后台写线程 + 最新快照合并；界面保存前的磁盘合并与快照导出也放到后台，退出前同步写一次内存最新状态，禁止每次变更各开线程。等文件锁、读盘和写盘期间不占界面状态锁。`prefs.json` 的读写同样放到后台，退出前同步写完。启动时只同步读取活动工作区的会话列表，其余工作区与 15 秒 tick 刷新都在后台读盘。知识库打开笔记与自动保存的读盘写盘放到后台；切文件、`Ctrl+S` 和退出前同步写完当前篇。设置页工具目录在后台任务结束后再读一次清单，也不占界面线程。打开或关闭设置时，`chamber.json` 与 team 文件也在后台读取，再套进已打开的会话投影。尚未入池的会话把 field 投影放到后台；启动绑定默认会话仍同步完成，切工作区绑定默认会话也走后台投影。打开会话后的左栏列表刷新也放到后台。切工作区时会话列表一律后台刷新，已读过的先用缓存。切工作区与关闭会话时，守护进程也在后台停止；若该会话又被打开，停完后再拉起。归档、删除、重命名先改左栏内存，写盘和列表回读放到后台。知识库切模式与标题定位复用后台预览结果。知识库列目录后的双链索引和未筛选文件树也在后台建好再套回面板。命令面板的知识库目录条目在后台组装。设置页的工作台技能目录在后台扫描，渲染只读缓存。切工作区与新增工作区时 `workspaces.json` 在后台写，退出前同步写完。知识库预览解析图片先查文件列表，列表就绪后不再探磁盘。筛选文件树在后台组装。新建笔记在后台落盘。新会话先在内存占住目录名，建目录放到后台。启动只同步探测活动工作区是否可达，其余工作区与切工作区时的路径探测放到后台。工具详情打开位置的 `is_file`、语音预热选引擎和测试麦克风枚举设备也不占界面线程。设置页数据目录状态在后台读取，渲染只读缓存；打开数据目录也不在界面线程解析路径。知识库反链扫描复用列目录时建好的双链索引。工作区定时表在短时间内复用上次探测结果，渲染路径不每帧 `metadata`。
- 后台轮询按功能可见性启用；可取消的高频任务（如知识库搜索）必须带代次取消，禁止旧任务叠加。
- 文件写入用单次 rename 原子替换。`theme.json` 只读导入，不再当镜像回写。`providers.json`、`credentials.json` 与 `chamber.json` 同样先写临时文件再替换。
- 大文件（知识库、Agent 输出）分块读取 / 虚拟化渲染；超长工具输出进入 `.hadron\spill\`。

## 9. 依赖与原生

- 新增依赖先说明用途、体积、许可与替代方案；能复用现有能力不新增包。
- `hadron-*` 与 `gpui-kit` 必须钉死同一 git rev；升级时连带重验 `wb-hadron`。
- 原生依赖同步 `Cargo.toml` 与打包资源，并在 `docs/packaging.md` 记录资源变化。
- 不把模型权重、运行日志、构建产物提交到仓库。

## 10. Git 与文档

- 提交聚焦一件事；信息写「为什么」，不写「改了哪些文件」。
- 能力、入口、快捷键、数据位置变化必须同步 `README.md` 与 `docs/design.md`。
- 工具变化同步 `docs/tools.md`；打包资源变化同步 `docs/packaging.md`；版本与验收同步 `docs/release.md`。
- 文档不承诺未落地能力；如需保留规划，明确标注「未落地」。
