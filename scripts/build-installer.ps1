#Requires -Version 5.1
<#
.SYNOPSIS
    Builds the SpeakIt NSIS installer and clears the Low integrity label.

.DESCRIPTION
    Files created under Documents\GitHub inherit a Low mandatory label from that
    folder. Windows always starts an executable at the lower of the user's
    integrity level and the file's integrity level, so a Low-labelled setup.exe
    runs at Low integrity. A Low-integrity process cannot write to the
    Medium-integrity %TEMP% folder, so NSIS fails with:

        Error writing temporary file. Make sure your temp folder is valid.

    Running the installer as administrator works around it (elevated = High
    integrity, which may write to Medium objects), but the installer should not
    need elevation for a per-user install. This script runs the Tauri build and
    then relabels the produced installer as Medium integrity.

.PARAMETER SkipBuild
    Only relabel an installer that was already built. Does not run Tauri.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts/build-installer.ps1

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts/build-installer.ps1 -SkipBuild
#>
[CmdletBinding()]
param(
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'

$repoRoot  = Split-Path -Parent $PSScriptRoot
$bundleDir = Join-Path $repoRoot 'src-tauri\target\release\bundle\nsis'

if (-not $SkipBuild) {
    Push-Location $repoRoot
    try {
        Write-Host 'Building SpeakIt installer...'
        & npx --yes '@tauri-apps/cli@2' build
        if ($LASTEXITCODE -ne 0) {
            throw "Tauri build failed with exit code $LASTEXITCODE."
        }
    }
    finally {
        Pop-Location
    }
}

$installer = Get-ChildItem -LiteralPath $bundleDir -Filter '*-setup.exe' -File -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTimeUtc -Descending |
    Select-Object -First 1

if (-not $installer) {
    throw "No *-setup.exe found in '$bundleDir'. Run without -SkipBuild first."
}

Write-Host "Setting Medium integrity on $($installer.FullName)"
& icacls $installer.FullName /setintegritylevel M | Out-Null
if ($LASTEXITCODE -ne 0) {
    throw "icacls failed with exit code $LASTEXITCODE."
}

$acl = & icacls $installer.FullName
if (-not ($acl -match 'Mandatory Label\\Medium Mandatory Level')) {
    throw "Could not confirm Medium integrity on '$($installer.FullName)'."
}

Write-Host "Installer ready: $($installer.FullName)"
Write-Host 'Integrity level: Medium (no "Run as administrator" needed).'
