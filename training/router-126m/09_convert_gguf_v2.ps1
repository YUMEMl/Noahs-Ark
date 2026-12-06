[CmdletBinding()]
param(
    [string]$ModelDir = (Join-Path $PSScriptRoot "sft\best_hf"),
    [string]$GgufDir = (Join-Path $PSScriptRoot "gguf"),
    [string]$LlamaCppRepo = $env:LLAMA_CPP_REPO,
    [string]$PythonExe = "",
    [string]$QuantizeExe = ""
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($LlamaCppRepo) -or -not (Test-Path -LiteralPath $LlamaCppRepo)) {
    throw "Set -LlamaCppRepo <path> or `$env:LLAMA_CPP_REPO pointing to your llama.cpp checkout."
}
$env:LLAMA_CPP_REPO = $LlamaCppRepo

if ([string]::IsNullOrWhiteSpace($PythonExe)) {
    $cmdPy = Get-Command python -ErrorAction SilentlyContinue
    if (-not $cmdPy) { throw "python not found on PATH. Pass -PythonExe <path>." }
    $PythonExe = $cmdPy.Source
}
if ([string]::IsNullOrWhiteSpace($QuantizeExe)) {
    $cmdQ = Get-Command llama-quantize -ErrorAction SilentlyContinue
    if (-not $cmdQ) { throw "llama-quantize not found on PATH. Pass -QuantizeExe <path>." }
    $QuantizeExe = $cmdQ.Source
}

$ConvertPy = Join-Path $PSScriptRoot "09a_run_convert_gguf_v2.py"
$F16Gguf   = Join-Path $GgufDir "Noahs-Ark-Router-126M-F16.gguf"
$Q8Gguf    = Join-Path $GgufDir "Noahs-Ark-Router-126M-Q8_0.gguf"

New-Item -ItemType Directory -Force -Path $GgufDir | Out-Null

Write-Host "=== [1/2] Converting $ModelDir -> $F16Gguf (2048 ctx) ==="
& $PythonExe $ConvertPy $ModelDir --outfile $F16Gguf --outtype f16
if ($LASTEXITCODE -ne 0) { throw "convert_hf_to_gguf failed with exit code $LASTEXITCODE" }

Write-Host "=== [2/2] Quantizing F16 GGUF -> $Q8Gguf (Q8_0) ==="
& $QuantizeExe $F16Gguf $Q8Gguf Q8_0
if ($LASTEXITCODE -ne 0) { throw "llama-quantize failed with exit code $LASTEXITCODE" }

Write-Host "=== Noah's Ark Router 126M GGUF Conversion Complete ==="
Get-Item $F16Gguf, $Q8Gguf | Select-Object Name, @{N='SizeMB';E={[math]::Round($_.Length/1MB, 2)}} | Format-Table -AutoSize
