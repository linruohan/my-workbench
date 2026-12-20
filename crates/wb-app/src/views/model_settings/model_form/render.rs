//! 模型弹窗渲染。

use super::*;

impl Render for ModelDraft {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let danger = cx.theme().danger;
        let colors = ChipColors {
            border: style::hairline(cx),
            primary: cx.theme().primary,
            on_primary: cx.theme().primary_foreground,
            secondary: style::card(cx),
        };
        let success = cx.theme().success;
        let entity = cx.entity().downgrade();
        let advanced = self.advanced;

        v_flex()
            .w_full()
            .gap_4()
            .child(smart_row(self.smart, success, muted, entity.clone()))
            .child(field(
                "模型 ID",
                None,
                muted,
                Input::new(&self.model_id).w_full(),
            ))
            .child(field(
                "上下文窗口",
                Some("模型一次可处理的上下文容量，单位为 Token。请勿超过模型的实际上限。"),
                muted,
                Input::new(&self.context).w_full(),
            ))
            .child(field(
                "最大输出 Token",
                Some("单次模型请求允许生成的最大 Token 数。请勿超过模型的实际上限。"),
                muted,
                Input::new(&self.output).w_full(),
            ))
            .child(advanced_toggle(advanced, entity.clone()))
            .when(advanced, |col| {
                let entity = entity.clone();
                col.child(
                    v_flex()
                        .w_full()
                        .gap_4()
                        .child(field(
                            "输入类型",
                            Some("文本为必选。图片、视频、PDF 表示模型还能接收这些内容。"),
                            muted,
                            h_flex()
                                .flex_wrap()
                                .gap_2()
                                .child(modality_chip(
                                    "文本",
                                    true,
                                    true,
                                    colors,
                                    entity.clone(),
                                    |_| {},
                                ))
                                .child(modality_chip(
                                    "图片",
                                    self.image,
                                    false,
                                    colors,
                                    entity.clone(),
                                    |draft| draft.image = !draft.image,
                                ))
                                .child(modality_chip(
                                    "视频",
                                    self.video,
                                    false,
                                    colors,
                                    entity.clone(),
                                    |draft| draft.video = !draft.video,
                                ))
                                .child(modality_chip(
                                    "PDF",
                                    self.pdf,
                                    false,
                                    colors,
                                    entity.clone(),
                                    |draft| draft.pdf = !draft.pdf,
                                )),
                        ))
                        .child(field(
                            "模型能力",
                            Some("结构化输出、原生联网搜索、对话中系统消息。请勿勾选模型不支持的能力。"),
                            muted,
                            h_flex()
                                .flex_wrap()
                                .gap_2()
                                .child(modality_chip(
                                    "结构化输出",
                                    self.structured,
                                    false,
                                    colors,
                                    entity.clone(),
                                    |draft| draft.structured = !draft.structured,
                                ))
                                .child(modality_chip(
                                    "原生联网搜索",
                                    self.web_search,
                                    false,
                                    colors,
                                    entity.clone(),
                                    |draft| draft.web_search = !draft.web_search,
                                ))
                                .child(modality_chip(
                                    "对话中系统消息",
                                    self.system_in_chat,
                                    false,
                                    colors,
                                    entity.clone(),
                                    |draft| draft.system_in_chat = !draft.system_in_chat,
                                )),
                        ))
                        .child(field(
                            "推理等级（从低到高）",
                            Some("聊天时可选择的推理等级，必须从低到高排列。"),
                            muted,
                            reasoning_levels(self, colors.border, entity.clone()),
                        ))
                        .child(field(
                            "推理参数映射",
                            Some("将当前推理等级映射为模型接口的请求字段。留空表示不映射。"),
                            muted,
                            Textarea::new(&self.reasoning_map).w_full().h(px(96.)),
                        )),
                )
            })
            .when(!self.error.is_empty(), |col| {
                col.child(div().text_sm().text_color(danger).child(self.error.clone()))
            })
    }
}
