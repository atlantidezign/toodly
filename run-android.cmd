@echo off
rem Runs toodly in development mode on the phone connected by USB (or the running emulator).
rem   run-android                     the connected device
rem   run-android "device name"       when several devices are connected
setlocal
title toodly - run android
cd /d "%~dp0"

call npm run android:setup
if %errorlevel% neq 0 goto failed

echo.
echo To inspect the app: open chrome://inspect in Chrome on this PC.
echo.
if "%~1"=="" (
  call npm run tauri android dev
) else (
  call npm run tauri android dev -- "%~1"
)
if %errorlevel% neq 0 goto failed
exit /b 0

:failed
echo.
echo toodly on Android ended with an error: see the messages above.
echo Check that the phone is connected, unlocked and has USB debugging on.
pause
exit /b 1
