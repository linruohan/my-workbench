//! tesseract / RapidOCR / paddleocr CLI 回退。

use std::path::Path;
use std::process::Command;

pub(super) fn try_tesseract(path: &Path) -> Option<String> {
    crate::shell::which_bin("tesseract")?;
    let out = Command::new("tesseract")
        .args([
            path.to_string_lossy().as_ref(),
            "stdout",
            "-l",
            "chi_sim+eng",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Some(if text.is_empty() {
        "没有识别到文字。".into()
    } else {
        text
    })
}

pub(super) fn try_python_rapidocr(path: &Path) -> Option<String> {
    let py = crate::shell::which_bin("python").or_else(|| crate::shell::which_bin("python3"))?;
    let script = r#"
import sys
path = sys.argv[1]
try:
    from rapidocr_onnxruntime import RapidOCR
except Exception:
    try:
        from rapidocr_onnxruntime.main import RapidOCR
    except Exception as e:
        print(e, file=sys.stderr)
        sys.exit(2)
ocr = RapidOCR()
result, _ = ocr(path)
if not result:
    print("")
else:
    print("\n".join(str(item[1]) for item in result))
"#;
    let out = Command::new(&py)
        .args(["-c", script, path.to_string_lossy().as_ref()])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Some(if text.is_empty() {
        "没有识别到文字。".into()
    } else {
        text
    })
}

pub(super) fn try_paddleocr_cli(path: &Path) -> Option<String> {
    let bin = crate::shell::which_bin("paddleocr")?;
    let out = Command::new(&bin)
        .args([
            "ocr",
            "-i",
            path.to_string_lossy().as_ref(),
            "--use_angle_cls",
            "true",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}
