<#
.SYNOPSIS
    Side-by-side external benchmark harness for ProcessLens Native (egui/wgpu) vs Tauri (WebView2).

.DESCRIPTION
    Matches the external measurement methodology of docs/phase1.1/PERFORMANCE_REPORT.md:
    - Walks Win32_Process parent links from each launched root PID to capture full process trees.
    - Reads Get-Process WorkingSet64, PrivateMemorySize64, TotalProcessorTime, Threads.Count, HandleCount.
    - Computes CPU % across all logical cores over a 30 s steady-state window after warmup.
    - Consumes processlens-native.exe (--diagnostics, --bench-exit-after, --mock) and Tauri processlens.exe.
    - Temporarily configures %APPDATA%\app.processlens.desktop\settings.json (UTF-8 without BOM) and
      always restores the original file on exit.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\scripts\bench-native-vs-tauri.ps1
#>
[CmdletBinding()]
param(
    [string]$NativeExe = "",
    [string]$TauriExe = "",
    [int]$WindowSeconds = 30,
    [int]$WarmupSeconds = 3,
    [int]$ColdStartRuns = 5,
    [string]$OutputJson = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RepoRoot = Split-Path -Parent $ScriptDir

if ([string]::IsNullOrWhiteSpace($NativeExe)) {
    $NativeExe = Join-Path $RepoRoot "target\release\processlens-native.exe"
}
if ([string]::IsNullOrWhiteSpace($TauriExe)) {
    $worktreeTauri = Join-Path $RepoRoot "target\release\processlens.exe"
    $mainRepoTauri = [System.IO.Path]::GetFullPath((Join-Path $RepoRoot "..\..\target\release\processlens.exe"))
    if (Test-Path $worktreeTauri) {
        $TauriExe = $worktreeTauri
    } elseif (Test-Path $mainRepoTauri) {
        $TauriExe = $mainRepoTauri
    } else {
        $TauriExe = $worktreeTauri
    }
}

if (-not (Test-Path $NativeExe)) {
    throw "Native release binary not found at: $NativeExe (run: cargo build -p processlens-native --release)"
}
$HasTauri = Test-Path $TauriExe

$Utf8NoBom = [System.Text.UTF8Encoding]::new($false)
$SettingsDir = Join-Path $env:APPDATA "app.processlens.desktop"
$SettingsPath = Join-Path $SettingsDir "settings.json"
$HadSettingsFile = Test-Path $SettingsPath
$OriginalSettings = $null
if ($HadSettingsFile) {
    $OriginalSettings = [System.IO.File]::ReadAllText($SettingsPath)
}

function Set-BenchmarkSettings {
    param(
        [Nullable[int]]$RefreshIntervalMs,
        [bool]$StartPaused
    )
    if (-not (Test-Path $SettingsDir)) {
        New-Item -ItemType Directory -Path $SettingsDir -Force | Out-Null
    }
    $intervalJson = if ($null -eq $RefreshIntervalMs) { "null" } else { "$RefreshIntervalMs" }
    $pausedJson = if ($StartPaused) { "true" } else { "false" }
    $json = @"
{
  "theme": "dark",
  "density": "compact",
  "reduceMotion": false,
  "refreshIntervalMs": $intervalJson,
  "startPaused": $pausedJson,
  "ancestorDepth": 5,
  "showExitedChildren": true,
  "hideSensitiveValues": false
}
"@
    [System.IO.File]::WriteAllText($SettingsPath, $json, $Utf8NoBom)
}

function Restore-BenchmarkSettings {
    if ($HadSettingsFile) {
        if (-not (Test-Path $SettingsDir)) {
            New-Item -ItemType Directory -Path $SettingsDir -Force | Out-Null
        }
        [System.IO.File]::WriteAllText($SettingsPath, $OriginalSettings, $Utf8NoBom)
    } elseif (Test-Path $SettingsPath) {
        Remove-Item $SettingsPath -Force -ErrorAction SilentlyContinue
    }
}

function Get-ProcessTreePids {
    param([int]$RootPid)
    $all = Get-CimInstance Win32_Process -ErrorAction SilentlyContinue
    $byParent = @{}
    foreach ($proc in $all) {
        $ppid = [int]$proc.ParentProcessId
        if (-not $byParent.ContainsKey($ppid)) {
            $byParent[$ppid] = New-Object System.Collections.Generic.List[int]
        }
        $byParent[$ppid].Add([int]$proc.ProcessId)
    }
    $visited = New-Object System.Collections.Generic.HashSet[int]
    $result = New-Object System.Collections.Generic.List[int]
    $queue = New-Object System.Collections.Generic.Queue[int]
    $queue.Enqueue($RootPid)
    while ($queue.Count -gt 0) {
        $cur = $queue.Dequeue()
        if ($visited.Add($cur)) {
            $result.Add($cur)
            if ($byParent.ContainsKey($cur)) {
                foreach ($child in $byParent[$cur]) {
                    $queue.Enqueue($child)
                }
            }
        }
    }
    return $result
}

function Get-TreeSnapshot {
    param([int]$RootPid)
    $pids = @(Get-ProcessTreePids -RootPid $RootPid)
    $entries = @{}
    $ts = [DateTime]::UtcNow
    $procs = Get-Process -Id $pids -ErrorAction SilentlyContinue
    foreach ($p in $procs) {
        try {
            $cpuSec = $p.TotalProcessorTime.TotalSeconds
            $wsBytes = [double]$p.WorkingSet64
            $privBytes = [double]$p.PrivateMemorySize64
            $threads = [int]$p.Threads.Count
            $handles = [int]$p.HandleCount
            $entries[$p.Id] = [PSCustomObject]@{
                Id         = $p.Id
                Name       = $p.ProcessName
                IsRoot     = ($p.Id -eq $RootPid)
                CpuSeconds = $cpuSec
                WsBytes    = $wsBytes
                PrivBytes  = $privBytes
                Threads    = $threads
                Handles    = $handles
            }
        } catch {
            # Process may have exited mid-query.
        }
    }
    return [PSCustomObject]@{
        TimestampUtc = $ts
        Entries      = $entries
    }
}

function Stop-ProcessTree {
    param([int]$RootPid)
    $pids = @(Get-ProcessTreePids -RootPid $RootPid)
    # Stop children first, then root.
    [array]::Reverse($pids)
    foreach ($procId in $pids) {
        Stop-Process -Id $procId -Force -ErrorAction SilentlyContinue
    }
}

function Compute-TreeSummary {
    param(
        [object]$Snap1,
        [object]$Snap2,
        [int]$LogicalProcessors
    )
    $elapsedSec = ($Snap2.TimestampUtc - $Snap1.TimestampUtc).TotalSeconds
    if ($elapsedSec -le 0) { $elapsedSec = 0.001 }

    $rootCpuDelta = 0.0
    $childCpuDelta = 0.0
    $rootCount = 0
    $childCount = 0
    $rootWs = 0.0
    $childWs = 0.0
    $rootPriv = 0.0
    $childPriv = 0.0
    $totalThreads = 0
    $totalHandles = 0
    $newChildPids = 0
    $exitedChildPids = 0

    foreach ($k in $Snap1.Entries.Keys) {
        if (-not $Snap2.Entries.ContainsKey($k)) {
            $exitedChildPids++
        }
    }

    foreach ($k in $Snap2.Entries.Keys) {
        $e2 = $Snap2.Entries[$k]
        $delta = 0.0
        if ($Snap1.Entries.ContainsKey($k)) {
            $delta = [Math]::Max(0.0, ($e2.CpuSeconds - $Snap1.Entries[$k].CpuSeconds))
        } else {
            $delta = $e2.CpuSeconds
            $newChildPids++
        }

        $totalThreads += $e2.Threads
        $totalHandles += $e2.Handles

        if ($e2.IsRoot) {
            $rootCount++
            $rootCpuDelta += $delta
            $rootWs += $e2.WsBytes
            $rootPriv += $e2.PrivBytes
        } else {
            $childCount++
            $childCpuDelta += $delta
            $childWs += $e2.WsBytes
            $childPriv += $e2.PrivBytes
        }
    }

    $totalCpuDelta = $rootCpuDelta + $childCpuDelta
    $totalCpuPct = ($totalCpuDelta / $elapsedSec / $LogicalProcessors) * 100.0
    $rootCpuPct = ($rootCpuDelta / $elapsedSec / $LogicalProcessors) * 100.0
    $childCpuPct = ($childCpuDelta / $elapsedSec / $LogicalProcessors) * 100.0

    return [PSCustomObject]@{
        ElapsedSeconds  = [Math]::Round($elapsedSec, 2)
        ProcessCount    = $rootCount + $childCount
        RootCount       = $rootCount
        ChildCount      = $childCount
        TotalCpuSeconds = [Math]::Round($totalCpuDelta, 4)
        TotalCpuPercent = [Math]::Round($totalCpuPct, 3)
        RootCpuSeconds  = [Math]::Round($rootCpuDelta, 4)
        RootCpuPercent  = [Math]::Round($rootCpuPct, 3)
        ChildCpuSeconds = [Math]::Round($childCpuDelta, 4)
        ChildCpuPercent = [Math]::Round($childCpuPct, 3)
        TotalWsMb       = [Math]::Round(($rootWs + $childWs) / 1MB, 2)
        RootWsMb        = [Math]::Round($rootWs / 1MB, 2)
        ChildWsMb       = [Math]::Round($childWs / 1MB, 2)
        TotalPrivMb     = [Math]::Round(($rootPriv + $childPriv) / 1MB, 2)
        RootPrivMb      = [Math]::Round($rootPriv / 1MB, 2)
        ChildPrivMb     = [Math]::Round($childPriv / 1MB, 2)
        Threads         = $totalThreads
        Handles         = $totalHandles
        NewChildren     = $newChildPids
        ExitedChildren  = $exitedChildPids
    }
}

function Parse-NativeDiagnosticsLine {
    param([string]$Line)
    if ($Line -match 'ProcessLens diagnostics \[([^\]]+)\]: cold_start_ms=([0-9.]+) adapter="([^"]+)" processes=(\d+) repaints=(\d+) ticks=(\d+) polls=(\d+) last_sample_us=(\d+) worker_skipped=(\d+)') {
        return [PSCustomObject]@{
            Phase          = $Matches[1]
            ColdStartMs    = [double]$Matches[2]
            Adapter        = $Matches[3]
            Processes      = [int]$Matches[4]
            Repaints       = [int64]$Matches[5]
            Ticks          = [int64]$Matches[6]
            Polls          = [int64]$Matches[7]
            LastSampleUs   = [int64]$Matches[8]
            WorkerSkipped  = [int64]$Matches[9]
        }
    }
    return $null
}

function Parse-NativeStderr {
    param([string]$ErrPath)
    $parsed = @{}
    if (Test-Path $ErrPath) {
        $lines = Get-Content $ErrPath -ErrorAction SilentlyContinue
        foreach ($line in $lines) {
            $d = Parse-NativeDiagnosticsLine -Line $line
            if ($null -ne $d) {
                $parsed[$d.Phase] = $d
            }
        }
    }
    return $parsed
}

function Get-Stats {
    param([double[]]$Values)
    if ($null -eq $Values -or $Values.Count -eq 0) {
        return $null
    }
    $sorted = @($Values | Sort-Object)
    $n = $sorted.Count
    $median = if ($n % 2 -eq 1) {
        $sorted[[int][Math]::Floor($n / 2)]
    } else {
        ($sorted[($n / 2) - 1] + $sorted[$n / 2]) / 2.0
    }
    $p95Idx = [Math]::Min($n - 1, [int][Math]::Ceiling(0.95 * $n) - 1)
    $mean = ($sorted | Measure-Object -Average).Average
    return [PSCustomObject]@{
        Values = @($Values | ForEach-Object { [Math]::Round($_, 2) })
        Min    = [Math]::Round($sorted[0], 2)
        Median = [Math]::Round($median, 2)
        P95    = [Math]::Round($sorted[$p95Idx], 2)
        Max    = [Math]::Round($sorted[$n - 1], 2)
        Mean   = [Math]::Round($mean, 2)
    }
}

function Measure-NativeWindowScenario {
    param(
        [string]$Label,
        [string[]]$ExtraArgs,
        [int]$WarmupSec,
        [int]$WindowSec,
        [int]$LogicalProcessors
    )
    $exitSec = $WarmupSec + $WindowSec + 2
    $errFile = [System.IO.Path]::GetTempFileName()
    $proc = $null
    try {
        $argList = @("--diagnostics", "--bench-exit-after=$exitSec") + $ExtraArgs
        $proc = Start-Process -FilePath $NativeExe -ArgumentList $argList -PassThru -RedirectStandardError $errFile
        Start-Sleep -Seconds $WarmupSec
        $snap1 = Get-TreeSnapshot -RootPid $proc.Id
        Start-Sleep -Seconds $WindowSec
        $snap2 = Get-TreeSnapshot -RootPid $proc.Id
        $null = $proc.WaitForExit(15000)
        $tree = Compute-TreeSummary -Snap1 $snap1 -Snap2 $snap2 -LogicalProcessors $LogicalProcessors
        $diag = Parse-NativeStderr -ErrPath $errFile
        return [PSCustomObject]@{
            Label = $Label
            Tree  = $tree
            FirstFrame = $diag["first_populated_frame"]
            ExitDiag   = $diag["exit"]
        }
    } finally {
        if ($null -ne $proc -and -not $proc.HasExited) {
            Stop-ProcessTree -RootPid $proc.Id
        }
        Remove-Item $errFile -Force -ErrorAction SilentlyContinue
    }
}

function Measure-TauriWindowScenario {
    param(
        [string]$Label,
        [int]$WarmupSec,
        [int]$WindowSec,
        [int]$LogicalProcessors
    )
    $proc = Start-Process -FilePath $TauriExe -PassThru
    try {
        Start-Sleep -Seconds $WarmupSec
        $snap1 = Get-TreeSnapshot -RootPid $proc.Id
        Start-Sleep -Seconds $WindowSec
        $snap2 = Get-TreeSnapshot -RootPid $proc.Id
        $tree = Compute-TreeSummary -Snap1 $snap1 -Snap2 $snap2 -LogicalProcessors $LogicalProcessors
        return [PSCustomObject]@{
            Label = $Label
            Tree  = $tree
        }
    } finally {
        Stop-ProcessTree -RootPid $proc.Id
        Start-Sleep -Milliseconds 500
    }
}

# Collect hardware metadata
$cs = Get-CimInstance Win32_ComputerSystem
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$os = Get-CimInstance Win32_OperatingSystem
$gpus = @(Get-CimInstance Win32_VideoController | ForEach-Object { "$($_.Name) (driver $($_.DriverVersion))" })
$logicalCores = [int]$cpu.NumberOfLogicalProcessors
$nativeInfo = Get-Item $NativeExe
$tauriInfo = if ($HasTauri) { Get-Item $TauriExe } else { $null }

Write-Host "=== ProcessLens Benchmark Harness ===" -ForegroundColor Cyan
Write-Host "OS:      $($os.Caption) ($($os.Version), $($os.OSArchitecture))"
Write-Host "CPU:     $($cpu.Name) ($($cpu.NumberOfCores) cores / $logicalCores logical)"
Write-Host "RAM:     $([Math]::Round($cs.TotalPhysicalMemory / 1GB, 2)) GB"
Write-Host "GPU:     $($gpus -join '; ')"
Write-Host "Native:  $($nativeInfo.FullName) ($($nativeInfo.Length) bytes)"
if ($HasTauri) {
    Write-Host "Tauri:   $($tauriInfo.FullName) ($($tauriInfo.Length) bytes)"
} else {
    Write-Host "Tauri:   NOT FOUND at $TauriExe (skipping live Tauri measurements)" -ForegroundColor Yellow
}
Write-Host ""

try {
    # ------------------------------------------------------------------
    # Scenario 1: Cold start (median of N runs) under 1,000 ms live config
    # ------------------------------------------------------------------
    Write-Host "[1/5] Cold start ($ColdStartRuns runs each)..." -ForegroundColor Green
    Set-BenchmarkSettings -RefreshIntervalMs 1000 -StartPaused $false

    $nativeColdRuns = @()
    $nativeSampleUs = @()
    $nativeAdapter = ""
    $nativeProcCount = 0

    for ($i = 1; $i -le $ColdStartRuns; $i++) {
        $errFile = [System.IO.Path]::GetTempFileName()
        $proc = $null
        try {
            $proc = Start-Process -FilePath $NativeExe -ArgumentList "--diagnostics", "--bench-exit-after=3" -PassThru -RedirectStandardError $errFile
            $null = $proc.WaitForExit(15000)
            $diag = Parse-NativeStderr -ErrPath $errFile
            $first = $diag["first_populated_frame"]
            if ($null -ne $first) {
                $nativeColdRuns += $first.ColdStartMs
                $nativeSampleUs += $first.LastSampleUs
                $nativeAdapter = $first.Adapter
                $nativeProcCount = $first.Processes
            }
            if ($null -ne $diag["exit"]) {
                $nativeSampleUs += $diag["exit"].LastSampleUs
            }
        } finally {
            if ($null -ne $proc -and -not $proc.HasExited) {
                Stop-ProcessTree -RootPid $proc.Id
            }
            Remove-Item $errFile -Force -ErrorAction SilentlyContinue
        }
        Start-Sleep -Milliseconds 300
    }
    $nativeColdStats = Get-Stats -Values $nativeColdRuns
    $nativeSampleMsStats = Get-Stats -Values ($nativeSampleUs | ForEach-Object { $_ / 1000.0 })

    $tauriHwndStats = $null
    if ($HasTauri) {
        $tauriHwndMs = @()
        for ($i = 1; $i -le $ColdStartRuns; $i++) {
            $sw = [System.Diagnostics.Stopwatch]::StartNew()
            $proc = Start-Process -FilePath $TauriExe -PassThru
            try {
                while ($sw.Elapsed.TotalSeconds -lt 15) {
                    $proc.Refresh()
                    if ($proc.MainWindowHandle -ne [IntPtr]::Zero) {
                        break
                    }
                    Start-Sleep -Milliseconds 10
                }
                $sw.Stop()
                $tauriHwndMs += $sw.Elapsed.TotalMilliseconds
            } finally {
                Stop-ProcessTree -RootPid $proc.Id
                Start-Sleep -Milliseconds 500
            }
        }
        $tauriHwndStats = Get-Stats -Values $tauriHwndMs
    }

    # ------------------------------------------------------------------
    # Scenario 2: Live 1,000 ms (30 s window)
    # ------------------------------------------------------------------
    Write-Host "[2/5] Live 1,000 ms ($WindowSeconds s window)..." -ForegroundColor Green
    Set-BenchmarkSettings -RefreshIntervalMs 1000 -StartPaused $false
    $nativeLive1000 = Measure-NativeWindowScenario -Label "Live 1000ms" -ExtraArgs @() -WarmupSec $WarmupSeconds -WindowSec $WindowSeconds -LogicalProcessors $logicalCores
    $tauriLive1000 = if ($HasTauri) { Measure-TauriWindowScenario -Label "Live 1000ms" -WarmupSec $WarmupSeconds -WindowSec $WindowSeconds -LogicalProcessors $logicalCores } else { $null }

    # ------------------------------------------------------------------
    # Scenario 3: High-rate live stress @ 500 ms (30 s window)
    # ------------------------------------------------------------------
    Write-Host "[3/5] Live 500 ms stress ($WindowSeconds s window)..." -ForegroundColor Green
    Set-BenchmarkSettings -RefreshIntervalMs 500 -StartPaused $false
    $nativeLive500 = Measure-NativeWindowScenario -Label "Live 500ms" -ExtraArgs @() -WarmupSec $WarmupSeconds -WindowSec $WindowSeconds -LogicalProcessors $logicalCores
    $tauriLive500 = if ($HasTauri) { Measure-TauriWindowScenario -Label "Live 500ms" -WarmupSec $WarmupSeconds -WindowSec $WindowSeconds -LogicalProcessors $logicalCores } else { $null }

    # ------------------------------------------------------------------
    # Scenario 4: Paused idle (30 s window + 4 s startup-burst baseline)
    # ------------------------------------------------------------------
    Write-Host "[4/5] Paused idle ($WindowSeconds s window + 4 s startup check)..." -ForegroundColor Green
    Set-BenchmarkSettings -RefreshIntervalMs $null -StartPaused $true

    # Short 4s baseline to separate initial window-activation repaints from steady-state idle
    $pausedShortErr = [System.IO.Path]::GetTempFileName()
    $pausedShortExit = $null
    $pShort = $null
    try {
        $pShort = Start-Process -FilePath $NativeExe -ArgumentList "--diagnostics", "--bench-exit-after=4" -PassThru -RedirectStandardError $pausedShortErr
        $null = $pShort.WaitForExit(15000)
        $pausedShortDiag = Parse-NativeStderr -ErrPath $pausedShortErr
        $pausedShortExit = $pausedShortDiag["exit"]
    } finally {
        if ($null -ne $pShort -and -not $pShort.HasExited) {
            Stop-ProcessTree -RootPid $pShort.Id
        }
        Remove-Item $pausedShortErr -Force -ErrorAction SilentlyContinue
    }

    $nativePaused = Measure-NativeWindowScenario -Label "Paused idle" -ExtraArgs @() -WarmupSec $WarmupSeconds -WindowSec $WindowSeconds -LogicalProcessors $logicalCores
    $tauriPaused = if ($HasTauri) { Measure-TauriWindowScenario -Label "Paused idle" -WarmupSec $WarmupSeconds -WindowSec $WindowSeconds -LogicalProcessors $logicalCores } else { $null }

    # ------------------------------------------------------------------
    # Scenario 5: --mock diagnostics (10 s window)
    # ------------------------------------------------------------------
    Write-Host "[5/5] --mock diagnostics (10 s window)..." -ForegroundColor Green
    Set-BenchmarkSettings -RefreshIntervalMs 1000 -StartPaused $false
    $nativeMock = Measure-NativeWindowScenario -Label "Mock 1000ms" -ExtraArgs @("--mock") -WarmupSec 2 -WindowSec 8 -LogicalProcessors $logicalCores

    $report = [PSCustomObject]@{
        TimestampUtc = [DateTime]::UtcNow.ToString("o")
        Hardware = [PSCustomObject]@{
            Os                = "$($os.Caption) $($os.Version) $($os.OSArchitecture)"
            Cpu               = $cpu.Name
            PhysicalCores     = [int]$cpu.NumberOfCores
            LogicalProcessors = $logicalCores
            RamGb             = [Math]::Round($cs.TotalPhysicalMemory / 1GB, 2)
            Gpu               = $gpus
        }
        Binaries = [PSCustomObject]@{
            NativePath  = $nativeInfo.FullName
            NativeBytes = $nativeInfo.Length
            TauriPath   = if ($HasTauri) { $tauriInfo.FullName } else { $null }
            TauriBytes  = if ($HasTauri) { $tauriInfo.Length } else { $null }
        }
        Config = [PSCustomObject]@{
            WarmupSeconds  = $WarmupSeconds
            WindowSeconds  = $WindowSeconds
            ColdStartRuns  = $ColdStartRuns
        }
        ColdStart = [PSCustomObject]@{
            NativeFirstPopulatedFrameMs = $nativeColdStats
            NativeAdapter               = $nativeAdapter
            NativeProcessCountObserved  = $nativeProcCount
            NativeSamplerSampleMs       = $nativeSampleMsStats
            TauriWindowHwndReadyMs      = $tauriHwndStats
        }
        Live1000ms = [PSCustomObject]@{
            Native = $nativeLive1000
            Tauri  = $tauriLive1000
        }
        Live500ms = [PSCustomObject]@{
            Native = $nativeLive500
            Tauri  = $tauriLive500
        }
        PausedIdle = [PSCustomObject]@{
            Native4sBaseline = $pausedShortExit
            Native           = $nativePaused
            Tauri            = $tauriPaused
        }
        Mock1000ms = $nativeMock
        Notes = @(
            "DemoMockInspector (--mock) populates ~30 deterministic processes, not 1,000 rows.",
            "Continuous 1,000-row table scroll and 120-node graph pan/zoom p50/p95 frame times have no automated CLI driver in either binary."
        )
    }

    if (-not [string]::IsNullOrWhiteSpace($OutputJson)) {
        $outDir = Split-Path -Parent $OutputJson
        if (-not [string]::IsNullOrWhiteSpace($outDir) -and -not (Test-Path $outDir)) {
            New-Item -ItemType Directory -Path $outDir -Force | Out-Null
        }
        [System.IO.File]::WriteAllText($OutputJson, ($report | ConvertTo-Json -Depth 8), $Utf8NoBom)
        Write-Host "Saved JSON results to $OutputJson" -ForegroundColor Cyan
    }

    Write-Host ""
    Write-Host "=== Summary ===" -ForegroundColor Cyan
    Write-Host ("Native cold start (first_populated_frame): median={0} ms (min={1}, p95={2}, max={3}) | adapter={4}" -f $nativeColdStats.Median, $nativeColdStats.Min, $nativeColdStats.P95, $nativeColdStats.Max, $nativeAdapter)
    Write-Host ("Native sampler last_sample_ms (cold+exit): median={0} ms (min={1}, max={2})" -f $nativeSampleMsStats.Median, $nativeSampleMsStats.Min, $nativeSampleMsStats.Max)
    if ($HasTauri) {
        Write-Host ("Tauri window HWND ready (proxy only): median={0} ms" -f $tauriHwndStats.Median)
    }
    Write-Host ("Native Live 1000ms: procs={0}, WS={1} MB, Priv={2} MB, CPU={3}%, threads={4}, handles={5}, repaints={6}, ticks={7}, polls={8}" -f `
        $nativeLive1000.Tree.ProcessCount, $nativeLive1000.Tree.TotalWsMb, $nativeLive1000.Tree.TotalPrivMb, $nativeLive1000.Tree.TotalCpuPercent, $nativeLive1000.Tree.Threads, $nativeLive1000.Tree.Handles, `
        $nativeLive1000.ExitDiag.Repaints, $nativeLive1000.ExitDiag.Ticks, $nativeLive1000.ExitDiag.Polls)
    if ($HasTauri) {
        Write-Host ("Tauri  Live 1000ms: procs={0}, WS={1} MB, Priv={2} MB, CPU={3}%, threads={4}, handles={5}" -f `
            $tauriLive1000.Tree.ProcessCount, $tauriLive1000.Tree.TotalWsMb, $tauriLive1000.Tree.TotalPrivMb, $tauriLive1000.Tree.TotalCpuPercent, $tauriLive1000.Tree.Threads, $tauriLive1000.Tree.Handles)
    }
    Write-Host ("Native Live 500ms:  procs={0}, WS={1} MB, Priv={2} MB, CPU={3}%, threads={4}, handles={5}, repaints={6}, ticks={7}, polls={8}" -f `
        $nativeLive500.Tree.ProcessCount, $nativeLive500.Tree.TotalWsMb, $nativeLive500.Tree.TotalPrivMb, $nativeLive500.Tree.TotalCpuPercent, $nativeLive500.Tree.Threads, $nativeLive500.Tree.Handles, `
        $nativeLive500.ExitDiag.Repaints, $nativeLive500.ExitDiag.Ticks, $nativeLive500.ExitDiag.Polls)
    if ($HasTauri) {
        Write-Host ("Tauri  Live 500ms:  procs={0}, WS={1} MB, Priv={2} MB, CPU={3}%, threads={4}, handles={5}" -f `
            $tauriLive500.Tree.ProcessCount, $tauriLive500.Tree.TotalWsMb, $tauriLive500.Tree.TotalPrivMb, $tauriLive500.Tree.TotalCpuPercent, $tauriLive500.Tree.Threads, $tauriLive500.Tree.Handles)
    }
    Write-Host ("Native Paused idle: procs={0}, WS={1} MB, Priv={2} MB, CPU={3}%, repaints(4s)={4}, repaints(35s)={5}, ticks={6}, polls={7}" -f `
        $nativePaused.Tree.ProcessCount, $nativePaused.Tree.TotalWsMb, $nativePaused.Tree.TotalPrivMb, $nativePaused.Tree.TotalCpuPercent, `
        $pausedShortExit.Repaints, $nativePaused.ExitDiag.Repaints, $nativePaused.ExitDiag.Ticks, $nativePaused.ExitDiag.Polls)
    if ($HasTauri) {
        Write-Host ("Tauri  Paused idle: procs={0}, WS={1} MB, Priv={2} MB, CPU={3}%, threads={4}, handles={5}" -f `
            $tauriPaused.Tree.ProcessCount, $tauriPaused.Tree.TotalWsMb, $tauriPaused.Tree.TotalPrivMb, $tauriPaused.Tree.TotalCpuPercent, $tauriPaused.Tree.Threads, $tauriPaused.Tree.Handles)
    }
} finally {
    Restore-BenchmarkSettings
}
