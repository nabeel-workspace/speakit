#Requires -Version 5.1
<#
.SYNOPSIS
    Bumps the SpeakIt version, checks the code, and builds a versioned installer.

.DESCRIPTION
    Every feature release gets its own version so an older installer can be run
    to roll back. This script keeps src-tauri/Cargo.toml and
    src-tauri/tauri.conf.json in sync, then calls build-installer.ps1, which
    archives the installer under installers/ without overwriting an older one.

    Before 1.0.0:
      - new feature  -> minor bump (0.1.0 -> 0.2.0), the default
      - bug fix      -> patch bump (0.2.0 -> 0.2.1)
      - breaking     -> major bump (0.2.0 -> 1.0.0)

.PARAMETER Part
    Which part to bump: major, minor (default) or patch.

.PARAMETER Version
    An explicit version such as 0.2.0. Must be greater than the current version.

.PARAMETER SkipChecks
    Skip cargo fmt, clippy and test. Use only for a retry after a failed build.

.PARAMETER SkipBuild
    Update the version files but do not build.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts/release.ps1

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts/release.ps1 -Part patch

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts/release.ps1 -Version 0.3.0
#>
[CmdletBinding(DefaultParameterSetName = 'Part')]
param(
    [Parameter(ParameterSetName = 'Part')]
    [ValidateSet('major', 'minor', 'patch')]
    [string]$Part = 'minor',

    [Parameter(ParameterSetName = 'Version', Mandatory = $true)]
    [ValidatePattern('^\d+\.\d+\.\d+$')]
    [string]$Version,

    [switch]$SkipChecks,

    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$tauriConf = Join-Path $repoRoot 'src-tauri\tauri.conf.json'
$cargoToml = Join-Path $repoRoot 'src-tauri\Cargo.toml'

function Write-Utf8NoBom {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][string]$Text
    )
    $encoding = [System.Text.UTF8Encoding]::new($false)
    [System.IO.File]::WriteAllText($Path, $Text, $encoding)
}

if (-not (Test-Path -LiteralPath $tauriConf)) {
    throw "Missing $tauriConf"
}
if (-not (Test-Path -LiteralPath $cargoToml)) {
    throw "Missing $cargoToml"
}

$conf = Get-Content -LiteralPath $tauriConf -Raw | ConvertFrom-Json
$current = [version]$conf.version

if ($PSCmdlet.ParameterSetName -eq 'Part') {
    switch ($Part) {
        'major' { $next = [version]::new($current.Major + 1, 0, 0) }
        'minor' { $next = [version]::new($current.Major, $current.Minor + 1, 0) }
        'patch' { $next = [version]::new($current.Major, $current.Minor, $current.Build + 1) }
    }
}
else {
    $next = [version]$Version
}

$nextString = "$($next.Major).$($next.Minor).$($next.Build)"

if ($next -le $current) {
    throw "New version $nextString must be greater than the current version $current."
}

if (-not $SkipChecks) {
    Push-Location $repoRoot
    try {
        # whisper-rs needs libclang and the MSVC/SDK headers for clippy/tests.
        . (Join-Path $PSScriptRoot 'build-env.ps1')

        Write-Host 'Checking formatting...'
        & cargo fmt --manifest-path src-tauri/Cargo.toml --check
        if ($LASTEXITCODE -ne 0) { throw "cargo fmt --check failed." }

        Write-Host 'Running clippy...'
        & cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw "cargo clippy failed." }

        Write-Host 'Running tests...'
        & cargo test --manifest-path src-tauri/Cargo.toml
        if ($LASTEXITCODE -ne 0) { throw "cargo test failed." }
    }
    finally {
        Pop-Location
    }
}

Write-Host "Bumping version $current -> $nextString"

$confText = Get-Content -LiteralPath $tauriConf -Raw
$confPattern = '("version"\s*:\s*")[^"]+(")'
$confRegex = [regex]::new($confPattern)
$confUpdated = $confRegex.Replace($confText, ('${1}' + $nextString + '${2}'), 1)
Write-Utf8NoBom -Path $tauriConf -Text $confUpdated

$cargoText = Get-Content -LiteralPath $cargoToml -Raw
$cargoPattern = '(?m)^version\s*=\s*"[^"]+"'
$cargoRegex = [regex]::new($cargoPattern)
$cargoUpdated = $cargoRegex.Replace($cargoText, ('version = "' + $nextString + '"'), 1)
Write-Utf8NoBom -Path $cargoToml -Text $cargoUpdated

$confAfter = Get-Content -LiteralPath $tauriConf -Raw | ConvertFrom-Json
if ($confAfter.version -ne $nextString) {
    throw "Failed to update the version in $tauriConf."
}
$cargoAfter = Get-Content -LiteralPath $cargoToml -Raw
if (-not ($cargoAfter -match ('(?m)^version\s*=\s*"' + [regex]::Escape($nextString) + '"'))) {
    throw "Failed to update the version in $cargoToml."
}

Write-Host "Version is now $nextString in both files."

if ($SkipBuild) {
    Write-Host 'Skipping the build.'
    exit 0
}

& (Join-Path $PSScriptRoot 'build-installer.ps1')
