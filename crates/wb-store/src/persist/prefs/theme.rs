//! 旧 `theme.json` 只读导入。主题以 `prefs.json` 的 `themeMode` 为准，不再回写镜像。

use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub(in crate::persist) struct ThemeFile {
    /// `"light"` | `"dark"` — 与旧 Tauri `theme.json` 对齐
    #[serde(default)]
    pub(in crate::persist) mode: Option<String>,
    #[serde(default)]
    pub(in crate::persist) theme: Option<String>,
}

pub(in crate::persist) fn parse_theme_mode(raw: &str) -> Option<ThemeModePref> {
    ThemeModePref::parse(raw)
}

pub(super) fn load_theme_file_mode() -> Option<ThemeModePref> {
    let path = theme_path().ok()?;
    if !path.is_file() {
        return None;
    }
    let text = fs::read_to_string(&path).ok()?;
    let file: ThemeFile = serde_json::from_str(&text).ok()?;
    file.mode
        .as_deref()
        .or(file.theme.as_deref())
        .and_then(parse_theme_mode)
}
