//! 任务面板构造与输入订阅。

use super::*;

impl TasksPane {
    pub fn new(state: AppState, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let capture = cx.new(|cx| {
            InputState::new(window, cx).placeholder("快速捕获：今天 写报告 #项目 提前10分钟")
        });
        let project_title =
            cx.new(|cx| InputState::new(window, cx).placeholder("项目名称，回车保存"));
        let task_query = cx.new(|cx| InputState::new(window, cx).placeholder("搜索任务"));
        let tag_title = cx.new(|cx| InputState::new(window, cx).placeholder("标签名称，回车保存"));
        let task_form = cx.new(|cx| TaskForm::new(state.clone(), window, cx));
        let mut this = Self {
            state,
            capture: capture.clone(),
            project_title: project_title.clone(),
            project_title_id: None,
            task_query: task_query.clone(),
            tag_title: tag_title.clone(),
            task_form,
            task_dialog_open: false,
            project_dialog_open: false,
            project_dialog: None,
            mode: TasksMode::List,
            schedule_day_offset: 0,
            pending_delete_id: None,
            editing_tag_id: None,
            pending_delete_tag_id: None,
            task_cache_rev: u64::MAX,
            task_cache: Vec::new(),
            task_derived_rev: u64::MAX,
            task_stats_today: String::new(),
            task_stats: TaskStats::default(),
            child_counts: Rc::new(HashMap::new()),
            tags_by_task: Rc::new(HashMap::new()),
            tag_count_cache: None,
            rows_cache: None,
            list_state: gpui_kit::ListState::new(0, gpui_kit::ListAlignment::Top, px(320.)),
            list_len: 0,
            list_signature: 0,
            revealed_selection: None,
            drag_hover: None,
            _subs: Vec::new(),
        };
        this._subs.push(
            cx.subscribe_in(&capture, window, |this, input, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let text = input.read(cx).value().to_string();
                    if !text.trim().is_empty() {
                        this.submit_capture(&text, cx);
                        input.update(cx, |input, cx| {
                            input.set_value("", window, cx);
                        });
                    }
                }
            }),
        );
        this._subs.push(cx.subscribe_in(
            &project_title,
            window,
            |this, input, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let text = input.read(cx).value().to_string();
                    if this.project_dialog.is_some() {
                        if this.commit_project_dialog(&text, cx) {
                            window.close_dialog(cx);
                        }
                    } else {
                        this.rename_active_project(&text, cx);
                    }
                }
            },
        ));
        this._subs
            .push(cx.subscribe_in(&task_query, window, |_, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }));
        this._subs.push(
            cx.subscribe_in(&tag_title, window, |this, _, event, _, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.commit_tag_edit(cx);
                }
            }),
        );
        this
    }
}
