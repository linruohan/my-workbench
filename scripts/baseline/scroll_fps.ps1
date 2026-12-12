param(
  [string]$DataDir = "$env:TEMP\wb-baseline",
  [string]$Exe = "target\release\my-workbench.exe",
  # 滚动时长：默认 5 秒，对齐 §5 的「Live 模式滚动 5 秒」
  [int]$ScrollSeconds = 5,
  # 启动后等到首帧、工作区扫描、守护进程都做完
  [int]$Warmup = 12,
  # 滚轮节奏（格/秒）。25 格/秒接近人手连续滚动。
  [int]$WheelPerSecond = 25,
  # 采样窗口尺寸。默认窗口 1280 宽时分栏态的预览列只剩一条缝，
  # 放大到 1800 让左右两栏都接近真实阅读宽度。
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
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
}
"@

$exePath = (Resolve-Path $Exe).Path
$dataPath = (Resolve-Path $DataDir).Path
$frameLog = Join-Path $dataPath "frames.log"
Remove-Item $frameLog -ErrorAction SilentlyContinue
$env:WB_DATA_DIR = $dataPath
$env:WB_FRAME_LOG = $frameLog

# 本次运行前已经在跑的守护进程记下来；应用会为工作区拉起 wb-gluon，主进程被杀后
# 它仍会活着。残留的守护进程在后台持续跑，会让采样抖动越来越大（实测累积三个后，
# 同一份构建的帧数从 390 掉到 90）。收尾只回收「本次新增」的。
$gluonBefore = @(Get-Process wb-gluon -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Id)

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

  $client = New-Object WbWin+RECT
  [WbWin]::GetClientRect($hwnd, [ref]$client) | Out-Null
  $origin = New-Object WbWin+POINT
  [WbWin]::ClientToScreen($hwnd, [ref]$origin) | Out-Null
  $cw = $client.R
  $ch = $client.B
  $cursorX = $origin.X + [int]($cw * $CursorX)
  $cursorY = $origin.Y + [int]($ch * $CursorY)
  Write-Host "客户区 $cw x $ch（原点 $($origin.X),$($origin.Y)）；滚轮落点 $cursorX,$cursorY"

  $shotBefore = Join-Path $dataPath "scroll-before.png"
  $shotAfter = Join-Path $dataPath "scroll-after.png"

  # PrintWindow 抓的是窗口自己，即使它被别的应用挡住也能拍到内容
  # （PW_RENDERFULLCONTENT = 2，DX 合成的窗口需要这一位）。
  function Save-Shot([string]$path) {
    $r = New-Object WbWin+RECT
    [WbWin]::GetWindowRect($hwnd, [ref]$r) | Out-Null
    $w = $r.R - $r.L
    $h = $r.B - $r.T
    if ($w -le 0 -or $h -le 0) { throw "窗口尺寸异常：$w x $h" }
    $bmp = New-Object System.Drawing.Bitmap $w, $h
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $hdc = $g.GetHdc()
    $ok = [WbWin]::PrintWindow($hwnd, $hdc, 2)
    $g.ReleaseHdc($hdc)
    $g.Dispose()
    $bmp.Save($path)
    $bmp.Dispose()
    if (-not $ok) { Write-Warning "PrintWindow 失败：$path" }
  }

  Save-Shot $shotBefore

  # WM_MOUSEWHEEL 直接投递给目标窗口：lParam 是屏幕坐标，wParam 高 16 位是滚动量。
  # 不走 SendInput，是因为它只发给前台窗口，而前台很可能是用户的编辑器；
  # 强行抢前台会被 Windows 拒绝（SetForegroundWindow 返回 true 但什么也没发生），
  # 于是滚轮全发给了别的窗口，采到的是「应用只在后台 tick 重绘」的假数据。
  $wheelPoint = [IntPtr][int64]([int64]$cursorY -shl 16 -bor ([int64]$cursorX -band 0xFFFF))
  $wheelData = [IntPtr][int64]([uint32]4294967176 -shl 16)   # -120 << 16
  $interval = 1000.0 / [Math]::Max(1, $WheelPerSecond)
  $ticks = [int]($ScrollSeconds * $WheelPerSecond)
  $sent = 0
  Write-Host "开始滚动（$ScrollSeconds 秒，目标 $WheelPerSecond 格/秒）…"
  $clock = [System.Diagnostics.Stopwatch]::StartNew()
  for ($i = 0; $i -lt $ticks; $i++) {
    # 按绝对截止时间补齐，而不是「发一次睡一下」：`Start-Sleep` 的粒度和调度抖动
    # 会把 48ms 睡成 65ms、偶尔 80ms（实测），帧间隔里就凭空多出一堆假慢帧。
    $due = ($i + 1) * $interval
    while ($clock.Elapsed.TotalMilliseconds -lt ($due - 2.0)) {
      [System.Threading.Thread]::Sleep(1)
    }
    while ($clock.Elapsed.TotalMilliseconds -lt $due) {
      $spin = $spin + 1
    }
    [WbWin]::PostMessage($hwnd, 0x020A, $wheelData, $wheelPoint) | Out-Null
    $sent++
  }
  $clock.Stop()
  # Start-Sleep 的实际精度受系统定时器影响，名义节奏和实际能差一倍；
  # 把实测节奏交给分析脚本，才能把「等输入」和「真偏慢」分开。
  $actualHz = $sent / [Math]::Max(0.001, $clock.Elapsed.TotalSeconds)
  $actualMs = [int](1000 / [Math]::Max(0.001, $actualHz))
  Start-Sleep -Milliseconds 600
  Save-Shot $shotAfter
  Write-Host (
    "滚动结束（{0} 格 / {1:N2} 秒，实测约 {2:N0} 格/秒，间隔约 {3}ms），停止应用…" -f
    $sent, $clock.Elapsed.TotalSeconds, $actualHz, $actualMs
  )
}
finally {
  if ($proc -and -not $proc.HasExited) {
    Stop-Process -Id $proc.Id -Force
  }
  # 只杀本次运行新出现的守护进程，用户自己开着的实例与它拉起的守护进程不动。
  Get-Process wb-gluon -ErrorAction SilentlyContinue |
    Where-Object { $gluonBefore -notcontains $_.Id } |
    ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }
}

Write-Host ""
Write-Host "分析帧日志："
# 尾部剔 0.9 秒：滚动停后有 600ms 等待 + 截图，这段时间基本没有渲染。
python (Join-Path $PSScriptRoot "analyze_frames.py") $frameLog --last-seconds $ScrollSeconds --input-ms $actualMs --trim-tail-seconds 0.9
Write-Host ""
Write-Host "滚动前后截图（对比确认确实滚动了，而不是停在原位重绘）："
Write-Host "  $shotBefore"
Write-Host "  $shotAfter"