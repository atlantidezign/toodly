@echo off
rem Builds the release APK (64-bit ARM phones), signs it with the debug key of this PC
rem and puts it on the Desktop as toodly.apk.
setlocal
title toodly - apk
cd /d "%~dp0"

set "PS1=powershell -NoProfile -ExecutionPolicy Bypass -File scripts\apk-desktop.ps1"

rem Removes the previous APK, so an old one can never be delivered by mistake.
%PS1% -Clean
if %errorlevel% neq 0 goto failed

call npm run android:setup
if %errorlevel% neq 0 goto failed

call npm run tauri android build -- --apk --target=aarch64
if %errorlevel% neq 0 goto failed

%PS1%
if %errorlevel% neq 0 goto failed

echo.
pause
exit /b 0

:failed
echo.
echo APK FAILED: see the messages above. The toodly.apk on the Desktop, if any, is an old one.
pause
exit /b 1
