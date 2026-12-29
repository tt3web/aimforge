@echo off
rem AIMFORGE dev launch: Electron needs Chromium flags that survive the
rem sandboxed session, and a clean data dir avoids stale singleton locks.
setlocal
cd /d "%~dp0"
if "%ELECTRON_RUN_AS_NODE%"=="1" set ELECTRON_RUN_AS_NODE=
if not defined AIMFORGE_DATA_DIR set AIMFORGE_DATA_DIR=%~dp0.tmp\aimforge-data
if not exist "%AIMFORGE_DATA_DIR%" mkdir "%AIMFORGE_DATA_DIR%"
start "" "%~dp0node_modules\electron\dist\electron.exe" --no-sandbox --disable-gpu --disable-gpu-sandbox --in-process-gpu .
endlocal
