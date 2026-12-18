param(
    [switch]$CleanTarget,
    [string]$Version = "1.13.0"
)

$ErrorActionPreference = "Stop"

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$DistDir = Join-Path $RepoRoot "dist"
$IssPath = Join-Path $PSScriptRoot "mcpbrowser.iss"

Push-Location $RepoRoot
try {
    if ($CleanTarget) {
        Write-Host "Cleaning target/ as explicitly requested..." -ForegroundColor Yellow
        cargo clean
    }

    Write-Host "Building release binary (mcpbrowser)..." -ForegroundColor Cyan
    cargo build --release --bin mcpbrowser
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build --release failed with exit code $LASTEXITCODE"
    }

    $IsccCandidates = @(
        (Get-Command iscc -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -ErrorAction SilentlyContinue),
        "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    ) | Where-Object { $_ -and (Test-Path $_) }

    $Iscc = $IsccCandidates | Select-Object -First 1
    if (-not $Iscc) {
        throw "Inno Setup 6 (ISCC.exe) not found. Install Inno Setup 6 or add ISCC.exe to PATH."
    }

    New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

    # Remove older superseded installer executables before compiling the new one
    Get-ChildItem -Path $DistDir -Filter "mcpbrowser-Setup-*-x64.exe" -ErrorAction SilentlyContinue |
        Remove-Item -Force

    Write-Host "Compiling lightweight Windows installer (v$Version) with $Iscc..." -ForegroundColor Cyan
    & $Iscc "/DMyAppVersion=$Version" $IssPath
    if ($LASTEXITCODE -ne 0) {
        throw "ISCC.exe failed with exit code $LASTEXITCODE"
    }

    # Also copy standalone portable release exe into dist/
    Copy-Item -Path (Join-Path $RepoRoot "target\release\mcpbrowser.exe") -Destination (Join-Path $DistDir "mcpbrowser.exe") -Force

    # Refresh dist/SHA256SUMS.txt (UTF-8 without BOM)
    $Artifacts = Get-ChildItem -Path $DistDir -File | Where-Object { $_.Name -ne "SHA256SUMS.txt" } | Sort-Object Name
    $Lines = foreach ($File in $Artifacts) {
        $Hash = (Get-FileHash -Path $File.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        "$Hash  $($File.Name)"
    }
    $SumsPath = Join-Path $DistDir "SHA256SUMS.txt"
    $Utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($SumsPath, ($Lines -join "`n") + "`n", $Utf8NoBom)

    Write-Host "`nInstaller build complete:" -ForegroundColor Green
    $Artifacts | Format-Table Name, @{Label="SizeMB"; Expression={[math]::Round($_.Length / 1MB, 2)}} -AutoSize
    Write-Host "Checksums written to $SumsPath"
}
finally {
    Pop-Location
}
