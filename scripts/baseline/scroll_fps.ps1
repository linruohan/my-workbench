param(
  [string]$DataDir = "$env:TEMP\wb-baseline",
  [string]$Exe = "target\release\my-workbench.exe",
  # 滚动时长：默认 5 秒，对齐 §5 的「Live 模式滚动 5 秒」
  [int]$ScrollSeconds = 5,
  # 启动后等到首帧、工作区扫描、守护进程都做完
  [int]$Warmup = 12,
  # 滚轮节奏（格/秒）。25 格/秒接近人手连续滚动。
  [int]$WheelPerSecond = 25,
  # 采样窗口尺寸。默认窗口 1280 宽时，分栏态预览列只有一条缝；
  # 放大到 1800 让左右两栏都接近真实阅读宽度（本机屏幕 2048x1152）。
  [int]$Width = 1800,
  [int]$Height = 1000,
  # 光标落点（客户区比例）。X 决定滚哪一栏：分栏态右侧预览列约在 0.62–0.95。
  [double]$CursorX = 0.78,
  [double]$CursorY = 0.55
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $Exe)) {
  throw "找不到 $Exe；先构建 release：cargo build --release --bin my-workbench"
}
if (-not (Test-Path $DataDir)) {
  throw "找不到数据目录 $DataDir；先生成：cargo run -p wb-store --example seed_baseline -- $DataDir"
}

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class WbWin {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll", SetLastError = true)] public static extern uint SendInput(uint n, INPUT[] i, int size);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] public struct INPUT { public uint type; public MOUSEINPUT mi; }
  [StructLayout(LayoutKind.Sequential)] public struct MOUSEINPUT {
    public int dx; public int dy; public uint mouseData; public uint dwFlags;
    public uint time; public IntPtr dwExtraInfo;
  }
  /// SendInput 的绝对坐标是 0..65535 的归一化值；注意 SetCursorPos 不产生
  /// WM_MOUSEMOVE，GPUI 只认真正收到移动事件后的位置，所以滚轮前必须先 Move。
  public static void Move(int sw, int sh, int x, int y) {
    var i = new INPUT[1];
    i[0].type = 0;
    i[0].mi.dwFlags = 0x0001 | 0x8000;
    i[0].mi.dx = (int)((x * 65535L) / (sw - 1));
    i[0].mi.dy = (int)((y * 65535L) / (sh - 1));
    SendInput(1, i, Marshal.SizeOf(typeof(INPUT)));
  }
  public static void Wheel(int delta) {
    var i = new INPUT[1];
    i[0].type = 0;
    i[0].mi.dwFlags = 0x0800;
    i[0].mi.mouseData = (uint)delta;
    SendInput(1, i, Marshal.SizeOf(typeof(INPUT)));
  }
}
"@

$exePath = (Resolve-Path $Exe).Path
$dataPath = (Resolve-Path $DataDir).Path
$frameLog = Join-Path $dataPath "frames.log"
Remove-Item $frameLog -ErrorAction SilentlyContinue
$env:WB_DATA_DIR = $dataPath
$env:WB_FRAME_LOG = $frameLog

$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$winW = [Math]::Min($Width, $screen.Width - 40)
$winH = [Math]::Min($Height, $screen.Height - 90)

Write-Host "启动 $exePath（WB_DATA_DIR=$dataPath，WB_FRAME_LOG=$frameLog），预热 $Warmup 秒…"
$proc = Start-Process -FilePath $exePath -PassThru
try {
  Start-Sleep -Seconds 3
  if ($proc.HasExited) {
    throw "应用启动后立即退出（多半是已有实例在运行）；先关掉它再跑。"
  }
  $proc.Refresh()
  $hwnd = $proc.MainWindowHandle
  if ($hwnd -eq [IntPtr]::Zero) {
    throw "拿不到主窗口句柄（应用可能还在启动）。重跑一次或调大 -Warmup。"
  }
  # 0x0004 SWP_NOZORDER：只调尺寸位置，不改层叠顺序
  [WbWin]::SetWindowPos($hwnd, [IntPtr]::Zero, 80, 60, $winW, $winH, 0x0004) | Out-Null
  Start-Sleep -Seconds ($Warmup - 3)
  $proc.Refresh()
  [WbWin]::ShowWindow($hwnd, 9) | Out-Null   # SW_RESTORE
  [WbWin]::SetForegroundWindow($hwnd) | Out-Null
  Start-Sleep -Milliseconds 800

  $client = New-Object WbWin+RECT
  [WbWin]::GetClientRect($hwnd, [ref]$client) | Out-Null
  $origin = New-Object WbWin+POINT
  [WbWin]::ClientToScreen($hwnd, [ref]$origin) | Out-Null
  $cw = $client.R
  $ch = $client.B
  $cursorX = $origin.X + [int]($cw * $CursorX)
  $cursorY = $origin.Y + [int]($ch * $CursorY)
  Write-Host "客户区 $cw x $ch（原点 $($origin.X),$($origin.Y)）；光标落点 $cursorX,$cursorY"

  $shotBefore = Join-Path $dataPath "scroll-before.png"
  $shotAfter = Join-Path $dataPath "scroll-after.png"
  function Save-Shot([string]$path) {
    $bmp = New-Object System.Drawing.Bitmap $cw, $ch
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($origin.X, $origin.Y, 0, 0, $bmp.Size)
    $bmp.Save($path)
    $g.Dispose(); $bmp.Dispose()
  }

  [WbWin]::Move($screen.Width, $screen.Height, $cursorX, $cursorY)
  Start-Sleep -Milliseconds 600
  Save-Shot $shotBefore

  $interval = [int](1000 / [Math]::Max(1, $WheelPerSecond))
  $deadline = (Get-Date).AddSeconds($ScrollSeconds)
  $sent = 0
  Write-Host "开始滚动（$ScrollSeconds 秒，约 $WheelPerSecond 格/秒）…"
  while ((Get-Date) -lt $deadline) {
    [WbWin]::Wheel(-120)
    $sent++
    Start-Sleep -Milliseconds $interval
  }
  Start-Sleep -Milliseconds 600
  Save-Shot $shotAfter
  Write-Host "滚动结束（$sent 格），停止应用…"
}
finally {
  if ($proc -and -not $proc.HasExited) {
    Stop-Process -Id $proc.Id -Force
  }
}

Write-Host ""
Write-Host "分析帧日志："
# 只取滚动那段的尾部：再往后是「滚动已停、等输入」，间隔里几乎全是等待，
# 会把 p95/p99 抬高成 100ms 级，看起来像掉帧。
python (Join-Path $PSScriptRoot "analyze_frames.py") $frameLog --last-seconds $ScrollSeconds
Write-Host ""
Write-Host "滚动前后截图（对比确认确实滚动了，而不是停在原位重绘）："
Write-Host "  $shotBefore"
Write-Host "  $shotAfter"