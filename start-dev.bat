@echo off
setlocal
set "PATH=%USERPROFILE%\.bun\bin;%PATH%"
cd /d "%~dp0"
bun run tauri:dev
pause
