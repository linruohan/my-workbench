//! 给 Hadron chamber 注入工作台页签与导航回调。

use super::*;

/// 给（可能是新建的）chamber 注入工作台设置的页签、切页回调与左侧栏点击回调。
///
/// 初始创建和切换工作区重建 chamber 时都要调用一遍，避免新实例丢回调。
pub(in crate::app) fn configure_chamber(
    chamber: &Entity<wb_hadron::app::Chamber>,
    settings: &Entity<SettingsPane>,
    window: &mut Window,
    cx: &mut Context<WorkbenchApp>,
) {
    // 窗口隐藏 / 最小化时通知 chamber：它会停掉工作区与进程树扫描，
    // 只保留 field / live 的轻量轮询，避免后台空转吃 CPU 与磁盘 IO。
    let visible_flag = chamber.read(cx).window_visible_flag();
    cx.observe_window_visibility(window, move |_this, visibility, _window, _cx| {
        visible_flag.store(
            visibility.is_visible(),
            std::sync::atomic::Ordering::Relaxed,
        );
    })
    .detach();
    // 模型页仍是旧 providers.json 编辑器，不进设置树。外观和技能由宿主自己的页签承担。
    let workbench_tabs: Vec<(String, String, String)> =
        crate::views::settings::WORKBENCH_SETTINGS_TABS
            .iter()
            .filter(|(id, _, _)| *id != "model")
            .map(|(id, label, group)| {
                (
                    (*id).to_string(),
                    (*label).to_string(),
                    (*group).to_string(),
                )
            })
            .collect();
    let settings = settings.clone();
    let nav_host = cx.weak_entity();
    chamber.update(cx, |chamber, cx| {
        chamber.set_workbench_settings_tabs(workbench_tabs);
        chamber.set_workbench_settings_handler(move |tab_id: &str, app: &mut gpui_kit::App| {
            settings.update(app, |pane, cx| pane.select_settings_page(tab_id, cx));
        });
        // 左侧栏点击：chamber 只回传条目 id，由工作台决定切页 / 切工作区。
        chamber.set_workbench_nav_handler(move |id, window, app| {
            if let Some(host) = nav_host.upgrade() {
                host.update(app, |this, cx| this.handle_workbench_nav(id, window, cx));
            }
        });
        chamber.select_workbench_settings_tab("general".into(), window, cx);
    });
}
