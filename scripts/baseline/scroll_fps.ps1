param(
  [string]$DataDir = "$env:TEMP\wb-baseline",
  [string]$Exe = "target\release\my-workbench.exe",
  # 滚动时长：默认 5 秒，对齐 §5 的「Live 模式滚动 5 秒」
  [int]$ScrollSeconds = 5,
  [int]$Warmup = 12
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $Exe)) {
  throw "找不到 $Exe；先构建 release：cargo build --release --bin my-workbench"
}
if (-not (Test-Path $DataDir)) {
  throw "找不到数据目录 $DataDir；先生成：cargo run -p wb-store --example seed_baseline -- $DataDir"
}

Add-Type @"
using System;
using System.Runtime.InteropServices;
public class WbWin {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, uint data, UIntPtr extra);
  public struct RECT { public int Left, Top, Right, Bottom; }
}
"@

$exePath = (Resolve-Path $Exe).Path
$dataPath = (Resolve-Path $DataDir).Path
$frameLog = Join-Path $dataPath "frames.log"
Remove-Item $frameLog -ErrorAction SilentlyContinue
$env:WB_DATA_DIR = $dataPath
$env:WB_FRAME_LOG = $frameLog

Write-Host "启动 $exePath（WB_FRAME_LOG=$frameLog），预热 $Warmup 秒…"
$proc = Start-Process -FilePath $exePath -PassThru
try {
  Start-Sleep -Seconds $Warmup
  Write-Host ""
  Write-Host "请在窗口里：知识库 → 打开 baseline-scroll.md，把鼠标放在正文区域。"
  Write-Host "准备好后按 Enter，脚本会激活窗口并自动向下滚 $ScrollSeconds 秒。"
  Read-Host | Out-Null

  $proc.Refresh()
  $hwnd = $proc.MainWindowHandle
  if ($hwnd -eq [IntPtr]::Zero) {
    throw "拿不到主窗口句柄（应用可能还在启动）。重跑一次或调大 -Warmup。"
  }
  [WbWin]::ShowWindow($hwnd, 9) | Out-Null   # SW_RESTORE
  [WbWin]::SetForegroundWindow($hwnd) | Out-Null

  $rect = New-Object WbWin+RECT
  [WbWin]::GetWindowRect($hwnd, [ref]$rect) | Out-Null
  $cx = [int](($rect.Left + $rect.Right) / 2)
  $cy = [int](($rect.Top + $rect.Bottom) / 2)
  [WbWin]::SetCursorPos($cx, $cy) | Out-Null
  Start-Sleep -Milliseconds 800

  # 滚轮一格 = -120；25 格/秒，接近人手连续滚动。
  $steps = $ScrollSeconds * 25
  Write-Host "开始滚动（$steps 格）…"
  for ($i = 0; $i -lt $steps; $i++) {
    [WbWin]::mouse_event(0x0800, 0, 0, 0xFFFFFF88, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 40
  }
  Start-Sleep -Milliseconds 800
  Write-Host "滚动结束，停止应用…"
}
finally {
  if ($proc -and -not $proc.HasExited) {
    Stop-Process -Id $proc.Id -Force
  }
}

Write-Host ""
Write-Host "分析帧日志："
python (Join-Path $PSScriptRoot "analyze_frames.py") $frameLog --last-seconds ($ScrollSeconds + 1)
Write-Host ""
Write-Host "原始日志：$frameLog"