$target = Join-Path $PSScriptRoot "llm-desktop.exe"
if (-not (Test-Path $target)) {
  $target = Join-Path $PSScriptRoot "src-tauri\target\release\llm-desktop.exe"
}
if (-not (Test-Path $target)) {
  Write-Error "Release exe not found: $target"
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
