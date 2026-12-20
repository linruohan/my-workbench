//! 偏好设置对端合并。

use super::theme::save_theme_file;
use super::*;

/// 用户放进数据目录、等着被合并的「另一台机器的偏好设置」。
pub const PREFS_PEER_FILE: &str = "prefs.peer.json";
pub(in crate::persist) const PREFS_PEER_APPLIED_PREFIX: &str = "prefs-peer-applied-";
pub(in crate::persist) const PREFS_PEER_BAD_PREFIX: &str = "prefs.peer-bad-";
pub(in crate::persist) const PREFS_PEER_CONFLICT_PREFIX: &str = "prefs.peer-conflict-";

/// 启动路径：数据目录里有 `prefs.peer.json` 就逐字段合并进当前偏好设置，
/// 然后把它改名成 `prefs-peer-applied-<stamp>.json`（留档、避免下次重复合并）。
/// 返回给通知中心的提示行。
pub fn apply_prefs_peer_on_startup() -> Option<String> {
    let dir = resolve_data_dir().ok()?;
    let local = load_prefs().unwrap_or_default();
    apply_prefs_peer_in(&dir, local)
}

/// JSON 数值按数值比较（`240` 与 `240.0` 视为相等），其余按相等比较；
/// 避免 f32 宽度字段因整数 / 浮点表示差异误报冲突。
fn json_value_eq(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    use serde_json::Value;
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

#[derive(Debug, Default)]
struct PrefsMergeReport {
    /// 从对方取值的字段数。
    taken: usize,
    /// 两边都改过且不一致的字段路径（保本机）。
    conflicts: Vec<String>,
}

/// 三路逐字段合并（serde_json::Value 层）：只有对方「改过的字段」（与出厂默认不同）
/// 参与合并；本机还是默认值就取对方的；两边都改过且不一致记为冲突、保本机。
/// 对象递归；数组与标量整体比较（工作区 / 记忆 / 技能目录这类列表不做逐元素并集）。
/// 已知限制：对方把某项改回默认值时会被当成「没改」，不会覆盖本机的非默认值。
fn merge_prefs_values(
    local: &mut serde_json::Value,
    peer: &serde_json::Value,
    default: &serde_json::Value,
    path: &str,
    report: &mut PrefsMergeReport,
) {
    let (Some(local_obj), Some(peer_obj), Some(default_obj)) =
        (local.as_object_mut(), peer.as_object(), default.as_object())
    else {
        // 叶子（含数组）：整体比较。
        if json_value_eq(peer, default) || json_value_eq(local, peer) {
            return;
        }
        if json_value_eq(local, default) {
            *local = peer.clone();
            report.taken += 1;
        } else {
            report.conflicts.push(path.to_string());
        }
        return;
    };
    // 两份都来自 AppPrefs 序列化，key 集合一致；旧版本文件缺的新字段自然跳过。
    for key in local_obj.keys().cloned().collect::<Vec<_>>() {
        let Some(peer_v) = peer_obj.get(&key) else {
            continue;
        };
        let Some(default_v) = default_obj.get(&key) else {
            continue;
        };
        let child_path = if path.is_empty() {
            key.clone()
        } else {
            format!("{path}.{key}")
        };
        if local_obj[&key].is_object() && peer_v.is_object() && default_v.is_object() {
            merge_prefs_values(
                local_obj.get_mut(&key).unwrap(),
                peer_v,
                default_v,
                &child_path,
                report,
            );
        } else {
            let lv = local_obj.get_mut(&key).unwrap();
            if json_value_eq(peer_v, default_v) || json_value_eq(lv, peer_v) {
                continue;
            }
            if json_value_eq(lv, default_v) {
                *lv = peer_v.clone();
                report.taken += 1;
            } else {
                report.conflicts.push(child_path);
            }
        }
    }
}

/// 核心合并：`local` 由调用方提供（生产路径是当前磁盘值，测试可以传隔离值），
/// 合并结果立即写回 `prefs.json`，peer 文件改名留档；冲突时另存对方整份。
pub fn apply_prefs_peer_in(dir: &Path, local: AppPrefs) -> Option<String> {
    let peer = dir.join(PREFS_PEER_FILE);
    if !peer.is_file() {
        return None;
    }
    let stamp = wb_domain::format_local_stamp(wb_domain::now_ms());
    let set_aside = |reason: String| -> Option<String> {
        let dest = dir.join(format!("{PREFS_PEER_BAD_PREFIX}{stamp}.json"));
        let moved = fs::rename(&peer, &dest).is_ok();
        Some(format!(
            "{reason}{}，本次未合并。",
            if moved {
                format!("，已改名为 {}", dest.display())
            } else {
                String::new()
            }
        ))
    };
    let text = match fs::read_to_string(&peer) {
        Ok(text) => text,
        Err(e) => return set_aside(format!("{PREFS_PEER_FILE} 读不出来（{e}）")),
    };
    let remote: AppPrefs = match serde_json::from_str(&text) {
        Ok(prefs) => prefs,
        Err(e) => return set_aside(format!("{PREFS_PEER_FILE} 不是有效的偏好设置文件（{e}）")),
    };

    let (Ok(mut local_v), Ok(peer_v), Ok(default_v)) = (
        serde_json::to_value(&local),
        serde_json::to_value(&remote),
        serde_json::to_value(AppPrefs::default()),
    ) else {
        return Some("偏好设置合并失败：本地或对方数据序列化不出来，本次未合并。".into());
    };
    let mut report = PrefsMergeReport::default();
    merge_prefs_values(&mut local_v, &peer_v, &default_v, "", &mut report);
    let merged: AppPrefs = serde_json::from_value(local_v).unwrap_or(local.clone());

    // 写盘只动 prefs.json，不碰 theme 镜像（测试传隔离目录时不写真实数据目录）；
    // 合并真的换了主题时再补一次镜像。
    let theme_changed = merged.theme_mode != local.theme_mode;
    let save_err = save_prefs_into(dir, &merged).err();
    if theme_changed {
        let _ = save_theme_file(merged.theme_mode);
    }
    let applied = dir.join(format!("{PREFS_PEER_APPLIED_PREFIX}{stamp}.json"));
    let moved = fs::rename(&peer, &applied).is_ok();

    let mut line = format!(
        "已合并 {PREFS_PEER_FILE}：取对方 {} 项 / 冲突 {} 项（冲突保本机）。",
        report.taken,
        report.conflicts.len()
    );
    if !report.conflicts.is_empty() {
        let dest = dir.join(format!("{PREFS_PEER_CONFLICT_PREFIX}{stamp}.json"));
        let kept = serde_json::to_string_pretty(&remote)
            .ok()
            .is_some_and(|json| write_text_atomic(&dest, &json).is_ok());
        if kept {
            line.push_str(&format!(
                "对方那份已另存为 {}，可手动比对。",
                dest.display()
            ));
        }
        line.push_str(&format!("冲突字段：{}。", report.conflicts.join("、")));
    }
    if !moved {
        line.push_str("源文件改名失败，下次启动可能会重复合并一次。 ");
    }
    if let Some(e) = save_err {
        line.push_str(&format!("合并结果写盘失败（{e}），下次启动会再读旧文件。"));
    }
    Some(line)
}
