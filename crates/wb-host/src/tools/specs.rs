//! 本机工具清单、获取通道与安装说明。

use super::ToolCategory;
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::tools) enum Lane {
    Free,
    Scoop,
    Node,
    Python,
}

#[derive(Clone, Copy)]
pub(in crate::tools) enum Fetch {
    None,
    Scoop(&'static [&'static str]),
    Npm(&'static str),
    Pip(&'static str),
    Playwright,
    Ocr,
    FontWasm,
    Rustup,
}

#[derive(Clone, Copy)]
pub(in crate::tools) struct Spec {
    pub(in crate::tools) id: &'static str,
    pub(in crate::tools) name: &'static str,
    pub(in crate::tools) description: &'static str,
    pub(in crate::tools) category: ToolCategory,
    pub(in crate::tools) lane: Lane,
    pub(in crate::tools) fetch: Fetch,
}

impl Spec {
    pub(in crate::tools) fn fetchable(self) -> bool {
        !matches!(self.fetch, Fetch::None)
    }

    pub(in crate::tools) fn lane_label(self) -> &'static str {
        match self.fetch {
            Fetch::None => "只检查本机，不自动安装",
            Fetch::Scoop(_) => "Scoop",
            Fetch::Npm(_) | Fetch::Playwright | Fetch::FontWasm => "Node",
            Fetch::Pip(_) => "Python（uv 或 pip）",
            Fetch::Ocr => "下载模型",
            Fetch::Rustup => "rustup",
        }
    }

    pub(in crate::tools) fn install_guide(self) -> String {
        match self.fetch {
            Fetch::None => match self.id {
                "uv" => "本机需要能直接运行 uv。可用安装脚本装到用户目录，或在已有 Scoop 时执行 scoop install uv。装好后同一环境里应有 uv 和 uvx。".into(),
                "node" => "本机需要能直接运行 node。从 nodejs.org 安装，或执行 scoop install nodejs。装好后同一目录里应有 node、npm 和 npx。".into(),
                "openssh" => "在 Windows「设置 → 应用 → 可选功能」里安装 OpenSSH 客户端。装好后应能运行 ssh.exe。".into(),
                "readelf" => "安装带 readelf 的 binutils，或执行 scoop install llvm，之后使用 llvm-readelf.exe。".into(),
                _ => "本机需要已经装好这个命令。装好后点「扫描本机」。".into(),
            },
            Fetch::Scoop(pkgs) => format!(
                "需要已经装好 Scoop。获取时执行 scoop install {}。也可以用官网安装包，装好后点「扫描本机」。",
                pkgs.join(" ")
            ),
            Fetch::Npm(pkg) => format!(
                "需要本机已有 Node.js 和 npm。获取时执行 npm install -g {pkg}，装到 npm 的全局目录。"
            ),
            Fetch::Playwright => "需要本机已有 Node.js。获取时执行 npx --yes playwright install chromium，浏览器下到本机的 Playwright 缓存目录。".into(),
            Fetch::Pip(pkg) => format!(
                "需要 uv 或 Python。获取时在工具目录里建 py 虚拟环境，再执行 uv pip install {pkg}。没有 uv 时改用 python -m venv 和 pip install {pkg}。不会改系统里的 Python。"
            ),
            Fetch::Ocr => "从 RapidOCR 的 ModelScope 仓库下载 PP-OCRv6 small 的检测模型、方向分类模型、识别模型和字典，保存到数据目录的 models/paddleocr。".into(),
            Fetch::FontWasm => "需要 Node.js 24 或更高。把 Fontwasm 解码器放到工具目录的 fontwasm 文件夹，然后点「扫描本机」。".into(),
            Fetch::Rustup => "本机已有 rustup 时，获取会执行 rustup toolchain install stable。还没有 rustup 时，先从 rustup.rs 安装，再点获取。".into(),
        }
    }
}

pub(in crate::tools) fn spec(
    id: &'static str,
    name: &'static str,
    description: &'static str,
    category: ToolCategory,
    lane: Lane,
    fetch: Fetch,
) -> Spec {
    Spec {
        id,
        name,
        description,
        category,
        lane,
        fetch,
    }
}

