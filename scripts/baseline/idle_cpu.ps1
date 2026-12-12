param(
  # 基线数据目录（先用 `cargo run -p wb-store --example seed_baseline -- <dir>` 生成）
  [string]$DataDir = "$env:TEMP\wb-baseline",
  [string]$Exe = "target\release\my-workbench.exe",
  # 采样时长：默认 60 秒，对齐 §5 的「静止 60 秒空载 CPU」
  [int]$Seconds = 60,
  # 启动后先等它把首帧、工作区扫描、守护进程拉起都做完
  [int]$Warmup = 12
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $Exe)) {
  throw "找不到 $Exe；先构建 release：cargo build --release --bin my-workbench"
}
if (-not (Test-Path $DataDir)) {
  throw "找不到数据目录 $DataDir；先生成：cargo run -p wb-store --example seed_baseline -- $DataDir"
}

$exePath = (Resolve-Path $Exe).Path
$dataPath = (Resolve-Path $DataDir).Path
$env:WB_DATA_DIR = $dataPath

Write-Host "启动 $exePath（WB_DATA_DIR=$dataPath），预热 $Warmup 秒…"
$proc = Start-Process -FilePath $exePath -PassThru
try {
  Start-Sleep -Seconds $Warmup
  $p = Get-Process -Id $proc.Id
  $cores = [Environment]::ProcessorCount

  $prev = $p.TotalProcessorTime.TotalSeconds
  $startCpu = $prev
  $perSecond = @()
  Write-Host "采样 $Seconds 秒（每秒刷新一次，只计主进程；wb-gluon 守护进程单独算）…"
  for ($i = 0; $i -lt $Seconds; $i++) {
    Start-Sleep -Seconds 1
    $p.Refresh()
    $now = $p.TotalProcessorTime.TotalSeconds
    $perSecond += ($now - $prev) / 1.0 * 100.0 / $cores
    $prev = $now
  }
  $totalCpu = $prev - $startCpu

  $sorted = $perSecond | Sort-Object
  $p95 = $sorted[[Math]::Min($sorted.Count - 1, [int][Math]::Floor($sorted.Count * 0.95))]
  $mean = ($perSecond | Measure-Object -Average).Average
  $max = ($perSecond | Measure-Object -Maximum).Maximum
  # 单核口径：60 秒里用了多少「一个核」的百分比，与任务管理器默认视图一致。
  $singleCore = $totalCpu / $Seconds * 100.0

  $result = [ordered]@{
    scenario        = "idle"
    tasks           = 5000
    notifications   = 1000
    seconds         = $Seconds
    logical_cores   = $cores
    cpu_seconds     = [math]::Round($totalCpu, 3)
    mean_percent    = [math]::Round($mean, 2)
    p95_percent     = [math]::Round($p95, 2)
    max_percent     = [math]::Round($max, 2)
    single_core_pct = [math]::Round($singleCore, 2)
  }
  $json = $result | ConvertTo-Json
  Write-Host ""
  Write-Host $json
  $outFile = Join-Path $dataPath "idle-cpu.json"
  $json | Set-Content -Path $outFile -Encoding UTF8
  Write-Host ""
  Write-Host "已写入 $outFile"
  if ($mean -lt 2.0) {
    Write-Host "目标（整机口径 <2%）达成。整机口径=单核口径/逻辑核数：$([math]::Round($singleCore / $cores, 2))%"
  } else {
    Write-Host "目标（整机口径 <2%）未达成，看上面的 p95/max 与日志定位。"
  }
}
finally {
  if ($proc -and -not $proc.HasExited) {
    Stop-Process -Id $proc.Id -Force
  }
}