# Sestaví aplikaci + instalátor do složky dist\ a instalátor podepíše.
#   .\build.ps1 -Key C:\cesta\update_private_key.txt
# nebo s proměnnou prostředí TS_SIGNING_KEY (tak to dělá GitHub Actions).
param([string]$Key = "")
$ErrorActionPreference = "Continue"  # cargo píše průběh na stderr; chyby hlídá $LASTEXITCODE
Set-Location $PSScriptRoot

cargo build --release -p ts-objekty-export
if ($LASTEXITCODE -ne 0) { exit 1 }
cargo build --release -p ts-objekty-setup
if ($LASTEXITCODE -ne 0) { exit 1 }

New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\release\ts-objekty-setup.exe dist\ -Force

if ($Key) {
    & target\release\ts-sign.exe sign dist\ts-objekty-setup.exe --key $Key
} elseif ($env:TS_SIGNING_KEY) {
    & target\release\ts-sign.exe sign dist\ts-objekty-setup.exe
} else {
    Write-Warning "Instalátor NENÍ podepsaný (zadejte -Key). Aplikace by takovou aktualizaci odmítla."
    exit 0
}
if ($LASTEXITCODE -ne 0) { exit 1 }
& target\release\ts-sign.exe verify dist\ts-objekty-setup.exe (Get-Content update_public_key.txt -Raw)
if ($LASTEXITCODE -ne 0) { exit 1 }