pub(in crate::tools) fn specs() -> &'static [Spec] {
    use Fetch::{FontWasm, None, Npm, Ocr, Pip, Playwright, Rustup, Scoop};
    use Lane::{Free, Node, Python, Scoop as ScoopLane};
    use ToolCategory::{Browser, Chart, Docs, Language, Package, Remote, Runtime};
    static SPECS: OnceLock<Vec<Spec>> = OnceLock::new();
    SPECS.get_or_init(|| {
        vec![
            spec("uv", "uv", "安装和运行 Python。uv 管环境和包、uvx 临时运行命令", Runtime, Free, None),
            spec("node", "Node.js", "Node.js，以及同目录的 npm 和 npx", Runtime, Free, None),
            spec("git", "Git", "查看和操作仓库", Runtime, ScoopLane, Scoop(&["git"])),
            spec("ripgrep", "ripgrep", "按内容快速搜索文件", Runtime, ScoopLane, Scoop(&["ripgrep"])),
            spec("chromium", "Chromium", "独立的 Chromium 浏览器", Browser, ScoopLane, Scoop(&["chromium"])),
            spec("playwright", "Playwright", "Playwright 自带的浏览器，用来跑页面和截图", Browser, Node, Playwright),
            spec("browser-mcp", "Browser MCP", "Playwright MCP，让助手按页面结构操作浏览器", Browser, Node, Npm("@playwright/mcp")),
            spec("poppler", "Poppler", "把 PDF 转成文本或图片", Docs, ScoopLane, Scoop(&["poppler"])),
            spec("cairo", "Cairo", "矢量图形库，用来画图和渲染", Docs, ScoopLane, Scoop(&["cairo"])),
            spec("mermaid", "Mermaid", "把流程图、时序图、类图等 Mermaid 文本渲染成 SVG 或 PNG", Docs, Node, Npm("@mermaid-js/mermaid-cli")),
            spec("fontwasm", "Fontwasm", "用 WASM 字体解码器解析字体，并在 TTF、OTF、WOFF、WOFF2 之间转换。需要 Node.js 24 或更高版本", Docs, Node, FontWasm),
            spec("pp-ocr", "PP-OCRv6 small", "本地识图模型，识别图片和扫描件里的文字", Docs, Free, Ocr),
            spec("inkscape", "Inkscape", "编辑矢量图，用于 Logo、插画、海报和图标。放大不会发糊", Docs, ScoopLane, Scoop(&["inkscape"])),
            spec("ffmpeg", "FFmpeg", "转码、裁剪和查看音视频", Docs, ScoopLane, Scoop(&["ffmpeg"])),
            spec("openssh", "OpenSSH", "用 SSH 登录远程机器，并复制文件", Remote, Free, None),
            spec("sshfs", "SSHFS", "把远程目录挂到本地", Remote, ScoopLane, Scoop(&["sshfs"])),
            spec("go", "Go", "编译和运行 Go 程序", Language, ScoopLane, Scoop(&["go"])),
            spec("java-maven", "Java / Maven", "运行 Java，并用 Maven 构建", Language, ScoopLane, Scoop(&["temurin", "maven"])),
            spec("rust", "Rust", "编译 Rust。命令是 rustc.exe，旁边有 cargo.exe", Language, Free, Rustup),
            spec("ruby", "Ruby", "运行 Ruby 脚本", Language, ScoopLane, Scoop(&["ruby"])),
            spec("php", "PHP", "运行 PHP 脚本", Language, ScoopLane, Scoop(&["php"])),
            spec("dotnet", ".NET", "构建和运行 .NET 项目", Language, ScoopLane, Scoop(&["dotnet-sdk"])),
            spec("redis", "Redis", "本地 Redis 服务和命令行", Package, ScoopLane, Scoop(&["redis"])),
            spec("nsis", "NSIS", "用 NSIS 脚本打 Windows 安装包", Package, ScoopLane, Scoop(&["nsis"])),
            spec("inno", "Inno Setup", "用 Inno Setup 打 Windows 安装包", Package, ScoopLane, Scoop(&["innosetup"])),
            spec("readelf", "readelf", "查看 ELF 文件头和符号。优先 readelf.exe，否则用 llvm-readelf.exe", Package, Free, None),
            spec("matplotlib", "Matplotlib", "用 Python 生成静态图表", Chart, Python, Pip("matplotlib")),
            spec("plotly", "Plotly", "用 Python 生成可交互的 HTML 图表", Chart, Python, Pip("plotly")),
            spec("altair", "Altair", "用 Python 生成 Vega-Lite 交互图", Chart, Python, Pip("altair")),
            spec("bokeh", "Bokeh", "用 Python 生成 Bokeh 交互图", Chart, Python, Pip("bokeh")),
        ]
    })
    .as_slice()
}
