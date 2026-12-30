@echo off
rem Creates the key pair that signs toodly updates, and puts the PUBLIC key into tauri.conf.json.
rem The private key stays in %USERPROFILE%\.tauri\toodly.key: never commit or share it.
setlocal
title toodly - update signing key
cd /d "%~dp0"
set "KEYDIR=%USERPROFILE%\.tauri"
set "KEY=%KEYDIR%\toodly.key"
if exist "%KEY%" goto exists
if not exist "%KEYDIR%" mkdir "%KEYDIR%"
echo.
echo You will be asked for a password: choose one and remember it (the key is useless without it).
echo.
call npx tauri signer generate -w "%KEY%"
if %errorlevel% neq 0 goto failed
if not exist "%KEY%.pub" goto failed
call node scripts\set-pubkey.mjs "%KEY%.pub"
if %errorlevel% neq 0 goto failed
echo.
echo Done.
echo   Private key : %KEY%   (back it up; if you lose it, installed copies can no longer update)
echo   Public key  : written to src-tauri\tauri.conf.json  -^> commit that change
echo Details: docs\UPDATES.md
pause
exit /b 0
:exists
echo A key already exists: %KEY%
echo Delete it (and its .pub) first only if you really want a new pair: installed copies
echo signed with the old key will then not accept updates. To only write the public key into
echo tauri.conf.json again run:  node scripts\set-pubkey.mjs "%KEY%.pub"
pause
exit /b 1
:failed
echo.
echo KEY GENERATION FAILED: see the messages above.
pause
exit /b 1
