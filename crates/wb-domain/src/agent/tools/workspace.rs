//! 工作区工具：读写、搜索、shell、任务作业与终端。

use super::super::{ToolEffect, ToolSpec};
use super::tool;

pub fn workspace_tools() -> Vec<ToolSpec> {
    vec![
        tool(
            "read",
            ToolEffect::Read,
            "读取工作区文件",
            serde_json::json!({ "path": { "type": "string" } }),
        ),
        tool(
            "write",
            ToolEffect::Write,
            "写入工作区文件",
            serde_json::json!({
                "path": { "type": "string" },
                "content": { "type": "string" }
            }),
        ),
        tool(
            "str_replace",
            ToolEffect::Write,
            "精确替换工作区文件中的字符串",
            serde_json::json!({
                "path": { "type": "string" },
                "oldString": { "type": "string" },
                "newString": { "type": "string" },
                "replaceAll": { "type": "boolean" }
            }),
        ),
        tool(
            "edit",
            ToolEffect::Write,
            "同 str_replace（字面量替换）",
            serde_json::json!({
                "path": { "type": "string" },
                "oldString": { "type": "string" },
                "newString": { "type": "string" },
                "replaceAll": { "type": "boolean" }
            }),
        ),
        tool(
            "apply_patch",
            ToolEffect::Write,
            "应用 Codex 风格补丁（Add/Update/Delete File）",
            serde_json::json!({
                "patch": { "type": "string" },
                "input": { "type": "string" }
            }),
        ),
        tool(
            "str_replace_editor",
            ToolEffect::Write,
            "Claude Code 风格编辑器：view/create/str_replace/insert",
            serde_json::json!({
                "command": { "type": "string" },
                "path": { "type": "string" },
                "file_text": { "type": "string" },
                "old_str": { "type": "string" },
                "new_str": { "type": "string" },
                "insert_line": { "type": "integer" },
                "view_range": { "type": "array" }
            }),
        ),
        tool(
            "glob",
            ToolEffect::Read,
            "按 glob 查找文件",
            serde_json::json!({ "pattern": { "type": "string" } }),
        ),
        tool(
            "grep",
            ToolEffect::Read,
            "搜索文件内容",
            serde_json::json!({
                "pattern": { "type": "string" },
                "path": { "type": "string" }
            }),
        ),
        tool(
            "shell",
            ToolEffect::Exec,
            "在工作区执行 shell（平台默认：Windows=cmd，其它=bash）",
            serde_json::json!({
                "command": { "type": "string" }
            }),
        ),
        tool(
            "bash",
            ToolEffect::Exec,
            "强制用 bash -lc 执行命令",
            serde_json::json!({
                "command": { "type": "string" }
            }),
        ),
        tool(
            "pwsh",
            ToolEffect::Exec,
            "强制用 pwsh -Command 执行命令",
            serde_json::json!({
                "command": { "type": "string" }
            }),
        ),
        tool(
            "load_workspace_dependencies",
            ToolEffect::Read,
            "探测 PATH 上的 node/python/pnpm/cargo/git 等工具路径",
            serde_json::json!({}),
        ),
        tool(
            "read_image",
            ToolEffect::Read,
            "读取工作区图片元数据（格式/尺寸）",
            serde_json::json!({ "path": { "type": "string" } }),
        ),
        tool(
            "ocr",
            ToolEffect::Read,
            "对工作区图片做 OCR 文字识别（内置 PaddleOCR ONNX；可回退 tesseract / CLI）",
            serde_json::json!({ "path": { "type": "string" } }),
        ),
        tool(
            "speech_transcribe",
            ToolEffect::Read,
            "转写本机 WAV 录音（SenseVoice：wb-asr 子进程 / sherpa CLI）",
            serde_json::json!({
                "path": { "type": "string" },
                "language": { "type": "string" }
            }),
        ),
        tool(
            "job_start",
            ToolEffect::Exec,
            "后台启动 shell 任务",
            serde_json::json!({ "command": { "type": "string" } }),
        ),
        tool(
            "job_output",
            ToolEffect::Read,
            "读取后台任务输出",
            serde_json::json!({ "jobId": { "type": "string" } }),
        ),
        tool(
            "job_list",
            ToolEffect::Read,
            "列出后台任务",
            serde_json::json!({}),
        ),
        tool(
            "job_kill",
            ToolEffect::Destructive,
            "终止后台任务",
            serde_json::json!({ "jobId": { "type": "string" } }),
        ),
        tool(
            "web_fetch",
            ToolEffect::Read,
            "抓取网页/HTTP 文本（有体积上限）",
            serde_json::json!({
                "url": { "type": "string" }
            }),
        ),
        tool(
            "web_search",
            ToolEffect::Read,
            "网页搜索（DuckDuckGo HTML，无需 API Key）",
            serde_json::json!({
                "query": { "type": "string" },
                "limit": { "type": "integer" }
            }),
        ),
        tool(
            "present",
            ToolEffect::None,
            "用系统默认应用打开工作区路径；reveal=true 时在资源管理器选中",
            serde_json::json!({
                "path": { "type": "string" },
                "reveal": { "type": "boolean" }
            }),
        ),
        tool(
            "office_to_pdf",
            ToolEffect::Write,
            "用本机 LibreOffice/soffice 把文档转为 PDF",
            serde_json::json!({
                "path": { "type": "string" },
                "output": { "type": "string" }
            }),
        ),
        tool(
            "worktree_open",
            ToolEffect::Write,
            "为当前会话在仓库内打开独立 git worktree（.wb-worktrees），并把它设为工作目录。不合并、不变基",
            serde_json::json!({}),
        ),
        tool(
            "worktree_diff",
            ToolEffect::Read,
            "查看当前工作目录的 git 分支和未提交改动，不合并",
            serde_json::json!({}),
        ),
        tool(
            "working_directory",
            ToolEffect::None,
            "设置或查看会话工作目录（相对工作区）",
            serde_json::json!({
                "path": { "type": "string" }
            }),
        ),
        tool(
            "terminal_open",
            ToolEffect::Exec,
            "打开交互终端会话（portable-pty / ConPTY）",
            serde_json::json!({
                "shell": { "type": "string" }
            }),
        ),
        tool(
            "terminal_send",
            ToolEffect::Exec,
            "向终端会话发送命令",
            serde_json::json!({
                "terminalId": { "type": "string" },
                "command": { "type": "string" }
            }),
        ),
        tool(
            "terminal_read",
            ToolEffect::Read,
            "读取终端会话输出缓冲",
            serde_json::json!({
                "terminalId": { "type": "string" }
            }),
        ),
        tool(
            "terminal_list",
            ToolEffect::Read,
            "列出终端会话",
            serde_json::json!({}),
        ),
        tool(
            "terminal_close",
            ToolEffect::Write,
            "关闭终端会话",
            serde_json::json!({
                "terminalId": { "type": "string" }
            }),
        ),
        tool(
            "terminal_signal",
            ToolEffect::Write,
            "向终端记录信号（轻量实现无进程组）",
            serde_json::json!({
                "terminalId": { "type": "string" },
                "signal": { "type": "string" }
            }),
        ),
    ]
}
