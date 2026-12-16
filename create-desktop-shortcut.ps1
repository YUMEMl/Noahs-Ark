$candidates = @(
  (Join-Path $PSScriptRoot "Noahs.exe"),
  (Join-Path $PSScriptRoot "src-tauri\target\release\Noahs.exe"),
  (Join-Path $PSScriptRoot "llm-desktop.exe"),
  (Join-Path $PSScriptRoot "src-tauri\target\release\llm-desktop.exe")
)
$target = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
if (-not $target) {
  Write-Error "Release exe (Noahs.exe) not found."
  exit 1
}
$desktop = [Environment]::GetFolderPath("Desktop")
$lnkPath = Join-Path $desktop "Noah's Ark.lnk"
$wsh = New-Object -ComObject WScript.Shell
$sc = $wsh.CreateShortcut($lnkPath)
$sc.TargetPath = $target
$sc.WorkingDirectory = Split-Path $target
$sc.Description = "Noah's Ark — Local LLM Desktop GUI (Tauri 2)"
$sc.Save()
Write-Output "Shortcut created: $lnkPath"
