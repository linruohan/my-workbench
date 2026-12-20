use super::SettingsPane;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::group_box::GroupBoxVariant;
use gpui_kit::component::setting::{SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use wb_host::{ToolAvailability, ToolCatalog, ToolCategory, ToolRow};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ToolListFilter {
    All,
    Ready,
    Missing,
}

pub(super) fn tools_page(
    entity: WeakEntity<SettingsPane>,
    catalog: ToolCatalog,
    filter: ToolListFilter,
    busy: bool,
) -> SettingPage {
    let mut page = SettingPage::new("工具")
        .icon(Icon::new(gpui_kit::assets::IconName::Wrench))
        .resettable(false)
        .group(header_group(entity.clone(), catalog.clone(), filter, busy));
    let any_visible = ToolCategory::all().iter().any(|category| {
        catalog
            .rows
            .iter()
            .any(|row| row.category == *category && row_visible(row, filter))
    });
    if !any_visible {
        page = page.group(empty_group());
    }
    for category in ToolCategory::all() {
        let rows: Vec<ToolRow> = catalog
            .rows
            .iter()
            .filter(|row| row.category == category)
            .cloned()
            .collect();
        let visible: Vec<ToolRow> = rows
            .iter()
            .filter(|row| row_visible(row, filter))
            .cloned()
            .collect();
        if visible.is_empty() {
            continue;
        }
        let ready = rows
            .iter()
            .filter(|row| row.availability == ToolAvailability::Installed)
            .count();
        let title = format!("{} {ready}/{}", category.label(), rows.len());
        let keywords = rows
            .iter()
            .flat_map(|row| [row.name, row.id, row.description])
            .map(str::to_string)
            .collect::<Vec<_>>();
        let group_entity = entity.clone();
        page = page.group(
            SettingGroup::new()
                .in_nav(false)
                .variant(GroupBoxVariant::Normal)
                .item(
                    SettingItem::render(move |_, _, cx| {
                        render_group(&title, &visible, group_entity.clone(), cx)
                    })
                    .keywords(keywords),
                ),
        );
    }
    page
}

fn header_group(
    entity: WeakEntity<SettingsPane>,
    catalog: ToolCatalog,
    filter: ToolListFilter,
    busy: bool,
) -> SettingGroup {
    SettingGroup::new()
        .in_nav(false)
        .variant(GroupBoxVariant::Normal)
        .item(
            SettingItem::render(move |_, _, cx| {
                let muted = cx.theme().muted_foreground;
                let ready = catalog.available_count();
                let total = catalog.rows.len();
                let scan_entity = entity.clone();
                v_flex()
                    .w_full()
                    .gap_3()
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .flex_wrap()
                            .child(
                                h_flex().items_center().gap_3().child(
                                    Button::new("tools-scan")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .label(if busy { "扫描中" } else { "扫描本机" })
                                        .on_click(move |_, _, cx| {
                                            scan_entity
                                                .update(cx, |this, cx| this.scan_tools(cx))
                                                .ok();
                                        }),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(muted)
                                        .child(format!("{ready}/{total} 可用")),
                                ),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(filter_button(
                                        "tools-filter-all",
                                        "全部",
                                        filter == ToolListFilter::All,
                                        ToolListFilter::All,
                                        entity.clone(),
                                    ))
                                    .child(filter_button(
                                        "tools-filter-ready",
                                        "可用",
                                        filter == ToolListFilter::Ready,
                                        ToolListFilter::Ready,
                                        entity.clone(),
                                    ))
                                    .child(filter_button(
                                        "tools-filter-missing",
                                        "缺失",
                                        filter == ToolListFilter::Missing,
                                        ToolListFilter::Missing,
                                        entity.clone(),
                                    )),
                            ),
                    )
                    .child(
                        div().text_sm().text_color(muted).child(
                            "第一次打开会自动获取还没装的工具，并记住结果。之后打开直接读这份记录。需要再查本机时点扫描，同时最多两个，共用 Scoop、Node 或 Python 的会排开。",
                        ),
                    )
                    .child(
                        h_flex().gap_2().flex_wrap().child(
                            div().text_sm().font_semibold().child("工具目录"),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(muted)
                                .child(catalog.tools_dir.clone()),
                        ),
                    )
                    .when(busy, |col| {
                        col.child(div().text_xs().text_color(muted).child("正在检查或获取工具…"))
                    })
            })
            .keywords(["扫描", "工具目录", "Scoop", "Node", "Python", "可用", "缺失"]),
        )
}

fn empty_group() -> SettingGroup {
    SettingGroup::new()
        .in_nav(false)
        .variant(GroupBoxVariant::Normal)
        .item(
            SettingItem::render(|_, _, cx| {
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("这个筛选下没有工具。")
            })
            .keywords(["没有工具"]),
        )
}

fn filter_button(
    id: &'static str,
    label: &'static str,
    selected: bool,
    next: ToolListFilter,
    entity: WeakEntity<SettingsPane>,
) -> impl IntoElement {
    Button::new(id)
        .xsmall()
        .when(selected, |button| button.secondary())
        .when(!selected, |button| button.outline())
        .label(label)
        .on_click(move |_, _, cx| {
            entity
                .update(cx, |this, cx| {
                    this.tool_filter = next;
                    cx.notify();
                })
                .ok();
        })
}

use super::tools_meta::row_visible;
use super::tools_rows::render_group;
