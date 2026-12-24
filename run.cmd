@echo off
rem Starts toodly in development mode (hot reload).
setlocal
title toodly - run
cd /d "%~dp0"
call npm run tauri dev
if %errorlevel% neq 0 (
  echo.
  echo toodly dev ended with an error: see the messages above.
  pause
  exit /b 1
)
