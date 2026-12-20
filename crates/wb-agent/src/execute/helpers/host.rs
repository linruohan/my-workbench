//! 本机工具调用与办公文档转换。

use super::*;

pub(in crate::execute) fn run_host_tool(
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<String, String> {
    let tool_id = arg_str(args, &["toolId", "id", "name"]).unwrap_or("");
    if tool_id.is_empty() {
        return Err("缺少 toolId".into());
    }
    let tool_key = tool_id.to_ascii_lowercase();
    if let Some(reason) = managed_tool_block_reason(&tool_key) {
        return Err(reason);
    }
    let bin = match tool_key.as_str() {
        "git" => "git",
        "node" | "nodejs" => "node",
        "npm" => "npm",
        "pnpm" => "pnpm",
        "yarn" => "yarn",
        "python" | "python3" => {
            if which_bin("python").is_some() {
                "python"
            } else {
                "python3"
            }
        }
        "pip" => "pip",
        "cargo" => "cargo",
        "rustc" => "rustc",
        "rg" | "ripgrep" => "rg",
        other => other,
    };
    if which_bin(bin).is_none() {
        if let Some(place) = managed_tool_location(&tool_key) {
            return Err(format!(
                "工具已安装在 {place}，但没有可直接运行的 {bin} 命令"
            ));
        }
        return Err(format!("本机未找到工具：{tool_id}（{bin}）"));
    }
    let extra = arg_str(args, &["args", "command"]).unwrap_or("");
    let command = if extra.is_empty() {
        format!("{bin} --version")
    } else {
        format!("{bin} {extra}")
    };
    let cwd = arg_str(args, &["cwd"]).or(workspace_root);
    match run_shell_in(&command, cwd, workspace_root, 60) {
        Ok(r) => {
            let mut out = String::new();
            if !r.stdout.trim().is_empty() {
                out.push_str(r.stdout.trim());
            }
            if !r.stderr.trim().is_empty() {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str("[stderr]\n");
                out.push_str(r.stderr.trim());
            }
            if out.is_empty() {
                out = "(no output)".into();
            }
            out.push_str(&format!("\n[exit code: {}]", r.code));
            Ok(out)
        }
        Err(e) => Err(e.to_string()),
    }
}

pub(in crate::execute) fn office_to_pdf(
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<String, String> {
    let rel = arg_str(args, &["path", "input"]).ok_or("缺少 path")?;
    let root = workspace_root.ok_or("未绑定工作区")?;
    let input = if Path::new(rel).is_absolute() {
        if !rel.starts_with(root) {
            return Err("路径必须在工作区内".into());
        }
        Path::new(rel).to_path_buf()
    } else {
        Path::new(root).join(rel)
    };
    if !input.is_file() {
        return Err(format!("文件不存在：{}", input.display()));
    }
    let soffice = which_bin("soffice")
        .or_else(|| which_bin("libreoffice"))
        .ok_or("未找到 LibreOffice/soffice")?;
    let out_dir = if let Some(output) = arg_str(args, &["output", "outdir"]) {
        let p = if Path::new(output).is_absolute() {
            Path::new(output).to_path_buf()
        } else {
            Path::new(root).join(output)
        };
        if p.is_dir() || output.ends_with('/') || output.ends_with('\\') {
            p
        } else {
            p.parent().unwrap_or(Path::new(root)).to_path_buf()
        }
    } else {
        input
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| Path::new(root).to_path_buf())
    };
    let _ = std::fs::create_dir_all(&out_dir);
    let cmd = format!(
        "\"{}\" --headless --convert-to pdf --outdir \"{}\" \"{}\"",
        soffice,
        out_dir.display(),
        input.display()
    );
    let result = run_shell_in(&cmd, Some(root), Some(root), 120).map_err(|e| e.to_string())?;
    if result.code != 0 {
        return Err(format!(
            "转换失败 [exit {}]\n{}{}",
            result.code, result.stdout, result.stderr
        ));
    }
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let pdf = out_dir.join(format!("{stem}.pdf"));
    Ok(format!("已转换：{}", pdf.display()))
}
