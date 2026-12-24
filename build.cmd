@echo off
rem Builds the installers for this PC, then opens the folder that contains them.
setlocal
title toodly - build
cd /d "%~dp0"
call npm run tauri build
if %errorlevel% neq 0 (
  echo.
  echo BUILD FAILED: see the messages above.
  pause
  exit /b 1
)
echo.
echo Done: src-tauri\target\release\bundle
start "" "%~dp0src-tauri\target\release\bundle"
