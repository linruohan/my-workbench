use super::*;

struct CachedScheduleRegistry {
    path: std::path::PathBuf,
    mtime_nanos: u128,
    checked_at: std::time::Instant,
    registry: hadron_lattice::ScheduleRegistry,
}

/// 设置页和工作区任务卡每帧都会问一次定时表。短时间内复用上次探测，
/// 避免渲染路径反复 `metadata`。
const SCHEDULE_STAT_TTL: std::time::Duration = std::time::Duration::from_millis(500);

thread_local! {
    static SCHEDULE_REGISTRY_CACHE: std::cell::RefCell<Option<CachedScheduleRegistry>> = const { std::cell::RefCell::new(None) };
}

fn settings_group_header(title: &'static str) -> gpui_kit::Div {
    div()
        .px_1()
        .pt_3()
        .pb_1()
        .text_xs()
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .text_color(theme::text_muted())
        .child(title)
}

pub(in crate::app) fn cached_schedule_registry(
    repo_root: &std::path::Path,
) -> hadron_lattice::ScheduleRegistry {
    SCHEDULE_REGISTRY_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(ref c) = *cache {
            if c.path == repo_root && c.checked_at.elapsed() < SCHEDULE_STAT_TTL {
                return c.registry.clone();
            }
        }
        let schedules_path = repo_root.join(".hadron/schedules.json");
        let mtime_nanos = std::fs::metadata(&schedules_path)
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        if let Some(ref mut c) = *cache {
            if c.path == repo_root && c.mtime_nanos == mtime_nanos {
                c.checked_at = std::time::Instant::now();
                return c.registry.clone();
            }
        }
        let reg = hadron_lattice::ScheduleRegistry::load(repo_root).unwrap_or_default();
        *cache = Some(CachedScheduleRegistry {
            path: repo_root.to_path_buf(),
            mtime_nanos,
            checked_at: std::time::Instant::now(),
            registry: reg.clone(),
        });
        reg
    })
}

pub(in crate::app) fn invalidate_schedule_registry_cache() {
    SCHEDULE_REGISTRY_CACHE.with(|cache| {
        *cache.borrow_mut() = None;
    });
}

