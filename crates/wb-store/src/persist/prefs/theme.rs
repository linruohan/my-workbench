//! 主题镜像读写。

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

pub(super) fn save_theme_file(mode: ThemeModePref) -> Result<()> {
    // theme.json 只是 prefs 的镜像。记住上次写过的模式（首次从磁盘回填），
    // 值没变就不必再落盘：导航、选中任务都会顺手保存 prefs。
    static CACHE: OnceLock<Mutex<ThemeWriteCache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        Mutex::new(ThemeWriteCache {
            loaded: false,
            mode: None,
        })
    });
    {
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.loaded {
            guard.mode = load_theme_file_mode();
            guard.loaded = true;
        }
        if guard.mode == Some(mode) {
            return Ok(());
        }
        let path = theme_path()?;
        let mode_str = match mode {
            ThemeModePref::Dark => "dark",
            ThemeModePref::Light => "light",
            ThemeModePref::System => "system",
        };
        let json = serde_json::to_string_pretty(&ThemeFile {
            mode: Some(mode_str.into()),
            theme: None,
        })?;
        write_text_atomic(&path, &json)?;
        guard.mode = Some(mode);
        Ok(())
    }
}

struct ThemeWriteCache {
    loaded: bool,
    mode: Option<ThemeModePref>,
}
