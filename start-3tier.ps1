<#
.SYNOPSIS
    llm-desktop v2.6.2 3-Tier 完全自作ローカル LLM 起動スクリプト（RTX 2080 Ti 11GB 実測最適化版）
    Tier 1: 主力 9B (MiMo-9B-Ablit-ORPO-imatrix-Q6_K) on http://127.0.0.1:1235 (既定 32,768 ctx / -np 1 / Q8_0 KV)
    Tier 2: 自作 126M v2 ルーター (scratch-qwen3-126m-v2-sft-f16) on http://127.0.0.1:1236 (2,048 ctx / -np 1)
    Tier 3: llm-desktop.exe (Tauri 2 GUI)

.DESCRIPTION
    RTX 2080 Ti (11,264 MiB) 実測黄金配分:
    - 通常テキスト 3 層 (GPU ルーター, 32,768 ctx): 使用 8,808 MiB / 空き 2,220 MiB (ルーター中央値 18.6 ms)
    - Vision + CPU ルーター (-WithVision -CpuRouter, 32,768 ctx): 使用 ~9,467 MiB / 空き ~1,561 MiB (ルーター VRAM 0 MiB / 中央値 73.5 ms)
    - Vision + GPU ルーター (-WithVision, 自動 24,576 ctx): 使用 ~9,758 MiB / 空き ~1,270 MiB

.PARAMETER CpuRouter
    126M ルーターを完全 CPU (-ngl 0 --device none) で起動し、GPU VRAM 増分 0 MiB（中央値 73.5 ms）で主力 9B + Vision へ VRAM を温存する。

.PARAMETER WithVision
    主力 9B に Vision 用 mmproj (mmproj-MiMo-9B-Abliterated-F16.gguf) を追加ロードする。

.PARAMETER Stop
    記録済み PID ファイル (.3tier-pids.json) およびポート 1235 / 1236 リスナー照合により、本スクリプト管理下の llama-server.exe のみを安全停止する（他用途の llama-server は一切停止しない）。

.PARAMETER NoGui
    2 台の llama-server のみ起動し、llm-desktop.exe は起動しない。