impl super::Chamber {
    // `pub(crate)`, not `pub(super)`: called from `app::render::mod` (a sibling of
    // `settings`), the same reach it had when this fn lived directly in settings.rs.
    /// 设置卡片的全部内容（左侧导航 + 右侧编辑区）。
    ///
    /// 独立窗口时由 [`Chamber::settings_overlay`] 套上遮罩层展示；嵌入工作台时
    /// 由 [`Chamber::render_settings_surface`] 直接铺在「设置」导航页里。
    /// `show_close` 控制右上角关闭按钮：内嵌时没有可关闭的浮层，传 `false`。
    fn settings_card(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        show_close: bool,
        injected: InjectedWorkbenchSettings,
    ) -> gpui_kit::Div {
        let sidebar = self.settings_sidebar(cx);
        let panel = self.settings_panel(window, cx, show_close, injected);
        h_flex()
            .occlude()
            .w_full()
            .h_full()
            .rounded(INNER_RADIUS)
            .overflow_hidden()
            // Opaque: a focused settings modal shouldn't let the bright field bleed through
            // (it read as too transparent). `glass_card()` is ~95% alpha by design (see its
            // `test_translucency_invariants`), which is exactly the readable-through-it bug
            // this comment describes — `modal_surface()` is the token built for this: fully
            // opaque, matching the quark-info/About panels, and previously unwired.
            .bg(theme::modal_surface())
            .border_1()
            .border_color(theme::glass_highlight())
            .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, _| {}) // swallow inner clicks
            .child(sidebar)
            .child(panel)
    }

    /// 独立窗口用的左侧导航树。工作台嵌入时由宿主自己画这棵树。
    fn settings_sidebar(&mut self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let target = self.settings_target.clone();

        // 一棵中文树：工作台 / 外观 / 模型座位 / 会话扩展 / 数据。
        let mut nav = v_flex().gap_0p5().child(settings_group_header("工作台"));
        nav = self.append_workbench_group(nav, "工作台", &target, cx);
        nav = nav
            .child(settings_group_header("外观"))
            .child(self.settings_nav_row(SettingsTarget::Appearance, &target, cx))
            .child(settings_group_header("模型座位"))
            .child(self.settings_nav_row(SettingsTarget::Providers, &target, cx))
            .child(self.settings_nav_row(SettingsTarget::Human, &target, cx));

        let (active_quark_ids, catalogue_quark_ids) =
            partition_and_sort_settings_roster(&self.view.roster, |id| {
                self.resolve_identity(id).name
            });

        if !active_quark_ids.is_empty() {
            nav = nav.child(
                h_flex()
                    .px_1()
                    .pt_2()
                    .pb_0p5()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(theme::accent())
                            .child("启用"),
                    )
                    .child(
                        div()
                            .px_1p5()
                            .rounded_full()
                            .bg(theme::bg_surface_raised())
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child(format!("{}", active_quark_ids.len())),
                    ),
            );
            for qid in active_quark_ids {
                nav = nav.child(self.settings_nav_row(SettingsTarget::Quark(qid), &target, cx));
            }
        }

        if !catalogue_quark_ids.is_empty() {
            nav = nav.child(
                h_flex()
                    .px_1()
                    .pt_2()
                    .pb_0p5()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(theme::text_muted())
                            .child("目录"),
                    )
                    .child(
                        div()
                            .px_1p5()
                            .rounded_full()
                            .bg(theme::bg_surface_raised())
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child(format!("{}", catalogue_quark_ids.len())),
                    ),
            );
            for qid in catalogue_quark_ids {
                nav = nav.child(self.settings_nav_row(SettingsTarget::Quark(qid), &target, cx));
            }
        }

        // "+ Add Quark" quick action at the bottom of sidebar roster list
        nav = nav.child(
            h_flex()
                .id("settings-add-quark-btn")
                .items_center()
                .gap_2()
                .w_full()
                .px_2()
                .py_1p5()
                .mt_2()
                .rounded_md()
                .border_1()
                .border_color(theme::border())
                .bg(theme::bg_base())
                .hover(|s| s.bg(theme::bg_surface_raised()))
                .cursor_pointer()
                .child(
                    Icon::new(IconName::Plus)
                        .small()
                        .text_color(theme::accent()),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .text_color(theme::accent())
                        .child("添加座位"),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.select_settings_target(SettingsTarget::Providers, window, cx)
                })),
        );
        nav = nav
            .child(settings_group_header("会话扩展"))
            .child(self.settings_nav_row(SettingsTarget::Execution, &target, cx))
            .child(self.settings_nav_row(SettingsTarget::Environment, &target, cx))
            .child(self.settings_nav_row(SettingsTarget::Skills, &target, cx))
            .child(self.settings_nav_row(SettingsTarget::Schedules, &target, cx));
        nav = self.append_workbench_group(nav, "会话扩展", &target, cx);
        nav = nav.child(settings_group_header("数据"));
        nav = self.append_workbench_group(nav, "数据", &target, cx);

        // Left sidebar: a recessed, scrollable nav column of identities.
        v_flex()
            .flex_none()
            .w(px(220.0))
            .h_full()
            .p_3()
            .gap_2()
            .bg(theme::bg_base())
            .border_r(px(1.0))
            .border_color(theme::border())
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .px_1()
                    .pb_2()
                    .border_b_1()
                    .border_color(theme::border())
                    .child(
                        Icon::new(IconName::Settings)
                            .small()
                            .text_color(theme::accent()),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui_kit::FontWeight::BOLD)
                            .text_color(theme::text())
                            .child("设置"),
                    ),
            )
            .child(
                div()
                    .id("settings-nav-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(nav),
            )
    }

    /// 设置右侧编辑区：标题、当前页字段与页脚。
    fn settings_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        show_close: bool,
        mut injected: InjectedWorkbenchSettings,
    ) -> gpui_kit::Div {
        let target = self.settings_target.clone();

        // Live preview: the target resolved, but with the in-progress name/image
        // from the inputs so it tracks typing.
        let live_name = self.settings_name.read(cx).value().to_string();
        let live_path = self.settings_path.read(cx).value().trim().to_string();
        let mut preview = self.resolve_identity(target.key());
        if !live_name.trim().is_empty() {
            preview.name = live_name;
        }
        preview.image = (!live_path.is_empty()).then_some(live_path);

        // Color swatches; the stored color (if any) gets a bright ring.
        let selected = self.settings_color();
        let mut swatches = h_flex().gap_1().items_center().justify_end();
        for hex in IDENTITY_SWATCHES {
            let is_sel = selected.as_deref() == Some(format!("#{hex:06x}").as_str());
            swatches = swatches.child(
                div()
                    .id(SharedString::from(format!("swatch-{hex:06x}")))
                    .size(px(16.0))
                    .rounded_full()
                    .bg(rgb(hex))
                    .border_2()
                    .border_color(if is_sel {
                        theme::text()
                    } else {
                        theme::border()
                    })
                    .hover(|s| s.border_color(theme::text_secondary()))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_settings_color(hex, cx))),
            );
        }
        // A full picker for any colour beyond the presets; its Change event writes the
        // identity's colour (subscribed in `new`). Not value-synced to the target on
        // switch — the swatch ring already shows the current selection, and syncing would
        // re-emit Change and write the colour back on every target change.
        swatches = swatches.child(ColorPicker::new(&self.color_picker).label("自定义"));

        // Right panel: header (who + close), the scrollable editor fields, and a
        // pinned footer (Reset / Done).
        let header = h_flex()
            .flex_none()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_color(theme::text_secondary())
                    .child(match target {
                        SettingsTarget::General => "常规".to_string(),
                        SettingsTarget::Appearance => "外观".to_string(),
                        SettingsTarget::Execution => "执行".to_string(),
                        SettingsTarget::Environment => "环境".to_string(),
                        SettingsTarget::Providers => "模型座位".to_string(),
                        SettingsTarget::Skills => "座位技能".to_string(),
                        SettingsTarget::Schedules => "工作区定时".to_string(),
                        // 工作台页签直接用当前选中的页签名做标题。
                        SettingsTarget::Workbench => self
                            .workbench_tabs
                            .iter()
                            .find(|(id, _, _)| Some(id.as_str()) == self.workbench_tab.as_deref())
                            .map(|(_, label, _)| label.clone())
                            .unwrap_or_else(|| "工作台设置".to_string()),
                        _ => format!("正在编辑 {}", preview.name),
                    }),
            )
            .children(show_close.then(|| {
                div()
                    .id("settings-close")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.0))
                    .rounded_full()
                    .text_color(theme::text_secondary())
                    .hover(|s| s.bg(theme::bg_surface_raised()).text_color(theme::text()))
                    .child(Icon::new(IconName::WindowClose).small())
                    .on_click(cx.listener(|this, _, window, cx| this.close_settings(window, cx)))
            }));

        let fields = match target {
            SettingsTarget::General => self.general_settings_view(window, cx).into_any_element(),
            SettingsTarget::Appearance => {
                // 工作台的「外观」合并进 hadron 外观页尾部。
                let mut view = v_flex()
                    .w_full()
                    .gap_4()
                    .child(self.appearance_settings_view(window, cx));
                if let Some(extra) = injected.take_merged("appearance") {
                    view = view.child(extra);
                }
                view.into_any_element()
            }
            SettingsTarget::Execution => {
                self.execution_settings_view(window, cx).into_any_element()
            }
            SettingsTarget::Environment => self
                .environment_settings_view(window, cx)
                .into_any_element(),
            SettingsTarget::Providers => {
                // 主聊天只认本页座位；旧 providers.json 编辑器不再挂进这条路径。
                let mut view = v_flex().w_full().gap_4().child(
                    div()
                        .w_full()
                        .h(px(560.))
                        .child(self.providers_view(window, cx)),
                );
                if let Some(extra) = injected.take_merged("providers") {
                    view = view.child(extra);
                }
                view.into_any_element()
            }
            SettingsTarget::Skills => {
                // 工作台的「技能」合并进 hadron 技能页尾部。
                let mut view = v_flex()
                    .w_full()
                    .gap_4()
                    .child(self.skills_settings_view(window, cx));
                if let Some(extra) = injected.take_merged("skills") {
                    view = view.child(extra);
                }
                view.into_any_element()
            }
            SettingsTarget::Schedules => {
                self.schedules_settings_view(window, cx).into_any_element()
            }
            // 工作台设置：内容由宿主（wb-app）渲染好后注入。
            SettingsTarget::Workbench => injected.page.take().unwrap_or_else(|| {
                div()
                    .p_4()
                    .text_color(theme::text_muted())
                    .child("工作台设置暂不可用")
                    .into_any_element()
            }),
            _ => {
                let is_quark = matches!(target, SettingsTarget::Quark(_));
                let acp_quark =
                    matches!(&target, SettingsTarget::Quark(id) if self.is_acp_quark(id));
                let http_quark =
                    matches!(&target, SettingsTarget::Quark(id) if self.is_http_quark(id));

                // 0. Hero Banner Header Card
                let hero_pills = {
                    let mut pills = h_flex().gap_2().items_center().flex_wrap();
                    match &target {
                        SettingsTarget::Human => {
                            pills = pills.child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_md()
                                    .bg(theme::bg_surface_raised())
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(theme::text_secondary())
                                    .child("用户"),
                            );
                        }
                        SettingsTarget::Quark(id) => {
                            if let Some(r) = self.view.roster.iter().find(|r| &r.id == id) {
                                let transport_str = match r.transport {
                                    hadron_lattice::Transport::Acp => "ACP 座位",
                                    hadron_lattice::Transport::Http => "HTTP 提供方",
                                    hadron_lattice::Transport::Cli => "CLI 子进程",
                                    hadron_lattice::Transport::Sdk => "SDK 座位",
                                };
                                pills = pills.child(
                                    div()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_md()
                                        .bg(theme::bg_surface_raised())
                                        .text_xs()
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .text_color(theme::text_secondary())
                                        .child(transport_str),
                                );

                                let current_model =
                                    self.settings_model.read(cx).value().to_string();
                                let display_model = if current_model.trim().is_empty() {
                                    r.model.clone()
                                } else {
                                    current_model
                                };
                                if !display_model.trim().is_empty() {
                                    pills = pills.child(
                                        div()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_md()
                                            .bg(theme::bg_surface_raised())
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                                            .text_color(theme::text_secondary())
                                            .child(display_model),
                                    );
                                }

                                let mode_str = if r.mode_is_override {
                                    format!("{:?}", r.mode)
                                } else {
                                    "默认".to_string()
                                };
                                pills = pills.child(
                                    div()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_md()
                                        .bg(theme::bg_surface_raised())
                                        .text_xs()
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .text_color(theme::accent())
                                        .child(format!("模式：{mode_str}")),
                                );
                            }
                        }
                        _ => {}
                    }
                    pills
                };

                let hero_card = v_flex()
                    .w_full()
                    .p_4()
                    .gap_3()
                    .rounded_lg()
                    .bg(theme::bg_surface())
                    .border_1()
                    .border_color(theme::border())
                    .child(div().w_full().h(px(3.0)).bg(preview.color).rounded_t_lg())
                    .child(
                        h_flex()
                            .w_full()
                            .gap_4()
                            .items_center()
                            .child(identity_avatar(&preview, 56.0))
                            .child(
                                v_flex()
                                    .gap_1()
                                    .flex_1()
                                    .child(
                                        div()
                                            .text_lg()
                                            .font_weight(gpui_kit::FontWeight::BOLD)
                                            .text_color(theme::text())
                                            .child(preview.name),
                                    )
                                    .child(hero_pills),
                            ),
                    );

                // 1. Profile & Visual Identity Card
                let name_error = self.settings_name_error.clone();
                let profile_card = settings_card_section(
                    "资料与外观",
                    Some(IconName::Info),
                    v_flex()
                        .gap_3()
                        .child(settings_field(
                            "显示名称",
                            Some("出现在聊天和名册里。"),
                            v_flex()
                                .w_full()
                                .gap_1()
                                .child(Input::new(&self.settings_name).w_full())
                                .when_some(name_error, |v, err| {
                                    v.child(div().text_xs().text_color(theme::error()).child(err))
                                })
                                .into_any_element(),
                        ))
                        .child(settings_field(
                            "强调色",
                            Some("身份徽章和顶部横幅用的强调色。"),
                            swatches.into_any_element(),
                        ))
                        .child(settings_field(
                            "头像",
                            Some("名册和聊天里显示的自定义头像。"),
                            h_flex()
                                .gap_2()
                                .items_center()
                                .w_full()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(140.0))
                                        .child(Input::new(&self.settings_path).w_full()),
                                )
                                .child(text_button("settings-browse-img", "浏览").on_click(
                                    cx.listener(|this, _, _, cx| this.pick_avatar_image(cx)),
                                ))
                                .child(text_button("settings-clear-img", "清除").on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.clear_settings_image(window, cx)
                                    }),
                                ))
                                .into_any_element(),
                        )),
                );

                let mut view = v_flex().gap_4().child(hero_card).child(profile_card);

                if is_quark {
                    // 2. Model & Reasoning Card
                    let model_field = if acp_quark {
                        self.acp_model_select(window, cx)
                    } else if http_quark {
                        self.http_model_select(window, cx)
                    } else {
                        self.general_model_select(window, cx)
                    };

                    let supports_effort = !self.efforts_for_quark(target.key()).is_empty();
                    let effort_field = if supports_effort {
                        Some(if acp_quark {
                            self.acp_effort_select(window, cx)
                        } else {
                            self.general_effort_select(window, cx)
                        })
                    } else {
                        None
                    };

                    let model_card_content = v_flex()
                        .gap_3()
                        .child(settings_field(
                            "模型",
                            Some("本仓库覆盖；留空则沿用目录默认值。"),
                            model_field,
                        ))
                        .when_some(self.agy_bridge_status_row(cx), |v, row| v.child(row))
                        .when_some(effort_field, |v, field| {
                            v.child(settings_field(
                                "推理力度",
                                Some("每一轮投入的推理力度。"),
                                field,
                            ))
                        })
                        .when(self.settings_model_params_applies, |v| {
                            v.child(
                                v_flex()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_2()
                                            .cursor_pointer()
                                            .id("advanced-model-params-toggle")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.settings_advanced_expanded =
                                                    !this.settings_advanced_expanded;
                                                cx.notify();
                                            }))
                                            .child(
                                                Icon::new(if self.settings_advanced_expanded {
                                                    IconName::ChevronDown
                                                } else {
                                                    IconName::ChevronRight
                                                })
                                                .small()
                                                .text_color(theme::text_muted()),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                    .text_color(theme::text_secondary())
                                                    .child("高级模型参数"),
                                            ),
                                    )
                                    .when(self.settings_advanced_expanded, |v| {
                                        v.child(
                                            h_flex()
                                                .w_full()
                                                .gap_3()
                                                .pt_2()
                                                .child(
                                                    div().flex_1().child(settings_field_stacked(
                                                        "温度",
                                                        Input::new(&self.settings_temperature)
                                                            .w_full()
                                                            .into_any_element(),
                                                    )),
                                                )
                                                .child(
                                                    div().flex_1().child(settings_field_stacked(
                                                        "核采样",
                                                        Input::new(&self.settings_top_p)
                                                            .w_full()
                                                            .into_any_element(),
                                                    )),
                                                )
                                                .child(
                                                    div().flex_1().child(settings_field_stacked(
                                                        "最大令牌",
                                                        Input::new(&self.settings_max_tokens)
                                                            .w_full()
                                                            .into_any_element(),
                                                    )),
                                                ),
                                        )
                                    }),
                            )
                        });

                    view = view.child(settings_card_section(
                        "模型与推理",
                        Some(IconName::Cpu),
                        model_card_content,
                    ));

                    // 3. Governance & Security Card
                    let gov_card_content = v_flex()
                        .gap_3()
                        .child(settings_field(
                            "权限",
                            Some("从每次询问到完全自主的权限级别。"),
                            self.mode_select(target.key(), window, cx),
                        ))
                        .child(settings_field_stacked(
                            "技能",
                            v_flex()
                                .gap_1p5()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child("这个座位在蜂群里启用的技能。取消勾选即停用。"),
                                )
                                .child(self.skill_selector(cx))
                                .into_any_element(),
                        ))
                        .when(self.settings_secret_applies, |v| {
                            v.child(settings_field(
                                "API 密钥",
                                Some("存在系统钥匙串里，不会写入 team.json。"),
                                self.secret_field(cx),
                            ))
                        })
                        .child(settings_field(
                            "用量上限",
                            Some("限流前的令牌预算。留空表示不限制。"),
                            Input::new(&self.settings_energy_limit)
                                .w_full()
                                .into_any_element(),
                        ));

                    view = view.child(settings_card_section(
                        "权限与安全",
                        Some(IconName::Settings),
                        gov_card_content,
                    ));
                }

                view.into_any_element()
            }
        };

        // Settings auto-saves on every change (chip clicks commit immediately; free-text
        // fields commit on nav-away or on close via ✕/backdrop — see
        // `commit_settings_inputs`), so there is nothing left for a "Done" button to do
        // that closing the panel any other way doesn't already do.
        let footer = if matches!(
            target,
            SettingsTarget::General
                | SettingsTarget::Appearance
                | SettingsTarget::Execution
                | SettingsTarget::Environment
                | SettingsTarget::Providers
                | SettingsTarget::Skills
                | SettingsTarget::Schedules
                | SettingsTarget::Workbench
        ) {
            div().into_any_element()
        } else {
            let quark_id_opt = match &target {
                SettingsTarget::Quark(qid) => Some(qid.clone()),
                _ => None,
            };
            h_flex()
                .flex_none()
                .justify_end()
                .gap_3()
                .pt_1()
                .when_some(quark_id_opt, |this, qid| {
                    let dup_id = qid.clone();
                    this.child(
                        text_button(format!("settings-duplicate-{}", qid), "复制座位").on_click(
                            cx.listener(move |this, _, _window, cx| {
                                this.duplicate_quark(&dup_id, cx);
                            }),
                        ),
                    )
                    .child(
                        text_button(format!("settings-remove-{}", qid), "移除座位").on_click(
                            cx.listener(move |this, _, _window, cx| {
                                this.remove_quark(&qid, cx);
                            }),
                        ),
                    )
                })
                .child(text_button("settings-reset", "恢复默认").on_click(
                    cx.listener(|this, _, window, cx| this.reset_settings_target(window, cx)),
                ))
                .into_any_element()
        };
        v_flex()
            .flex_1()
            .h_full()
            .min_w_0()
            .p_4()
            .gap_4()
            .child(header)
            .child(
                div()
                    .id("settings-fields-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(fields),
            )
            .child(footer)
    }

    /// 独立窗口里的设置浮层：给设置卡片套上居中遮罩与最大尺寸。
    pub(crate) fn settings_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let card = self
            .settings_card(window, cx, true, InjectedWorkbenchSettings::default())
            .max_w(px(1080.0))
            .max_h(px(720.0));

        div()
            .id("settings-backdrop")
            .absolute()
            .inset_0()
            .p_8()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .bg(theme::scrim())
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_settings(window, cx)),
            )
            .child(card)
    }

    /// 嵌入宿主（工作台）设置浮层时的设置界面：铺满浮层卡片，不套遮罩。
    ///
    /// `injected` 携带宿主渲染好的工作台设置内容：独立页显示在对应条目下，
    /// 合并页附加在 hadron 的 Appearance / Skills 页尾部。
    pub fn render_settings_surface(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        injected: InjectedWorkbenchSettings,
    ) -> impl IntoElement {
        let mut surface = self.settings_card(window, cx, false, injected);
        surface.text_style().font_fallbacks = Some(crate::fonts::default_fallbacks());
        surface
    }

    /// 宿主自绘设置树时，只渲染 Hadron 右侧的座位 / 执行页。
    pub fn render_hadron_settings_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut panel =
            self.settings_panel(window, cx, false, InjectedWorkbenchSettings::default());
        panel.text_style().font_fallbacks = Some(crate::fonts::default_fallbacks());
        panel
    }

    /// 当前设置目标。座位用 `quark:<id>`，其余用内置页键。
    pub fn hadron_settings_target_key(&self) -> String {
        match &self.settings_target {
            SettingsTarget::Quark(id) => format!("quark:{id}"),
            other => other.key().to_string(),
        }
    }

    /// 当前选中的工作台设置页签 id。
    pub fn hadron_workbench_tab(&self) -> Option<String> {
        self.workbench_tab.clone()
    }

    /// 设置树里的座位名单：启用中的座位、目录里的座位，各为 `(id, 显示名)`。
    pub fn hadron_settings_roster(&self) -> (Vec<(String, String)>, Vec<(String, String)>) {
        let (active, catalogue) = partition_and_sort_settings_roster(&self.view.roster, |id| {
            self.resolve_identity(id).name
        });
        let named = |ids: Vec<String>| {
            ids.into_iter()
                .map(|id| {
                    let name = self.resolve_identity(&id).name;
                    (id, name)
                })
                .collect()
        };
        (named(active), named(catalogue))
    }

    /// 切到某个 Hadron 设置页。`key` 为内置页键或 `quark:<id>`。
    pub fn select_hadron_settings_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = match key {
            "appearance" => SettingsTarget::Appearance,
            "execution" => SettingsTarget::Execution,
            "environment" => SettingsTarget::Environment,
            "providers" => SettingsTarget::Providers,
            "skills" => SettingsTarget::Skills,
            "schedules" => SettingsTarget::Schedules,
            "human" => SettingsTarget::Human,
            "workbench" => SettingsTarget::Workbench,
            other => {
                let id = other.strip_prefix("quark:").unwrap_or(other);
                SettingsTarget::Quark(id.to_string())
            }
        };
        self.select_settings_target(target, window, cx);
    }

    /// 切到某个工作台设置页，并通知宿主切换页面内容。
    pub fn select_workbench_settings_tab(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_workbench_tab(id, window, cx);
    }

    /// One row in the Settings identity nav: avatar + name + optional status dot,
    /// highlighted when it's the identity currently being edited.
    pub(super) fn settings_nav_row(
        &self,
        who: SettingsTarget,
        current: &SettingsTarget,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let resolved = self.resolve_identity(who.key());
        let selected = &who == current;
        let id = SharedString::from(format!("settings-id-{}", who.key()));

        let (icon_or_avatar, status_dot) = match &who {
            SettingsTarget::General => (
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.0))
                    .text_color(theme::text_muted())
                    .child(Icon::new(IconName::Settings).small())
                    .into_any_element(),
                None,
            ),
            SettingsTarget::Appearance => (
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.0))
                    .text_color(theme::text_muted())
                    .child(Icon::new(IconName::Palette).small())
                    .into_any_element(),
                None,
            ),
            SettingsTarget::Execution => (
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.0))
                    .text_color(theme::text_muted())
                    .child(Icon::new(IconName::Cpu).small())
                    .into_any_element(),
                None,
            ),
            SettingsTarget::Environment => (
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.0))
                    .text_color(theme::text_muted())
                    .child(Icon::new(IconName::Settings).small())
                    .into_any_element(),
                None,
            ),
            SettingsTarget::Providers => (
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.0))
                    .text_color(theme::text_muted())
                    .child(Icon::new(IconName::Cpu).small())
                    .into_any_element(),
                None,
            ),
            SettingsTarget::Skills => (
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.0))
                    .text_color(theme::text_muted())
                    .child(Icon::new(IconName::Folder).small())
                    .into_any_element(),
                None,
            ),
            SettingsTarget::Schedules => (
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.0))
                    .text_color(theme::text_muted())
                    .child(Icon::new(IconName::CircleCheck).small())
                    .into_any_element(),
                None,
            ),
            SettingsTarget::Human => (identity_avatar(&resolved, 24.0).into_any_element(), None),
            SettingsTarget::Quark(qid) => {
                let dot = if let Some(r) = self.view.roster.iter().find(|r| &r.id == qid) {
                    let has_activity = self
                        .last_live_activities
                        .get(qid)
                        .and_then(|a| a.as_ref())
                        .is_some();
                    let effective_state =
                        effective_presence_state(r.state, r.adopted, r.enabled, has_activity);
                    Some(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .flex_shrink_0()
                            .child(
                                div()
                                    .px_1()
                                    .rounded_sm()
                                    .bg(theme::bg_surface())
                                    .text_size(px(10.0))
                                    .text_color(theme::text_muted())
                                    .child(r.transport.code()),
                            )
                            .child(self.render_halo_dot(effective_state, r.enabled))
                            .into_any_element(),
                    )
                } else {
                    None
                };
                (identity_avatar(&resolved, 24.0).into_any_element(), dot)
            }
            SettingsTarget::Workbench => (
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.0))
                    .text_color(theme::text_muted())
                    .child(Icon::new(IconName::Settings).small())
                    .into_any_element(),
                None,
            ),
        };

        h_flex()
            .id(id)
            .items_center()
            .justify_between()
            .w_full()
            .px_2()
            .py_1p5()
            .rounded_md()
            .border_1()
            .border_color(if selected {
                theme::glass_highlight()
            } else {
                gpui_kit::transparent_black()
            })
            .bg(if selected {
                theme::bg_surface_raised()
            } else {
                theme::bg_base()
            })
            .hover(|s| s.bg(theme::bg_surface()))
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .flex_1()
                    .min_w_0()
                    .child(icon_or_avatar)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .truncate()
                            .text_color(if selected {
                                theme::text()
                            } else {
                                theme::text_secondary()
                            })
                            .child(match &who {
                                SettingsTarget::General => "常规".to_string(),
                                SettingsTarget::Appearance => "外观".to_string(),
                                SettingsTarget::Execution => "执行".to_string(),
                                SettingsTarget::Environment => "环境".to_string(),
                                SettingsTarget::Providers => "座位".to_string(),
                                SettingsTarget::Skills => "座位技能".to_string(),
                                SettingsTarget::Schedules => "工作区定时".to_string(),
                                SettingsTarget::Workbench => "工作台".to_string(),
                                SettingsTarget::Human => "用户".to_string(),
                                _ => resolved.name.clone(),
                            }),
                    ),
            )
            .when_some(status_dot, |this, dot| this.child(dot))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select_settings_target(who.clone(), window, cx)
            }))
    }

    fn append_workbench_group(
        &self,
        mut nav: gpui_kit::Div,
        group: &str,
        _target: &SettingsTarget,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        for (id, label, tab_group) in &self.workbench_tabs {
            if tab_group != group {
                continue;
            }
            let selected = matches!(self.settings_target, SettingsTarget::Workbench)
                && self.workbench_tab.as_deref() == Some(id.as_str());
            nav = nav.child(self.workbench_nav_row(id.clone(), label.clone(), selected, cx));
        }
        nav
    }

    /// 工作台分组里的一行：图标 + 标签，点击切换到对应的工作台设置页。
    fn workbench_nav_row(
        &self,
        id: String,
        label: String,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let nav_id = SharedString::from(format!("settings-workbench-{id}"));
        h_flex()
            .id(nav_id)
            .items_center()
            .justify_between()
            .w_full()
            .px_2()
            .py_1p5()
            .rounded_md()
            .border_1()
            .border_color(if selected {
                theme::glass_highlight()
            } else {
                gpui_kit::transparent_black()
            })
            .bg(if selected {
                theme::bg_surface_raised()
            } else {
                theme::bg_base()
            })
            .hover(|s| s.bg(theme::bg_surface()))
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(24.0))
                            .text_color(theme::text_muted())
                            .child(Icon::new(IconName::Settings).small()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .truncate()
                            .text_color(if selected {
                                theme::text()
                            } else {
                                theme::text_secondary()
                            })
                            .child(label),
                    ),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select_workbench_tab(id.clone(), window, cx);
            }))
    }

    /// 选中某个工作台设置页：先通知宿主切换页面，再把设置目标指到 Workbench。
    pub(super) fn select_workbench_tab(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handler) = self.workbench_select.as_ref() {
            handler(&id, cx);
        }
        self.workbench_tab = Some(id);
        self.select_settings_target(SettingsTarget::Workbench, window, cx);
    }

    /// Dedicated Skills management view: standard swarm procedures, global & repo skills (with Edit & Delete), and skill creation.
    pub(super) fn skills_settings_view(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let skills = self.loaded_skills();

        let skills_scope = div().text_xs().text_color(theme::text_muted()).child(
            "这里是座位与仓库技能。工作台自己的技能目录在设置树的「工作台技能」页，两套开关互不影响。",
        );

        // 1. Standard Skills Accordion Card
        let builtins = hadron_gluon::skills::builtins();
        let builtins_count = builtins.len();

        let standard_section = v_flex()
            .w_full()
            .p_4()
            .gap_3()
            .rounded_lg()
            .bg(theme::bg_surface())
            .border_1()
            .border_color(theme::border())
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .id("standard-skills-accordion-toggle")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings_standard_skills_expanded =
                            !this.settings_standard_skills_expanded;
                        cx.notify();
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Icon::new(IconName::CircleCheck)
                                    .small()
                                    .text_color(theme::accent()),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(theme::text())
                                    .child("标准蜂群技能"),
                            )
                            .child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(theme::bg_surface_raised())
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(format!("{builtins_count}")),
                            ),
                    )
                    .child(
                        Icon::new(if self.settings_standard_skills_expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .small()
                        .text_color(theme::text_muted()),
                    ),
            )
            .when(self.settings_standard_skills_expanded, |this| {
                let mut standard_list = v_flex().gap_2().w_full();
                for b in &builtins {
                    let desc = b.description.as_deref().unwrap_or("标准蜂群流程");
                    standard_list = standard_list.child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .p_2()
                            .rounded_lg()
                            .bg(theme::bg_surface_raised())
                            .border_1()
                            .border_color(theme::border())
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_md()
                                            .bg(theme::glass_card())
                                            .border_1()
                                            .border_color(theme::accent())
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::BOLD)
                                            .text_color(theme::accent())
                                            .flex_none()
                                            .child(b.id.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme::text_secondary())
                                            .truncate()
                                            .child(desc.to_string()),
                                    ),
                            ),
                    );
                }
                this.child(
                    v_flex()
                        .gap_3()
                        .w_full()
                        .pt_1()
                        .border_t_1()
                        .border_color(theme::border())
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child("Hadron 蜂群编排器和座位内置的核心流程："),
                        )
                        .child(standard_list),
                )
            });

        // 2. Installed Skills Card
        let mut skills_list = v_flex().gap_2();
        if skills.is_empty() {
            skills_list = skills_list.child(
                div()
                    .text_xs()
                    .text_color(theme::text_muted())
                    .child("还没有自定义技能。可在下面新建全局（~/.hadron/skills/）或本仓库（.hadron/skills/）技能。"),
            );
        } else {
            for (idx, s_item) in skills.iter().enumerate() {
                let skill_name = s_item.name.clone();
                let skill_path = s_item.path.clone();
                let is_global = s_item.is_global;
                let scope_label = if is_global {
                    "全局（~/.hadron/skills/）"
                } else {
                    "仓库（.hadron/skills/）"
                };

                let path_to_open = skill_path.clone();
                let path_to_del = skill_path.clone();

                skills_list = skills_list.child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .p_2()
                        .rounded_lg()
                        .bg(theme::bg_surface())
                        .border_1()
                        .border_color(theme::border())
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_md()
                                        .bg(theme::glass_card())
                                        .border_1()
                                        .border_color(theme::accent())
                                        .text_xs()
                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                        .text_color(theme::accent())
                                        .child(skill_name.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(scope_label),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_1p5()
                                .items_center()
                                .child(
                                    text_button(
                                        SharedString::from(format!("edit-skill-{idx}")),
                                        "编辑",
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _window, cx| {
                                            this.open_in_editor(&path_to_open, None);
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    text_button(
                                        SharedString::from(format!("del-skill-{idx}")),
                                        "删除",
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _window, cx| {
                                            this.delete_skill_file(&path_to_del);
                                            cx.notify();
                                        },
                                    )),
                                ),
                        ),
                );
            }
        }

        let skills_section =
            settings_card_section("已安装的自定义技能", Some(IconName::Folder), skills_list);

        // 3. Create New Skill Card
        let f_repo = self.settings_new_role.clone();
        let f_global = self.settings_new_role.clone();

        let create_content = v_flex()
            .gap_3()
            .w_full()
            .child(Input::new(&self.settings_new_role).w_full())
            .child(
                h_flex()
                    .gap_3()
                    .w_full()
                    .child(
                        div()
                            .id("create-repo-skill-btn")
                            .flex_1()
                            .py_2()
                            .px_3()
                            .rounded_md()
                            .border_1()
                            .border_color(theme::border())
                            .bg(theme::bg_surface_raised())
                            .hover(|s| s.bg(theme::glass_card()).border_color(theme::accent()))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap_2()
                            .child(
                                Icon::new(IconName::Folder)
                                    .small()
                                    .text_color(theme::accent()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(theme::text())
                                    .child("仓库技能"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child("(.hadron/skills)"),
                            )
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                let val = f_repo.read(cx).value().trim().to_string();
                                if !val.is_empty() {
                                    if let Some(path) = this.add_custom_skill(&val, false) {
                                        f_repo.update(cx, |s, cx| s.set_value("", _window, cx));
                                        this.open_in_editor(&path, None);
                                    }
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("create-global-skill-btn")
                            .flex_1()
                            .py_2()
                            .px_3()
                            .rounded_md()
                            .border_1()
                            .border_color(theme::border())
                            .bg(theme::bg_surface_raised())
                            .hover(|s| s.bg(theme::glass_card()).border_color(theme::accent()))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap_2()
                            .child(
                                Icon::new(IconName::Folder)
                                    .small()
                                    .text_color(theme::accent()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(theme::text())
                                    .child("全局技能"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child("(~/.hadron/skills)"),
                            )
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                let val = f_global.read(cx).value().trim().to_string();
                                if !val.is_empty() {
                                    if let Some(path) = this.add_custom_skill(&val, true) {
                                        f_global.update(cx, |s, cx| s.set_value("", _window, cx));
                                        this.open_in_editor(&path, None);
                                    }
                                }
                                cx.notify();
                            })),
                    ),
            );

        let create_section =
            settings_card_section("新建技能", Some(IconName::Plus), create_content);

        v_flex()
            .gap_4()
            .child(skills_scope)
            .child(standard_section)
            .child(skills_section)
            .child(create_section)
    }

    /// Dedicated Scheduled Tasks management view: list configured schedules with frequency, status,
    /// missed-window policy, last run, inline Run/Enable/Disable/Edit/Remove actions, and Add Schedule form.
    pub(super) fn schedules_settings_view(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let repo_root = crate::vcs::repo_root_of(&self.path).to_path_buf();
        let registry = cached_schedule_registry(&repo_root);
        let now = chrono::Utc::now();

        let mut jobs_list = v_flex().gap_2().w_full();
        if registry.jobs.is_empty() {
            jobs_list = jobs_list.child(
                div()
                    .text_xs()
                    .text_color(theme::text_muted())
                    .child("还没有工作区定时。这里跑的是当前仓库的作业，和工作台侧栏的「定时任务」不是同一套。可在下面添加，或在聊天里运行 `/schedule add <id> <cron> <prompt>`。"),
            );
        } else {
            for (idx, job) in registry.jobs.iter().enumerate() {
                let job_id = job.id.clone();
                let job_name = job.name.clone();
                let task_id = job.task_id.clone();
                let cron_str = job.cron.clone();
                let freq_desc = hadron_lattice::describe_cron(&cron_str);
                let target_str = job.target.clone();
                let enabled = job.enabled;
                let policy = job.missed_policy;
                let due_status =
                    hadron_lattice::ScheduleRegistry::evaluate_job(job, &repo_root, now, 3600);

                let (status_label, status_color) = if !enabled {
                    ("已停用", theme::text_muted())
                } else {
                    match &due_status {
                        hadron_lattice::DueStatus::MissingTask { .. } => {
                            ("缺少 TASK.md", theme::error())
                        }
                        hadron_lattice::DueStatus::OverdueAsk { .. } => {
                            ("已逾期", theme::warning())
                        }
                        hadron_lattice::DueStatus::Due { .. } => ("到期", theme::accent()),
                        hadron_lattice::DueStatus::NotDue => ("已启用", theme::success()),
                    }
                };

                let last_run_str = job
                    .last_run_at
                    .map(|t| format!("上次运行：{} UTC", t.format("%Y-%m-%d %H:%M")))
                    .unwrap_or_else(|| "上次运行：从未".to_string());
                let last_skip_str = job
                    .last_skipped_at
                    .map(|t| format!(" • 上次跳过：{} UTC", t.format("%Y-%m-%d %H:%M")))
                    .unwrap_or_default();

                let id_for_run = job_id.clone();
                let root_for_run = repo_root.clone();
                let id_for_toggle = job_id.clone();
                let root_for_toggle = repo_root.clone();
                let id_for_policy = job_id.clone();
                let root_for_policy = repo_root.clone();
                let id_for_del = job_id.clone();
                let root_for_del = repo_root.clone();
                let task_for_edit = task_id.clone();
                let root_for_edit = repo_root.clone();

                jobs_list = jobs_list.child(
                    v_flex()
                        .id(("settings-schedule-row", idx))
                        .w_full()
                        .gap_1p5()
                        .p_3()
                        .rounded_lg()
                        .bg(theme::bg_surface())
                        .border_1()
                        .border_color(theme::border())
                        .child(
                            h_flex()
                                .w_full()
                                .justify_between()
                                .items_center()
                                .gap_2()
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .px_2()
                                                .py_0p5()
                                                .rounded_md()
                                                .bg(theme::glass_card())
                                                .border_1()
                                                .border_color(theme::accent())
                                                .text_xs()
                                                .font_weight(gpui_kit::FontWeight::BOLD)
                                                .text_color(theme::accent())
                                                .child(job_id.clone()),
                                        )
                                        .when(job_name != job_id, |row| {
                                            row.child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                    .text_color(theme::text())
                                                    .truncate()
                                                    .child(job_name.clone()),
                                            )
                                        })
                                        .child(
                                            div()
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded_sm()
                                                .bg(theme::bg_surface_raised())
                                                .text_xs()
                                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                .text_color(status_color)
                                                .child(status_label),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .child(
                                            text_button(
                                                SharedString::from(format!("run-schedule-{idx}")),
                                                "立即运行",
                                            )
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                this.run_scheduled_job(&id_for_run, &root_for_run, cx);
                                                cx.notify();
                                            })),
                                        )
                                        .child(
                                            text_button(
                                                SharedString::from(format!("toggle-schedule-{idx}")),
                                                if enabled { "停用" } else { "启用" },
                                            )
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                if let Ok(mut reg) = hadron_lattice::ScheduleRegistry::load(&root_for_toggle) {
                                                    if let Some(j) = reg.get_mut(&id_for_toggle) {
                                                        j.enabled = !j.enabled;
                                                        let _ = reg.save(&root_for_toggle);
                                                        invalidate_schedule_registry_cache();
                                                    }
                                                }
                                                this.settings_schedule_status_msg = None;
                                                cx.notify();
                                            })),
                                        )
                                        .child(
                                            text_button(
                                                SharedString::from(format!("edit-schedule-{idx}")),
                                                "编辑提示",
                                            )
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                if let Ok(path) = hadron_lattice::ScheduleRegistry::task_markdown_path(&root_for_edit, &task_for_edit) {
                                                    if !path.is_file() {
                                                        let _ = hadron_lattice::ScheduleRegistry::save_task_markdown(
                                                            &root_for_edit,
                                                            &task_for_edit,
                                                            &format!("# Scheduled Task: {task_for_edit}\n\nDescribe the recurring instructions here.\n"),
                                                        );
                                                    }
                                                    this.open_in_editor(&path, None);
                                                }
                                                cx.notify();
                                            })),
                                        )
                                        .child(
                                            text_button(
                                                SharedString::from(format!("del-schedule-{idx}")),
                                                "移除",
                                            )
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                if let Ok(mut reg) = hadron_lattice::ScheduleRegistry::load(&root_for_del) {
                                                    reg.remove_job(&id_for_del);
                                                    let _ = reg.save(&root_for_del);
                                                    invalidate_schedule_registry_cache();
                                                    this.settings_schedule_status_msg = Some((
                                                        true,
                                                        format!("已移除定时任务 '{id_for_del}'。"),
                                                    ));
                                                }
                                                cx.notify();
                                            })),
                                        ),
                                ),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .flex_wrap()
                                .gap_2()
                                .items_center()
                                .text_xs()
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(theme::bg_surface_raised())
                                        .text_color(theme::text())
                                        .child(format!("频率：{freq_desc}（{cron_str}）")),
                                )
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(theme::bg_surface_raised())
                                        .text_color(theme::text_secondary())
                                        .child(format!("目标：{target_str}")),
                                )
                                .child(
                                    div()
                                        .id(("cycle-schedule-policy", idx))
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(theme::bg_surface_raised())
                                        .border_1()
                                        .border_color(theme::border())
                                        .text_color(theme::text_secondary())
                                        .cursor_pointer()
                                        .hover(|s| s.border_color(theme::accent()).text_color(theme::text()))
                                        .child(format!("错过：{}（点击切换）", policy.label()))
                                        .on_click(cx.listener(move |_, _, _window, cx| {
                                            if let Ok(mut reg) = hadron_lattice::ScheduleRegistry::load(&root_for_policy) {
                                                if let Some(j) = reg.get_mut(&id_for_policy) {
                                                    j.missed_policy = j.missed_policy.next();
                                                    let _ = reg.save(&root_for_policy);
                                                }
                                            }
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div()
                                        .text_color(theme::text_muted())
                                        .child(format!("{last_run_str}{last_skip_str}")),
                                ),
                        ),
                );
            }
        }

        let configured_section =
            settings_card_section("已配置的工作区定时", Some(IconName::CircleCheck), jobs_list);

        // 2. Add / Update Scheduled Task Card
        let presets = [
            ("@hourly", "每小时"),
            ("@daily", "每天"),
            ("@weekly", "每周"),
            ("@monthly", "每月"),
            ("0 9 * * 1-5", "工作日 09:00"),
        ];
        let current_cron = self
            .settings_schedule_cron
            .read(cx)
            .value()
            .trim()
            .to_string();
        let mut preset_pills = h_flex().gap_1p5().flex_wrap().items_center();
        for (idx, (cron_expr, label)) in presets.iter().enumerate() {
            let is_active = current_cron == *cron_expr;
            let expr_owned = cron_expr.to_string();
            let cron_input = self.settings_schedule_cron.clone();
            preset_pills = preset_pills.child(
                div()
                    .id(("schedule-preset-pill", idx))
                    .px_2()
                    .py_0p5()
                    .rounded_full()
                    .border_1()
                    .border_color(if is_active {
                        theme::accent()
                    } else {
                        theme::border()
                    })
                    .bg(if is_active {
                        theme::glass_card()
                    } else {
                        theme::bg_surface_raised().into()
                    })
                    .text_xs()
                    .text_color(if is_active {
                        theme::accent()
                    } else {
                        theme::text_secondary()
                    })
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme::accent()))
                    .child(format!("{label} ({cron_expr})"))
                    .on_click(cx.listener(move |_, _, window, cx| {
                        cron_input.update(cx, |s, cx| s.set_value(expr_owned.clone(), window, cx));
                        cx.notify();
                    })),
            );
        }

        let selected_policy = self.settings_schedule_missed_policy;
        let policies = [
            hadron_lattice::MissedPolicy::Ask,
            hadron_lattice::MissedPolicy::Run,
            hadron_lattice::MissedPolicy::Skip,
        ];
        let mut policy_pills = h_flex().gap_1p5().items_center();
        for (idx, pol) in policies.iter().copied().enumerate() {
            let is_sel = selected_policy == pol;
            policy_pills = policy_pills.child(
                div()
                    .id(("schedule-new-policy-pill", idx))
                    .px_2p5()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(if is_sel {
                        theme::accent()
                    } else {
                        theme::border()
                    })
                    .bg(if is_sel {
                        theme::glass_card()
                    } else {
                        theme::bg_surface_raised().into()
                    })
                    .text_xs()
                    .font_weight(if is_sel {
                        gpui_kit::FontWeight::BOLD
                    } else {
                        gpui_kit::FontWeight::NORMAL
                    })
                    .text_color(if is_sel {
                        theme::accent()
                    } else {
                        theme::text_secondary()
                    })
                    .cursor_pointer()
                    .child(pol.label())
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        this.settings_schedule_missed_policy = pol;
                        cx.notify();
                    })),
            );
        }

        let status_banner = self.settings_schedule_status_msg.as_ref().map(|(ok, msg)| {
            let color = if *ok {
                theme::success()
            } else {
                theme::error()
            };
            div()
                .w_full()
                .p_2()
                .rounded_md()
                .bg(theme::bg_surface_raised())
                .border_1()
                .border_color(color)
                .text_xs()
                .text_color(color)
                .child(msg.clone())
        });

        let root_for_add = repo_root.clone();
        let create_content = v_flex()
            .gap_3()
            .w_full()
            .when_some(status_banner, |v, b| v.child(b))
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .child(
                        div().flex_1().child(settings_field_stacked(
                            "定时任务 ID",
                            Input::new(&self.settings_schedule_id)
                                .w_full()
                                .into_any_element(),
                        )),
                    )
                    .child(
                        div().flex_1().child(settings_field_stacked(
                            "目标提及",
                            Input::new(&self.settings_schedule_target)
                                .w_full()
                                .into_any_element(),
                        )),
                    ),
            )
            .child(settings_field_stacked(
                "频率（五段 Cron，或 @hourly / @daily / @weekly / @monthly）",
                v_flex()
                    .gap_1p5()
                    .w_full()
                    .child(preset_pills)
                    .child(Input::new(&self.settings_schedule_cron).w_full())
                    .into_any_element(),
            ))
            .child(settings_field(
                "错过窗口策略",
                Some("Hadron 关闭期间错过计划窗口时的处理方式。"),
                policy_pills.into_any_element(),
            ))
            .child(settings_field_stacked(
                "任务提示（.hadron/schedules/tasks/<id>/TASK.md）",
                Input::new(&self.settings_schedule_prompt)
                    .w_full()
                    .into_any_element(),
            ))
            .child(
                div()
                    .id("add-scheduled-task-btn")
                    .w_full()
                    .py_2()
                    .px_3()
                    .rounded_md()
                    .border_1()
                    .border_color(theme::accent())
                    .bg(theme::bg_surface_raised())
                    .hover(|s| s.bg(theme::glass_card()))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(
                        Icon::new(IconName::Plus)
                            .small()
                            .text_color(theme::accent()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::BOLD)
                            .text_color(theme::accent())
                            .child("保存定时任务"),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let raw_id = this
                            .settings_schedule_id
                            .read(cx)
                            .value()
                            .trim()
                            .to_string();
                        let raw_cron = this
                            .settings_schedule_cron
                            .read(cx)
                            .value()
                            .trim()
                            .to_string();
                        let raw_target = this
                            .settings_schedule_target
                            .read(cx)
                            .value()
                            .trim()
                            .to_string();
                        let raw_prompt = this
                            .settings_schedule_prompt
                            .read(cx)
                            .value()
                            .trim()
                            .to_string();

                        if let Err(e) = hadron_lattice::validate_task_id(&raw_id) {
                            this.settings_schedule_status_msg =
                                Some((false, format!("定时任务 ID 无效：{e}")));
                            cx.notify();
                            return;
                        }
                        if let Err(e) = hadron_lattice::validate_cron(&raw_cron) {
                            this.settings_schedule_status_msg =
                                Some((false, format!("Cron 表达式无效：{e}")));
                            cx.notify();
                            return;
                        }

                        let prompt_body = if raw_prompt.is_empty() {
                            format!(
                                "# Scheduled Task: {raw_id}\n\nExecute recurring task `{raw_id}`."
                            )
                        } else {
                            raw_prompt
                        };

                        if let Err(e) = hadron_lattice::ScheduleRegistry::save_task_markdown(
                            &root_for_add,
                            &raw_id,
                            &prompt_body,
                        ) {
                            this.settings_schedule_status_msg =
                                Some((false, format!("写入 TASK.md 失败：{e}")));
                            cx.notify();
                            return;
                        }

                        let mut reg = hadron_lattice::ScheduleRegistry::load(&root_for_add)
                            .unwrap_or_default();
                        let mut job =
                            hadron_lattice::ScheduledJob::new(&raw_id, &raw_id, &raw_id, &raw_cron);
                        job.target = if raw_target.is_empty() {
                            "@orchestrator".to_string()
                        } else if raw_target.starts_with('@') {
                            raw_target
                        } else {
                            format!("@{raw_target}")
                        };
                        job.missed_policy = this.settings_schedule_missed_policy;
                        reg.upsert_job(job);

                        match reg.save(&root_for_add) {
                            Ok(()) => {
                                this.settings_schedule_id
                                    .update(cx, |s, cx| s.set_value("", window, cx));
                                this.settings_schedule_prompt
                                    .update(cx, |s, cx| s.set_value("", window, cx));
                                this.settings_schedule_status_msg = Some((
                                    true,
                                    format!("已保存定时任务 '{raw_id}'（{raw_cron}）。"),
                                ));
                            }
                            Err(e) => {
                                this.settings_schedule_status_msg =
                                    Some((false, format!("保存 schedules.json 失败：{e}")));
                            }
                        }
                        cx.notify();
                    })),
            );

        let create_section =
            settings_card_section("添加或更新工作区定时", Some(IconName::Plus), create_content);

        v_flex()
            .gap_4()
            .child(configured_section)
            .child(create_section)
    }
}

