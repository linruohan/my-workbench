//! Knowledge-base path helpers, extension whitelist, and wikilinks.

pub fn is_text_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "md" | "markdown"
            | "txt"
            | "json"
            | "jsonc"
            | "yaml"
            | "yml"
            | "toml"
            | "rs"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "py"
            | "go"
            | "java"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "css"
            | "scss"
            | "html"
            | "xml"
            | "sh"
            | "ps1"
            | "bat"
            | "cmd"
            | "sql"
            | "ini"
            | "cfg"
            | "conf"
            | "log"
            | "csv"
    )
}

pub fn is_image_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg"
    )
}

pub fn is_kb_extension(ext: &str) -> bool {
    is_text_extension(ext) || is_image_extension(ext)
}

mod find;
mod wikilink;

pub use find::*;
pub use wikilink::*;

#[cfg(test)]
mod tests;
