# Builds the installer dist/Karas-Windows-x86_64.exe. Needs Inno Setup 6.
$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
Set-Location $PSScriptRoot
$env:KARAS_STABLE = "1"
cargo build --locked --release --bin Karas
cargo build --locked --release -p karas-core --bin karas-cli --features cli

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"$' | Select-Object -First 1).Matches.Groups[1].Value
$built = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$PWD\target" }
$inno = (Get-Command iscc -ErrorAction SilentlyContinue).Source
if (-not $inno) { $inno = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" }
& $inno /Qp "/DVersion=$version" "/DBuilt=$built\release" "/O$PWD\dist" packaging\karas.iss
Get-Item dist\Karas-Windows-x86_64.exe
