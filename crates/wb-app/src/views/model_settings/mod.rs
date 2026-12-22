//! 旧供应商编辑器已离开设置主路径。这里只留一页说明，避免导航再露出那份界面。

use super::settings::SettingsPane;
use gpui_kit::component::group_box::GroupBoxVariant;
use gpui_kit::component::setting::{SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::*;
use gpui_kit::*;

pub(crate) fn model_page(_entity: WeakEntity<SettingsPane>) -> SettingPage {
    let hidden = StyleRefinement::default()
        .h(px(0.))
        .min_h(px(0.))
        .max_h(px(0.))
        .p_0()
        .gap_0()
        .border_0()
        .overflow_hidden();
    SettingPage::new("模型")
        .icon(Icon::new(IconName::Cpu))
        .resettable(false)
        .header_style(&hidden)
        .group(
            SettingGroup::new()
                .variant(GroupBoxVariant::Normal)
                .in_nav(false)
                .item(
                    SettingItem::render(|_, _, _| {
                        div().text_sm().child(
                            "主聊天模型在模型座位里改。旧 providers.json 只留档，不再出现在设置主路径。",
                        )
                    })
                    .keywords(["模型", "供应商", "provider", "Providers"]),
                ),
        )
}