/// Splits roster quarks into `(active_ids, catalogue_ids)` where active seats are
/// `adopted && enabled`, sorting each bucket case-insensitively by resolved display
/// name then quark ID.
pub(crate) fn partition_and_sort_settings_roster<F>(
    roster: &[RosterRow],
    resolve_name: F,
) -> (Vec<String>, Vec<String>)
where
    F: Fn(&str) -> String,
{
    let mut active: Vec<(String, String)> = Vec::new();
    let mut catalogue: Vec<(String, String)> = Vec::new();

    for r in roster {
        let name = resolve_name(&r.id);
        if r.adopted && r.enabled {
            active.push((r.id.clone(), name));
        } else {
            catalogue.push((r.id.clone(), name));
        }
    }

    let cmp = |a: &(String, String), b: &(String, String)| {
        a.1.to_lowercase()
            .cmp(&b.1.to_lowercase())
            .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    };
    active.sort_by(cmp);
    catalogue.sort_by(cmp);

    (
        active.into_iter().map(|(id, _)| id).collect(),
        catalogue.into_iter().map(|(id, _)| id).collect(),
    )
}

#[cfg(test)]
mod overlay_tests {
    use super::*;

    fn dummy_row(id: &str, adopted: bool, enabled: bool) -> RosterRow {
        RosterRow {
            id: id.to_string(),
            display_name: None,
            state: hadron_lattice::QuarkState::Ground,
            mode: hadron_lattice::Mode::Ask,
            mode_is_override: false,
            vendor: "agy".to_string(),
            model: "gemini".to_string(),
            flavor: None,
            transport: hadron_lattice::Transport::Acp,
            effort: None,
            enabled,
            adopted,
            tokens: 0,
            unknown_turns: 0,
        }
    }

    #[test]
    fn partition_and_sort_settings_roster_splits_active_and_catalogue_alphabetically() {
        let roster = vec![
            dummy_row("cli-zeta", true, true),
            dummy_row("acp-beta", false, false),
            dummy_row("acp-alpha", true, true),
            dummy_row("http-disabled", true, false),
        ];
        let (active, catalogue) = partition_and_sort_settings_roster(&roster, |id| match id {
            "cli-zeta" => "Zeta".to_string(),
            "acp-alpha" => "Alpha".to_string(),
            "acp-beta" => "Beta".to_string(),
            "http-disabled" => "Gamma".to_string(),
            other => other.to_string(),
        });
        assert_eq!(active, vec!["acp-alpha", "cli-zeta"]);
        assert_eq!(catalogue, vec!["acp-beta", "http-disabled"]);
    }
}
