//! hadron 蜂群守护进程的启动壳。
//!
//! 与 `my-workbench` 同包编译，因此发布/调试产物会落在同一目录：
//! 工作台按 `current_exe()` 的同级目录寻找 `wb-gluon`。
//! HTTP / HTTPS LocalQuark 的聊天请求经本机代理补上工作台工具。
//! 绝对路径 CLI 座位会先收成裸名，再走 PATH shim。

#[path = "../cli_shim/mod.rs"]
mod cli_shim;
#[path = "../host_bridge.rs"]
mod host_bridge;
#[path = "../local_quark_overlay.rs"]
mod local_quark_overlay;
#[path = "../local_quark_proxy/mod.rs"]
mod local_quark_proxy;

fn daemon_field_path() -> Option<std::path::PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--mcp" | "--statusline" | "-h" | "--help" => return None,
            "--interval-ms" | "--team" => {
                let _ = args.next();
            }
            other if other.starts_with('-') => {}
            other => return Some(std::path::PathBuf::from(other)),
        }
    }
    None
}

#[tokio::main]
async fn main() {
    if let Some(field) = daemon_field_path() {
        match local_quark_overlay::overlay_path(&field) {
            Ok(overlay) => {
                if !local_quark_overlay::using_overlay_arg(&overlay) {
                    local_quark_overlay::reexec_with_overlay(&overlay);
                }
                cli_shim::adopt_field_cli_programs(&field);
                cli_shim::watch_field_cli_programs(field.clone());
                match local_quark_proxy::install(&field) {
                    Ok(port) => {
                        if let Err(err) = local_quark_overlay::write_overlay(&field, &overlay, port)
                        {
                            eprintln!("LocalQuark 覆盖层未写入: {err}");
                        }
                        local_quark_overlay::watch_overlay(field.clone(), overlay, port);
                    }
                    Err(err) => eprintln!("LocalQuark 工具桥未启动: {err}"),
                }
            }
            Err(err) => eprintln!("LocalQuark 覆盖层路径无效: {err}"),
        }
    }
    hadron_gluon::cli::run().await
}
