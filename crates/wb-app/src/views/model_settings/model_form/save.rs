//! 模型弹窗校验与写入。

use super::*;

impl ModelDraft {
    pub(in crate::views::model_settings) fn commit_level(
        &mut self,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.composing {
            return true;
        }
        let value = self.level.read(cx).value().trim().to_string();
        if value.is_empty() {
            self.composing = false;
            cx.notify();
            return true;
        }
        if self.levels.iter().any(|item| item == &value) {
            self.error = "推理等级不能重复".into();
            cx.notify();
            return false;
        }
        self.levels.push(value);
        self.composing = false;
        self.error = SharedString::default();
        cx.notify();
        true
    }

    /// 校验通过后写入当前供应商。失败时把原因留在弹窗里。
    pub(in crate::views::model_settings) fn save(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.commit_level(cx) {
            return false;
        }
        let model_id = self.model_id.read(cx).value().trim().to_string();
        if model_id.is_empty() {
            self.error = "模型 ID 不能为空".into();
            cx.notify();
            return false;
        }
        let Some(context) = positive_u32(&self.context.read(cx).value()) else {
            self.error = "上下文窗口必须是正整数".into();
            cx.notify();
            return false;
        };
        let Some(output) = positive_u32(&self.output.read(cx).value()) else {
            self.error = "最大输出 Token 必须是正整数".into();
            cx.notify();
            return false;
        };
        if self.levels.iter().any(|level| level.trim().is_empty())
            || self.levels.len()
                != self
                    .levels
                    .iter()
                    .collect::<std::collections::HashSet<_>>()
                    .len()
        {
            self.error = "推理等级不能为空或重复".into();
            cx.notify();
            return false;
        }
        let map = self.reasoning_map.read(cx).value().to_string();
        let caps = json!({
            "context": context,
            "output": output,
            "title": model_id,
            "smart": self.smart,
            "input": {
                "text": true,
                "image": self.image,
                "video": self.video,
                "pdf": self.pdf,
            },
            "capabilities": {
                "jsonSchema": self.structured,
                "webSearch": self.web_search,
                "systemMessage": self.system_in_chat,
            },
            "reasoning": {
                "levels": self.levels,
                "map": map.trim(),
            }
        });
        let provider_id = self.provider_id.clone();
        let previous_id = self.editing_id.clone();
        let saved = self.pane.update(cx, |pane, cx| {
            pane.model_editor
                .write_model(&provider_id, previous_id, model_id, caps, cx)
        });
        match saved {
            Ok(Ok(())) => true,
            Ok(Err(message)) => {
                self.error = message.into();
                cx.notify();
                false
            }
            Err(_) => {
                self.error = "设置已关闭".into();
                cx.notify();
                false
            }
        }
    }
}
