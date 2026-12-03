# Builds the Windows release on Windows: desktop executables, the TV APK, the
# NSIS installer, and dist/SHA256SUMS. Requires Rust (x86_64-pc-windows-gnu or
# -msvc), a JDK, Android build-tools + platforms;android-23, JUnit, Git Bash
# (for tv/build.sh) and NSIS 3 (makensis on PATH).
#
#   powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1 [-SkipTests]
param([switch]$SkipTests)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$version = (Select-String -Path "$root\desktop\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$bash = (Get-Command bash.exe -ErrorAction SilentlyContinue).Source
if (-not $bash) { throw "Git Bash (bash.exe) is needed for tv/build.sh" }

Push-Location "$root\desktop"
try {
    if (-not $SkipTests) {
        cargo test --locked
        if ($LASTEXITCODE -ne 0) { throw "desktop tests failed" }
    }
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw "desktop build failed" }
} finally { Pop-Location }

Push-Location "$root\tv"
try {
    $env:ANDROID_JAR = $env:ANDROID_JAR -replace '\\', '/'
    $env:JUNIT_JAR = $env:JUNIT_JAR -replace '\\', '/'
    $env:HAMCREST_JAR = $env:HAMCREST_JAR -replace '\\', '/'
    if (-not $env:D8) { $env:D8 = 'd8.bat' }
    if (-not $env:APKSIGNER) { $env:APKSIGNER = 'apksigner.bat' }
    & $bash ./build.sh $(if ($SkipTests) { 'apk' } else { 'all' })
    if ($LASTEXITCODE -ne 0) { throw "TV build failed" }
} finally { Pop-Location }

$stage = "$root\desktop\target\installer-stage"
Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
New-Item -ItemType Directory $stage | Out-Null
Copy-Item "$root\desktop\target\release\couchlab.exe", "$root\desktop\target\release\couchlab-app.exe" $stage
Copy-Item "$root\tv\build\couchlab-tv.apk" "$stage\couchlab-tv.apk"
Copy-Item "$root\LICENSE", "$root\THIRD_PARTY_NOTICES.md", "$root\README.md" $stage
Copy-Item -Recurse "$root\licenses" "$stage\licenses"

$dist = "$root\dist"
New-Item -ItemType Directory -Force $dist | Out-Null
$setup = "$dist\couchlab-setup-$version.exe"
makensis /V2 "/DVERSION=$version" "/DSRC=$stage" "/DOUT=$setup" "$root\installer\couchlab.nsi"
if ($LASTEXITCODE -ne 0) { throw "makensis failed" }
Copy-Item "$stage\couchlab.exe" "$dist\couchlab-windows-x86_64.exe" -Force
Copy-Item "$stage\couchlab-app.exe" "$dist\couchlab-app-windows-x86_64.exe" -Force
Copy-Item "$stage\couchlab-tv.apk" "$dist\couchlab-tv-$version-debug-signed.apk" -Force

# Checksums of every release file present in dist/.
Push-Location $dist
try {
    Get-ChildItem -File | Where-Object { $_.Name -notin 'README.md', 'SHA256SUMS' } | Sort-Object Name | ForEach-Object {
        "{0}  {1}" -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name
    } | Set-Content -Encoding ascii SHA256SUMS
    Get-Content SHA256SUMS
} finally { Pop-Location }
