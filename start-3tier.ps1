<#
.SYNOPSIS
    Noah's Ark 3-Tier 完全自作ローカル LLM 起動スクリプト（RTX 4070 Ti 12GB / RTX 2080 Ti 11GB 最適化版）
    Tier 1: 主力 9B (Noah's Ark 9B) on http://127.0.0.1:1235 (既定 32,768 ctx / -np 1 / Q8_0 KV)
    Tier 2: 自作 126M ルーター (Noah's Ark Router 126M) on http://127.0.0.1:1236 (2,048 ctx / -np 1)
    Tier 3: Noahs.exe (Tauri 2 GUI)

.DESCRIPTION
    RTX 4070 Ti (12 GB) / RTX 2080 Ti (11 GB) 実測黄金配分:
    - Daily32k (既定・Q6_K, 32,768 ctx, Q8_0 KV): 使用 8,808 MiB / 空き 2,220 MiB
    - Dev128k  (-Profile Dev128k・Q6_K, 131,072 ctx, Q8_0 KV, CPU ルーター): 使用 10,004 MiB / 空き 1,260 MiB (55.1 tok/s)
    - Dev256k  (-Profile Dev256k・IQ4_XS, 262,144 ctx, Q4_0 KV, CPU ルーター): 使用 8,805 MiB / 空き ~2,450 MiB (~76-79 tok/s / 227K NIAH PASS)
    - Vision + CPU ルーター (-WithVision -CpuRouter, 32,768 ctx): 使用 ~9,467 MiB / 空き ~1,561 MiB (ルーター VRAM 0 MiB)

.PARAMETER Profile
    用途別プロファイルを選択する: Daily32k (既定・日常 32K Q6_K), Dev128k (開発 128K Q6_K + Q8_0 KV + CPU ルーター), Dev256k (大型開発 256K IQ4_XS + Q4_0 KV + CPU ルーター)。

.PARAMETER KvCache
    KV キャッシュ量子化型 (q8_0 / q4_0 / f16)。未指定時は Profile の既定値を使用する。

.PARAMETER CpuRouter
    126M ルーターを完全 CPU (-ngl 0 --device none) で起動し、GPU VRAM 増分 0 MiB（中央値 73.5 ms）で主力 9B + Vision へ VRAM を温存する。

.PARAMETER WithVision
    主力 9B に Vision 用 mmproj (Noahs-Ark-9B-mmproj-F16.gguf) を追加ロードする。

.PARAMETER Stop
    記録済み PID ファイル (.3tier-pids.json) およびポート 1235 / 1236 リスナー照合により、本スクリプト管理下の llama-server.exe のみを安全停止する（他用途の llama-server は一切停止しない）。

.PARAMETER NoGui
    2 台の llama-server のみ起動し、Noahs.exe は起動しない。
#>
[CmdletBinding()]
param(
    [ValidateSet("Daily32k", "Dev128k", "Dev256k")]
    [string]$Profile = "Daily32k",
    [switch]$CpuRouter,
    [switch]$WithVision,
    [switch]$Stop,
    [switch]$NoGui,
    [switch]$ShowConsole,
    [int]$MainCtx = 32768,
    [ValidateSet("", "q8_0", "q4_0", "f16")]
    [string]$KvCache = "",
    [string]$LlamaServer = "",
    [string]$MainModel = "",
    [string]$Mmproj = "",
    [string]$RouterModel = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
$pidFilePath = Join-Path $PSScriptRoot ".3tier-pids.json"

# 用途別プロファイル既定値（明示引数がある項目はユーザー指定を優先）
if ($Profile -eq "Dev128k") {
    if (-not $PSBoundParameters.ContainsKey("MainCtx")) { $MainCtx = 131072 }
    if (-not $PSBoundParameters.ContainsKey("KvCache")) { $KvCache = "q8_0" }
    if (-not $PSBoundParameters.ContainsKey("CpuRouter")) { $CpuRouter = $true }
} elseif ($Profile -eq "Dev256k") {
    if (-not $PSBoundParameters.ContainsKey("MainCtx")) { $MainCtx = 262144 }
    if (-not $PSBoundParameters.ContainsKey("KvCache")) { $KvCache = "q4_0" }
    if (-not $PSBoundParameters.ContainsKey("CpuRouter")) { $CpuRouter = $true }
}
if ([string]::IsNullOrWhiteSpace($KvCache)) {
    $KvCache = "q8_0"
}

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

# 標準モデルディレクトリ（環境変数 / AppData / 兄弟フォルダ）からのゼロ設定自動検出
$modelSearchRoots = @()
if (-not [string]::IsNullOrWhiteSpace($env:LLM_DESKTOP_MODELS_DIR)) {
    $modelSearchRoots += $env:LLM_DESKTOP_MODELS_DIR
}
if (-not [string]::IsNullOrWhiteSpace($env:APPDATA)) {
    $modelSearchRoots += (Join-Path $env:APPDATA "io.github.yumeml.noahs-ark\models")
}
$modelSearchRoots += (Join-Path (Split-Path -Parent $PSScriptRoot) "noahs-ark-models")
if (-not [string]::IsNullOrWhiteSpace($env:USERPROFILE)) {
    $modelSearchRoots += (Join-Path $env:USERPROFILE "models")
}
$allGgufs = @()
foreach ($root in $modelSearchRoots) {
    if ($root -and (Test-Path -LiteralPath $root)) {
        $allGgufs += Get-ChildItem -LiteralPath $root -Recurse -Filter "*.gguf" -File -ErrorAction SilentlyContinue
    }
}
if ([string]::IsNullOrWhiteSpace($MainModel) -and $allGgufs.Count -gt 0) {
    $hit = $null
    if ($Profile -eq "Dev256k") {
        # 11–12 GB GPU で 256K フル展開できるよう IQ4_XS を優先選択
        $hit = $allGgufs | Where-Object { $_.Name -match 'Noahs-Ark-9B.*IQ4_XS\.gguf$' } | Select-Object -First 1
    }
    if (-not $hit) {
        $hit = $allGgufs | Where-Object { $_.Name -match 'Noahs-Ark-9B.*Q6_K\.gguf$' } | Select-Object -First 1
    }
    if (-not $hit) {
        $hit = $allGgufs | Where-Object { $_.Name -match 'Noahs-Ark-9B.*\.gguf$' -and $_.Name -notmatch 'mmproj' } | Sort-Object Length -Descending | Select-Object -First 1
    }
    if ($hit) { $MainModel = $hit.FullName }
}
if ([string]::IsNullOrWhiteSpace($RouterModel) -and $allGgufs.Count -gt 0) {
    $hit = $allGgufs | Where-Object { $_.Name -match 'Router-126M.*F16\.gguf$' } | Select-Object -First 1
    if (-not $hit) {
        $hit = $allGgufs | Where-Object { $_.Name -match 'Router-126M.*\.gguf$' } | Select-Object -First 1
    }
    if ($hit) { $RouterModel = $hit.FullName }
}
if ([string]::IsNullOrWhiteSpace($Mmproj) -and $allGgufs.Count -gt 0) {
    $hit = $allGgufs | Where-Object { $_.Name -match 'mmproj.*\.gguf$' } | Select-Object -First 1
    if ($hit) { $Mmproj = $hit.FullName }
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

Write-Host "=== Noah's Ark v3.2.10 3-Tier Local LLM Launcher ===" -ForegroundColor Green
Show-VramStatus

# 最新 llama-server の CORS ワイルドカード警告・横断アクセスを塞ぐ（旧版では無害に無視される）
$env:LLAMA_ARG_CORS_ORIGINS = "http://127.0.0.1,http://localhost"
$childWindowStyle = if ($ShowConsole) { "Normal" } else { "Hidden" }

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
    $routerProc = Start-Process -FilePath $LlamaServer -ArgumentList $routerArgs -WorkingDirectory $llamaWorkDir -WindowStyle $childWindowStyle -PassThru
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
        "-ctk", $KvCache,
        "-ctv", $KvCache,
        "-fa", "on",
        "--jinja",
        "--host", "127.0.0.1",
        "--port", "1235",
        "--alias", "noahs-ark-9b"
    )
    if ($WithVision) {
        $mainArgs += @("--mmproj", $Mmproj)
    }
    Write-Host ("[Main   :1235] Starting noahs-ark-9b (profile={0}, ctx={1}, kv={2}, np=1, vision={3}) ..." -f $Profile, $MainCtx, $KvCache, $WithVision.IsPresent)
    $mainProc = Start-Process -FilePath $LlamaServer -ArgumentList $mainArgs -WorkingDirectory $llamaWorkDir -WindowStyle $childWindowStyle -PassThru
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
Write-Host ("  Main 9B API  : {0}  (model: noahs-ark-9b, profile={1}, ctx={2}, kv={3})" -f $mainUrl, $Profile, $MainCtx, $KvCache) -ForegroundColor White
Write-Host ("  126M Router  : {0}  (model: noahs-ark-router-126m, mode={1})" -f $routerUrl, $(if ($CpuRouter) { "CPU 0MiB" } else { "GPU" })) -ForegroundColor White
Write-Host "  Stop servers : .\start-3tier.ps1 -Stop" -ForegroundColor DarkGray
Write-Host ""

# 4. Launch Noahs.exe (portable root first, then source build output, with legacy llm-desktop.exe fallback)
if (-not $NoGui) {
    $candidates = @(
        (Join-Path $PSScriptRoot "Noahs.exe"),
        (Join-Path $PSScriptRoot "src-tauri\target\release\Noahs.exe"),
        (Join-Path $PSScriptRoot "llm-desktop.exe"),
        (Join-Path $PSScriptRoot "src-tauri\target\release\llm-desktop.exe")
    )
    $exePath = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    if ($exePath) {
        $runningGui = Get-Process -Name @("Noahs", "llm-desktop") -ErrorAction SilentlyContinue
        if ($runningGui) {
            Write-Host "[GUI] Noahs.exe is already running." -ForegroundColor DarkCyan
        } else {
            Write-Host "[GUI] Launching $exePath ..." -ForegroundColor Green
            Start-Process -FilePath $exePath | Out-Null
        }
    } else {
        Write-Host "[GUI] Release binary (Noahs.exe) not found. Build with: bun run tauri:build" -ForegroundColor Yellow
    }
}
