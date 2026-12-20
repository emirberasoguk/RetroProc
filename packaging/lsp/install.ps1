param(
    [switch]$AddToPath
)

$ErrorActionPreference = "Stop"

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Error "cargo not found. Install Rust from https://rustup.rs/ and retry."
    exit 1
}

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..\..")
$InstallDir = Join-Path $env:LOCALAPPDATA "emu8086-lsp\bin"

Push-Location $RepoRoot
try {
    cargo build -p emu8086-lsp --release
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
} finally {
    Pop-Location
}

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
$SourceBin = Join-Path $RepoRoot "target\release\emu8086-lsp.exe"
$TargetBin = Join-Path $InstallDir "emu8086-lsp.exe"
Copy-Item -Force $SourceBin $TargetBin

Write-Host "Installed emu8086-lsp.exe to $TargetBin"

if ($AddToPath) {
    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $Entries = @()
    if ($UserPath) {
        $Entries = $UserPath.Split(";", [System.StringSplitOptions]::RemoveEmptyEntries)
    }
    if ($Entries -notcontains $InstallDir) {
        $NewPath = if ($UserPath) { "$UserPath;$InstallDir" } else { $InstallDir }
        [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
        Write-Host "Added $InstallDir to User PATH. Restart your terminal to pick it up."
    }
}
