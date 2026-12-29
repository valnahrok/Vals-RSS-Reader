$ErrorActionPreference = "Stop"

Write-Host "1/3 Baue Val's RSS Reader (vRSS.exe)..." -ForegroundColor Cyan
cargo build --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "2/3 Verschiebe vRSS.exe nach dist\..." -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path "dist" | Out-Null
Move-Item -Force "target\release\vRSS.exe" "dist\vRSS.exe"

Write-Host "3/3 Baue Inno Setup Installer (vRSS-Setup.exe)..." -ForegroundColor Cyan
$isccCandidates = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
)
$iscc = $isccCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) {
    $cmd = Get-Command iscc -ErrorAction SilentlyContinue
    if ($cmd) { $iscc = $cmd.Source }
}
if (-not $iscc) {
    Write-Error "Inno Setup 6 (ISCC.exe) wurde nicht gefunden. Bitte Inno Setup 6 installieren."
    exit 1
}

& $iscc "setup\vRSS-Setup.iss"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "`nFertig! Dateien in dist\:" -ForegroundColor Green
Get-ChildItem "dist" | Select-Object Name, @{N='SizeMB';E={[math]::Round($_.Length/1MB,2)}}, LastWriteTime | Format-Table -AutoSize
