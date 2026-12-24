//! 知识库预览：图片路径解析。

use super::*;

pub(in crate::views::knowledge) fn markdown_image_dest(target: &str) -> String {
    if target.contains([' ', '(', ')', '<', '>']) {
        format!("<{}>", target.replace('>', "%3E"))
    } else {
        target.to_string()
    }
}

pub(in crate::views::knowledge) fn kb_preview_image_source(
    uri: &str,
    note_dir: Option<&Path>,
    lib_root: Option<&Path>,
    files: &[(String, String)],
) -> gpui::ImageSource {
    let uri = uri.trim();
    if uri.starts_with("data:")
        || uri.starts_with("http://")
        || uri.starts_with("https://")
        || uri.starts_with("wiki:///")
    {
        return gpui::SharedUri::from(uri.to_string()).into();
    }
    if let Some(path) = file_uri_to_path(uri) {
        return gpui::ImageSource::from(path);
    }
    if let Some(path) = resolve_preview_image_path(uri, note_dir, lib_root, files) {
        return gpui::ImageSource::from(path);
    }
    gpui::SharedUri::from(uri.to_string()).into()
}

pub(in crate::views::knowledge) fn resolve_preview_image_path(
    uri: &str,
    note_dir: Option<&Path>,
    lib_root: Option<&Path>,
    files: &[(String, String)],
) -> Option<PathBuf> {
    let decoded = image_ref(uri)?;
    let raw = PathBuf::from(&decoded);
    if raw.is_absolute() {
        return Some(raw);
    }
    // A leading slash is vault-root relative. Path::join would treat it as a
    // drive root on Windows and drop the library path.
    let vault_abs = decoded.starts_with('/');
    let rel = decoded.trim_start_matches('/');
    if rel.is_empty() {
        return None;
    }
    // 预览每帧都会解析图片。先查已经扫好的文件列表，避免在界面线程上对每张图 `is_file`。
    if !vault_abs {
        if let Some(path) = note_dir.and_then(|dir| listed_file(&join_relative(dir, rel), files)) {
            return Some(path);
        }
    }
    // `..` is relative to the note. Applying it to the library root walks out of the vault.
    if !rel.split('/').any(|part| part == "..") {
        if let Some(path) = lib_root.and_then(|root| listed_file(&join_relative(root, rel), files))
        {
            return Some(path);
        }
    }
    if let Some(path) = lookup_library_image(rel, files) {
        return Some(path);
    }
    // 文件列表还没到时才探磁盘：测试和刚打开、尚未列完目录的预览走这条路。
    // 列表已经就绪后，预览渲染不再 `is_file`。
    if files.is_empty() {
        if !vault_abs {
            if let Some(path) = note_dir.and_then(|dir| existing_file(&join_relative(dir, rel))) {
                return Some(path);
            }
        }
        if !rel.split('/').any(|part| part == "..") {
            if let Some(path) = lib_root.and_then(|root| existing_file(&join_relative(root, rel))) {
                return Some(path);
            }
        }
    }
    None
}

fn listed_file(path: &Path, files: &[(String, String)]) -> Option<PathBuf> {
    let want = image_path_key(path);
    files
        .iter()
        .find_map(|(abs, _)| (image_path_key(Path::new(abs)) == want).then(|| PathBuf::from(abs)))
}

fn image_path_key(path: &Path) -> String {
    let mut key = path.to_string_lossy().replace('\\', "/");
    #[cfg(windows)]
    {
        key = key.to_ascii_lowercase();
    }
    key
}

pub(in crate::views::knowledge) fn image_ref(uri: &str) -> Option<String> {
    let trimmed = uri
        .trim()
        .trim_matches(|c| matches!(c, '<' | '>' | '"' | '\''));
    let without_suffix = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
    let decoded = percent_decode_path(without_suffix).replace('\\', "/");
    let mut rel = decoded.trim();
    while let Some(rest) = rel.strip_prefix("./") {
        rel = rest;
    }
    if rel.is_empty() {
        None
    } else {
        Some(rel.to_string())
    }
}

pub(in crate::views::knowledge) fn join_relative(base: &Path, rel: &str) -> PathBuf {
    let mut path = base.to_path_buf();
    for part in rel.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            path.pop();
            continue;
        }
        path.push(part);
    }
    path
}

pub(in crate::views::knowledge) fn existing_file(path: &Path) -> Option<PathBuf> {
    path.is_file().then(|| path.to_path_buf())
}

pub(in crate::views::knowledge) fn lookup_library_image(
    rel: &str,
    files: &[(String, String)],
) -> Option<PathBuf> {
    let want = normalize_image_rel(rel);
    if want.is_empty() {
        return None;
    }
    let bare = !want.contains('/');
    let mut by_name = None;
    for (abs, relative) in files {
        if Path::new(abs)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_none_or(|ext| !is_image_extension(ext))
        {
            continue;
        }
        let rel_norm = normalize_image_rel(relative);
        if rel_norm == want {
            return Some(PathBuf::from(abs));
        }
        if bare && rel_norm.rsplit('/').next() == Some(want.as_str()) && by_name.is_none() {
            by_name = Some(PathBuf::from(abs));
        }
    }
    by_name
}

pub(in crate::views::knowledge) fn normalize_image_rel(path: &str) -> String {
    let mut rel = path.replace('\\', "/");
    while let Some(rest) = rel.strip_prefix("./") {
        rel = rest.to_string();
    }
    rel.trim_matches('/').to_ascii_lowercase()
}

pub(in crate::views::knowledge) fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file:")?;
    let rest = rest.strip_prefix("//").unwrap_or(rest);
    let rest = rest
        .strip_prefix("localhost")
        .or_else(|| rest.strip_prefix("LOCALHOST"))
        .unwrap_or(rest);
    let decoded = percent_decode_path(rest);
    if decoded.is_empty() {
        return None;
    }
    #[cfg(windows)]
    {
        let trimmed = decoded.trim_start_matches('/');
        if trimmed.chars().nth(1) == Some(':') {
            return Some(PathBuf::from(trimmed));
        }
    }
    Some(PathBuf::from(decoded))
}

pub(in crate::views::knowledge) fn percent_decode_path(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(value) =
                u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(value);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
