//! 本机工具图标、状态与筛选。

use super::tools_ui::ToolListFilter;
use wb_host::{ToolAvailability, ToolRow};

pub(super) fn tool_icon(id: &str) -> gpui_kit::assets::IconName {
    use gpui_kit::assets::IconName::{
        Binary, Box, Braces, ChartArea, ChartBar, ChartLine, Chrome, Clapperboard, Code, Coffee,
        Cog, Database, FileCode, FileText, FolderSync, Gem, Hash, Layers, Monitor, MousePointer,
        Package, PackagePlus, Pen, PenTool, ScanText, Search, Terminal, Type, Workflow,
    };
    match id {
        "uv" => Box,
        "node" => FileCode,
        "git" => gpui_kit::assets::IconName::GitBranch,
        "ripgrep" => Search,
        "chromium" => Chrome,
        "playwright" => Monitor,
        "browser-mcp" => MousePointer,
        "poppler" => FileText,
        "cairo" => PenTool,
        "mermaid" => Workflow,
        "fontwasm" => Type,
        "pp-ocr" => ScanText,
        "inkscape" => Pen,
        "ffmpeg" => Clapperboard,
        "openssh" => Terminal,
        "sshfs" => FolderSync,
        "go" => Code,
        "java-maven" => Coffee,
        "rust" => Cog,
        "ruby" => Gem,
        "php" => Hash,
        "dotnet" => Layers,
        "redis" => Database,
        "nsis" => Package,
        "inno" => PackagePlus,
        "readelf" => Binary,
        "matplotlib" => ChartLine,
        "plotly" => ChartBar,
        "altair" => ChartArea,
        "bokeh" => Braces,
        _ => Cog,
    }
}

pub(super) fn status_of(row: &ToolRow) -> (&'static str, bool) {
    if row.busy {
        return ("获取中", false);
    }
    match row.availability {
        ToolAvailability::Installed => ("已安装", true),
        ToolAvailability::Missing => ("未安装", false),
        ToolAvailability::Failed => ("获取失败", false),
    }
}

pub(super) fn row_visible(row: &ToolRow, filter: ToolListFilter) -> bool {
    match filter {
        ToolListFilter::All => true,
        ToolListFilter::Ready => row.availability == ToolAvailability::Installed,
        ToolListFilter::Missing => row.availability != ToolAvailability::Installed,
    }
}
