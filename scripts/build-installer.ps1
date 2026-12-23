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

    The installer is also copied to installers/ under its versioned name so an
    older build can be reinstalled to roll back. An existing archive is never
    overwritten with different contents. A build larger than 40 MiB is rejected
    before it is archived (see ADR 0003).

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

$conf = Get-Content -LiteralPath (Join-Path $repoRoot 'src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json
$version = [string]$conf.version
if ([string]::IsNullOrWhiteSpace($version)) {
    throw 'Could not read the version from src-tauri/tauri.conf.json.'
}

if (-not $SkipBuild) {
    Push-Location $repoRoot
    try {
        # whisper-rs needs libclang and the MSVC/SDK headers to build.
        . (Join-Path $PSScriptRoot 'build-env.ps1')

        # SpeakIt is English-only; drop the Hebrew and Arabic models and the
        # training code so the installer stays under the size gate.
        Write-Host 'Pruning optional Piper language data...'
        # A thrown error inside the child script stops this script too.
        & (Join-Path $PSScriptRoot 'prune-piper-site.ps1')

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

$installer = Get-ChildItem -LiteralPath $bundleDir -Filter "*_${version}_x64-setup.exe" -File -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTimeUtc -Descending |
    Select-Object -First 1

if (-not $installer) {
    throw "No installer for version $version found in '$bundleDir'. Run without -SkipBuild first."
}

# Release gate (ADR 0003): reject a build that has grown past the size limit
# before it is archived, so a bundled model cannot slip back in unnoticed.
$maxInstallerBytes = 40 * 1MB
if ($installer.Length -gt $maxInstallerBytes) {
    $size = '{0:N0}' -f $installer.Length
    $limit = '{0:N0}' -f $maxInstallerBytes
    throw "Installer is $size bytes, above the $limit-byte (40 MiB) size gate. Remove bundled payload, or change the gate in ADR 0003 first."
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

# Keep one installer per version so an older build can be reinstalled.
# Never overwrite an archived installer with different contents.
$archiveDir = Join-Path $repoRoot 'installers'
if (-not (Test-Path -LiteralPath $archiveDir)) {
    New-Item -ItemType Directory -Path $archiveDir -Force | Out-Null
}
$archive = Join-Path $archiveDir $installer.Name

if (Test-Path -LiteralPath $archive) {
    $sourceHash = (Get-FileHash -LiteralPath $installer.FullName -Algorithm SHA256).Hash
    $archiveHash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash
    if ($sourceHash -ne $archiveHash) {
        throw "Version $version is already archived with different contents at '$archive'. Run scripts/release.ps1 to bump the version instead of overwriting the old installer."
    }
    Write-Host "Archive already up to date: $archive"
}
else {
    Copy-Item -LiteralPath $installer.FullName -Destination $archive
    Write-Host "Archived: $archive"
}

Write-Host "Setting Medium integrity on $archive"
& icacls $archive /setintegritylevel M | Out-Null
if ($LASTEXITCODE -ne 0) {
    throw "icacls failed with exit code $LASTEXITCODE."
}

$archiveAcl = & icacls $archive
if (-not ($archiveAcl -match 'Mandatory Label\\Medium Mandatory Level')) {
    throw "Could not confirm Medium integrity on '$archive'."
}

Write-Host "Installer ready: $($installer.FullName)"
Write-Host "Archived copy:  $archive"
Write-Host "Rollback: run an older installer from '$archiveDir'."
Write-Host 'Integrity level: Medium (no "Run as administrator" needed).'
