@echo off
rem Builds the installers for this PC, then opens the folder that contains them.
rem With a signing key (run keygen.cmd once) the build also produces the signed update files and
rem release\v<version>\latest.json, ready to attach to a GitHub release (docs\UPDATES.md).
rem Without a key it builds the plain installers.
setlocal
title toodly - build
cd /d "%~dp0"

set "KEYFILE=%USERPROFILE%\.tauri\toodly.key"
if not defined TAURI_SIGNING_PRIVATE_KEY if exist "%KEYFILE%" set "TAURI_SIGNING_PRIVATE_KEY=%KEYFILE%"
if not defined TAURI_SIGNING_PRIVATE_KEY goto unsigned

findstr /C:"\"pubkey\": \"\"" src-tauri\tauri.conf.json >nul 2>&1
if %errorlevel% equ 0 (
  echo plugins.updater.pubkey in src-tauri\tauri.conf.json is empty: run keygen.cmd first.
  pause
  exit /b 1
)
if not defined TAURI_SIGNING_PRIVATE_KEY_PASSWORD (
  for /f "usebackq delims=" %%p in (`powershell -NoProfile -Command "$s = Read-Host 'Signing key password' -AsSecureString; [Runtime.InteropServices.Marshal]::PtrToStringAuto([Runtime.InteropServices.Marshal]::SecureStringToBSTR($s))"`) do set "TAURI_SIGNING_PRIVATE_KEY_PASSWORD=%%p"
)
echo Signed build: update files will be produced.
call npm run tauri build -- --config "%~dp0src-tauri\tauri.updater.conf.json"
set "BUILD_RESULT=%errorlevel%"
goto built

:unsigned
echo No signing key found (run keygen.cmd to enable updates from the app): building the plain installers.
call npm run tauri build
set "BUILD_RESULT=%errorlevel%"

:built
if %BUILD_RESULT% neq 0 (
  echo.
  echo BUILD FAILED: see the messages above.
  pause
  exit /b 1
)
if not defined TAURI_SIGNING_PRIVATE_KEY goto plain
call node scripts\make-latest-json.mjs
if %errorlevel% neq 0 (
  echo.
  echo Could not prepare latest.json: see the messages above.
  pause
  exit /b 1
)
for /f "usebackq delims=" %%v in (`node -p "require('./package.json').version"`) do set "VERSION=%%v"
echo.
echo Done. Files to upload to the GitHub release v%VERSION%: release\v%VERSION%
start "" "%~dp0release\v%VERSION%"
exit /b 0

:plain
echo.
echo Done: src-tauri\target\release\bundle
start "" "%~dp0src-tauri\target\release\bundle"
