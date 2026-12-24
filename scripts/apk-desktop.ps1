# Used by apk.cmd. Keep this file plain ASCII (Windows PowerShell 5.1).
#   -Clean   before the build: checks the Android tools and removes the previous release APK
#   (none)   after the build: signs the new APK if it is unsigned, verifies it, puts it on the Desktop
param(
	[switch]$Clean
)
$ErrorActionPreference = 'Stop'

function Fail($message) {
	Write-Host "ERROR: $message" -ForegroundColor Red
	exit 1
}

if (-not $env:ANDROID_HOME) { Fail 'ANDROID_HOME is not set (see docs\BUILDING.md).' }
# newest version, compared as numbers: as text 9.0.0 would come after 36.0.0
$tools = Get-ChildItem "$env:ANDROID_HOME\build-tools" -Directory -ErrorAction SilentlyContinue |
	Where-Object { $_.Name -match '^\d+(\.\d+)+' } |
	Sort-Object { [version]($_.Name -replace '-.*$', '') } | Select-Object -Last 1
if (-not $tools) { Fail "No build-tools in $env:ANDROID_HOME (see docs\BUILDING.md)." }
$bt = $tools.FullName

# Only the folders this build writes to: never debug APKs or other architectures.
$outputs = Join-Path (Split-Path $PSScriptRoot -Parent) 'src-tauri\gen\android\app\build\outputs\apk'
$folders = @("$outputs\universal\release", "$outputs\arm64\release")
$apks = @(Get-ChildItem $folders -Filter '*.apk' -ErrorAction SilentlyContinue | Sort-Object LastWriteTime)

if ($Clean) {
	$apks | Remove-Item -Force
	exit 0
}

if ($apks.Count -eq 0) { Fail "The build produced no release APK in $outputs" }
$apk = $apks[-1].FullName
$ready = $apk

if ($apk -like '*unsigned*') {
	$aligned = "$env:TEMP\toodly-aligned.apk"
	$ready = "$env:TEMP\toodly-signed.apk"
	& "$bt\zipalign.exe" -f -p 4 $apk $aligned
	if ($LASTEXITCODE -ne 0) { Fail 'zipalign failed.' }
	& "$bt\apksigner.bat" sign --ks "$env:USERPROFILE\.android\debug.keystore" --ks-pass pass:android --key-pass pass:android --out $ready $aligned
	if ($LASTEXITCODE -ne 0) { Fail 'Signing failed.' }
}

& "$bt\apksigner.bat" verify $ready
if ($LASTEXITCODE -ne 0) { Fail 'The APK is not signed correctly.' }

$desktop = "$env:USERPROFILE\Desktop\toodly.apk"
Copy-Item $ready $desktop -Force
Write-Host ''
Write-Host ("Done: {0} ({1:N0} MB), built from {2}" -f $desktop, ((Get-Item $desktop).Length / 1MB), $apk) -ForegroundColor Green
