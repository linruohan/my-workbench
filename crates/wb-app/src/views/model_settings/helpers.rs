//! 模型设置里的供应商标题与本地判定。

use super::*;

pub(in crate::views::model_settings) fn provider_title(provider: &ProviderConfig) -> String {
    if provider.id == BUILTIN_PROVIDER_ID
        && matches!(provider.name.as_str(), "内置" | "本地内置" | "")
    {
        "本机工作台".to_string()
    } else {
        provider.name.clone()
    }
}

pub(in crate::views::model_settings) fn is_local_provider(provider: &ProviderConfig) -> bool {
    provider.kind == ProviderKind::Builtin || provider.id.starts_with("builtin")
}

pub(in crate::views::model_settings) fn model_label(id: &str, caps: &Value) -> String {
    caps.get("title")
        .and_then(Value::as_str)
        .filter(|title| !title.is_empty())
        .unwrap_or(id)
        .to_string()
}

pub(in crate::views::model_settings) fn new_provider_id(existing: &[ProviderConfig]) -> String {
    loop {
        let id = format!("custom-{}", &Uuid::new_v4().simple().to_string()[..8]);
        if existing.iter().all(|provider| provider.id != id) {
            return id;
        }
    }
}