#>
[CmdletBinding()]
param(
    [switch]$CpuRouter,
    [switch]$WithVision,
    [switch]$Stop,
    [switch]$NoGui,
    [int]$MainCtx = 32768,
    [string]$LlamaServer = "",
    [string]$MainModel = "",
    [string]$Mmproj = "",
    [string]$RouterModel = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
$pidFilePath = Join-Path $PSScriptRoot ".3tier-pids.json"

# Resolve paths from parameters -> environment variables -> PATH / standard user directories
if ([string]::IsNullOrWhiteSpace($LlamaServer)) {
    if (-not [string]::IsNullOrWhiteSpace($env:LLM_DESKTOP_LLAMA_SERVER)) {
        $LlamaServer = $env:LLM_DESKTOP_LLAMA_SERVER
    } else {
        $cmdHit = Get-Command llama-server.exe -ErrorAction SilentlyContinue
        if ($cmdHit) {
            $LlamaServer = $cmdHit.Source
        } else {
            $fallbackBin = Join-Path $env:USERPROFILE "tools\llama.cpp\bin\llama-server.exe"
            if (Test-Path -LiteralPath $fallbackBin) {
                $LlamaServer = $fallbackBin
            }
        }
    }
}
if ([string]::IsNullOrWhiteSpace($MainModel) -and -not [string]::IsNullOrWhiteSpace($env:LLM_DESKTOP_MAIN_MODEL)) {
    $MainModel = $env:LLM_DESKTOP_MAIN_MODEL
}
if ([string]::IsNullOrWhiteSpace($Mmproj) -and -not [string]::IsNullOrWhiteSpace($env:LLM_DESKTOP_MMPROJ)) {
    $Mmproj = $env:LLM_DESKTOP_MMPROJ
}
if ([string]::IsNullOrWhiteSpace($RouterModel) -and -not [string]::IsNullOrWhiteSpace($env:LLM_DESKTOP_ROUTER_MODEL)) {
    $RouterModel = $env:LLM_DESKTOP_ROUTER_MODEL
}

function Test-LlamaHealth {
    param([string]$Url)
    try {
        $resp = Invoke-WebRequest -Uri "$Url/health" -UseBasicParsing -TimeoutSec 2 -ErrorAction Stop
        return ($resp.StatusCode -eq 200)
    } catch {
        return $false
    }
}

function Show-VramStatus {
    $smi = Get-Command nvidia-smi -ErrorAction SilentlyContinue
    if (-not $smi) { return }
    try {
        $line = (& nvidia-smi --query-gpu=name,memory.used,memory.free,memory.total,temperature.gpu --format=csv,noheader,nounits | Select-Object -First 1)
        if ($line) {
            $parts = $line.Split(",") | ForEach-Object { $_.Trim() }
            if ($parts.Count -ge 5) {
                Write-Host ("[VRAM] {0}: Used {1} MiB / Free {2} MiB / Total {3} MiB ({4} C)" -f $parts[0], $parts[1], $parts[2], $parts[3], $parts[4]) -ForegroundColor Cyan
            }
        }
    } catch {
        # ignore nvidia-smi errors
    }
}

function Stop-ThreeTierServers {
    Write-Host "[3-Tier] Stopping managed llama-server.exe on ports 1235 / 1236 ..." -ForegroundColor Yellow
    $targetPids = New-Object "System.Collections.Generic.HashSet[int]"

    # 1) PID 状態ファイル (.3tier-pids.json) の記録対象を照合
    if (Test-Path -LiteralPath $pidFilePath) {
        try {
            $saved = Get-Content -LiteralPath $pidFilePath -Raw -Encoding UTF8 | ConvertFrom-Json
            foreach ($prop in @("routerPid", "mainPid")) {
                $val = $saved.$prop
                if ($null -ne $val -and [int]$val -gt 0) {
                    [void]$targetPids.Add([int]$val)
                }
            }
        } catch {
            # 破損時はポート/コマンドライン照合へフォールバック
        }
        Remove-Item -LiteralPath $pidFilePath -Force -ErrorAction SilentlyContinue
    }

    # 2) ポート 1235 / 1236 を実際に Listen している PID を追加（他ポートの llama-server は絶対に触らない）
    $listeners = Get-NetTCPConnection -LocalPort 1235, 1236 -State Listen -ErrorAction SilentlyContinue
    foreach ($conn in $listeners) {
        if ($conn.OwningProcess -gt 0) {
            [void]$targetPids.Add([int]$conn.OwningProcess)
        }
    }

    # 3) Win32_Process で Name='llama-server.exe' かつ --port 1235|1236 の一致を再確認してから停止
    $stopped = 0
    $cimProcs = Get-CimInstance Win32_Process -Filter "Name = 'llama-server.exe'" -ErrorAction SilentlyContinue
    foreach ($p in $cimProcs) {
        $procId = [int]$p.ProcessId
        $cmd = [string]$p.CommandLine
        $isPort1235Or1236 = ($cmd -match "--port\s+(1235|1236)\b")
        if ($isPort1235Or1236 -or $targetPids.Contains($procId)) {
            if ($isPort1235Or1236) {
                Write-Host ("  Stopping PID {0} ({1})" -f $procId, $Matches[0])
                Stop-Process -Id $procId -Force -ErrorAction SilentlyContinue
                $stopped++
            }
        }
    }

    if ($stopped -eq 0) {
        Write-Host "  No 3-Tier llama-server.exe (ports 1235/1236) running." -ForegroundColor DarkGray
    } else {
        Start-Sleep -Seconds 1
        Write-Host ("  Stopped {0} managed server process(es)." -f $stopped) -ForegroundColor Green
    }
    Show-VramStatus
}

if ($Stop) {
    Stop-ThreeTierServers
    exit 0
}

# Pre-flight path checks
if ([string]::IsNullOrWhiteSpace($LlamaServer) -or -not (Test-Path -LiteralPath $LlamaServer)) {
    throw "llama-server.exe not found. Pass -LlamaServer <path> or set `$env:LLM_DESKTOP_LLAMA_SERVER."
}
if ([string]::IsNullOrWhiteSpace($MainModel) -or -not (Test-Path -LiteralPath $MainModel)) {
    throw "Main GGUF model not found. Pass -MainModel <path> or set `$env:LLM_DESKTOP_MAIN_MODEL."
}
if ([string]::IsNullOrWhiteSpace($RouterModel) -or -not (Test-Path -LiteralPath $RouterModel)) {
    throw "Router GGUF model not found. Pass -RouterModel <path> or set `$env:LLM_DESKTOP_ROUTER_MODEL."
}
if ($WithVision -and ([string]::IsNullOrWhiteSpace($Mmproj) -or -not (Test-Path -LiteralPath $Mmproj))) {
    throw "Vision mmproj file not found. Pass -Mmproj <path> or set `$env:LLM_DESKTOP_MMPROJ."
}

# Vision + GPU ルーター併用時に MainCtx 未指定なら 1.2 GiB 以上の空き VRAM を確保する 24,576 ctx へ自動調整
if ($WithVision -and (-not $CpuRouter) -and (-not $PSBoundParameters.ContainsKey("MainCtx")) -and $MainCtx -gt 24576) {
    $MainCtx = 24576
    Write-Host "[Auto-Tune] -WithVision + GPU router: adjusted MainCtx to 24576 to keep >1.2 GiB free VRAM (use -WithVision -CpuRouter for full 32768 ctx)." -ForegroundColor Yellow
}

Write-Host "=== llm-desktop v2.6.2 3-Tier Local LLM Launcher ===" -ForegroundColor Green
Show-VramStatus

$mainUrl = "http://127.0.0.1:1235"
$routerUrl = "http://127.0.0.1:1236"
$llamaWorkDir = Split-Path -Parent $LlamaServer
$routerProc = $null
$mainProc = $null

# 1. Start 126M v2 Router (:1236)
if (Test-LlamaHealth -Url $routerUrl) {
    Write-Host "[Router :1236] Already healthy -> skipping launch." -ForegroundColor DarkCyan
} else {
    $routerArgs = @(
        "-m", $RouterModel,
        "-c", "2048",
        "-np", "1",
        "--jinja",
        "--host", "127.0.0.1",
        "--port", "1236",
        "--alias", "noahs-ark-router-126m"
    )
    if ($CpuRouter) {
        # --device none により CUDA コンテキスト初期化 (約 163 MiB) も抑止し GPU VRAM 増分 0 MiB を保証
        $routerArgs += @("-ngl", "0", "--device", "none")
        Write-Host "[Router :1236] Starting noahs-ark-router-126m (CPU-only: -ngl 0 --device none, np=1) ..."
    } else {
        $routerArgs += @("-ngl", "99")
        Write-Host "[Router :1236] Starting noahs-ark-router-126m (GPU: -ngl 99, np=1) ..."
    }
    $routerProc = Start-Process -FilePath $LlamaServer -ArgumentList $routerArgs -WorkingDirectory $llamaWorkDir -WindowStyle Minimized -PassThru
}

# 2. Start Main 9B (:1235)
if (Test-LlamaHealth -Url $mainUrl) {
    Write-Host "[Main   :1235] Already healthy -> skipping launch." -ForegroundColor DarkCyan
} else {
    $mainArgs = @(
        "-m", $MainModel,
        "-ngl", "99",
        "-c", "$MainCtx",
        "-np", "1",
        "-ctk", "q8_0",
        "-ctv", "q8_0",
        "-fa", "on",
        "--jinja",
        "--host", "127.0.0.1",
        "--port", "1235",
        "--alias", "noahs-ark-9b"
    )
    if ($WithVision) {
        $mainArgs += @("--mmproj", $Mmproj)
    }
    Write-Host ("[Main   :1235] Starting noahs-ark-9b (ctx={0}, np=1, vision={1}) ..." -f $MainCtx, $WithVision.IsPresent)
    $mainProc = Start-Process -FilePath $LlamaServer -ArgumentList $mainArgs -WorkingDirectory $llamaWorkDir -WindowStyle Minimized -PassThru
}

# Record managed PIDs for safe targeted stop
$existingRouterPid = (Get-NetTCPConnection -LocalPort 1236 -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1).OwningProcess
$existingMainPid = (Get-NetTCPConnection -LocalPort 1235 -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1).OwningProcess
$pidRecord = @{
    routerPid = if ($routerProc) { $routerProc.Id } else { $existingRouterPid }
    mainPid   = if ($mainProc) { $mainProc.Id } else { $existingMainPid }
    updatedAt = (Get-Date).ToString("o")
}
$pidRecord | ConvertTo-Json | Set-Content -LiteralPath $pidFilePath -Encoding UTF8

# 3. Wait for /health readiness with fast crash detection
$deadline = (Get-Date).AddSeconds(120)
$routerReady = $false
$mainReady = $false

while ((Get-Date) -lt $deadline) {
    if (-not $routerReady) {
        if ($routerProc -and $routerProc.HasExited) {
            throw ("Router llama-server (:1236) exited prematurely with code {0}." -f $routerProc.ExitCode)
        }
        if (Test-LlamaHealth -Url $routerUrl) {
            $routerReady = $true
            Write-Host "[Router :1236] Ready (/health 200)" -ForegroundColor Green
        }
    }
    if (-not $mainReady) {
        if ($mainProc -and $mainProc.HasExited) {
            throw ("Main 9B llama-server (:1235) exited prematurely with code {0} (check VRAM or model path)." -f $mainProc.ExitCode)
        }
        if (Test-LlamaHealth -Url $mainUrl) {
            $mainReady = $true
            Write-Host "[Main   :1235] Ready (/health 200)" -ForegroundColor Green
        }
    }
    if ($routerReady -and $mainReady) { break }
    Start-Sleep -Milliseconds 500
}

if (-not ($routerReady -and $mainReady)) {
    throw ("Timeout waiting for servers (routerReady={0}, mainReady={1})" -f $routerReady, $mainReady)
}

Show-VramStatus
Write-Host ""
Write-Host ("  Main 9B API  : {0}  (model: noahs-ark-9b, ctx={1})" -f $mainUrl, $MainCtx) -ForegroundColor White
Write-Host ("  126M Router  : {0}  (model: noahs-ark-router-126m, mode={1})" -f $routerUrl, $(if ($CpuRouter) { "CPU 0MiB" } else { "GPU" })) -ForegroundColor White
Write-Host "  Stop servers : .\start-3tier.ps1 -Stop" -ForegroundColor DarkGray
Write-Host ""

# 4. Launch llm-desktop.exe
if (-not $NoGui) {
    $exePath = Join-Path $PSScriptRoot "src-tauri\target\release\llm-desktop.exe"
    if (Test-Path -LiteralPath $exePath) {
        $runningGui = Get-Process -Name "llm-desktop" -ErrorAction SilentlyContinue
        if ($runningGui) {
            Write-Host "[GUI] llm-desktop.exe is already running." -ForegroundColor DarkCyan
        } else {
            Write-Host "[GUI] Launching $exePath ..." -ForegroundColor Green
            Start-Process -FilePath $exePath | Out-Null
        }
    } else {
        Write-Host "[GUI] Release binary not found at $exePath. Build with: bun run tauri:build" -ForegroundColor Yellow
    }
}
