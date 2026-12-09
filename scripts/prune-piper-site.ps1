#Requires -Version 5.1
<#
.SYNOPSIS
    Removes optional Piper language data that an English-only build never loads.

.DESCRIPTION
    src-tauri/piper-site holds a pip --target install of piper-tts and its
    dependencies. It ships about 26 MB of models for Hebrew niqqud
    (piper/hebrew, 21 MB) and Arabic diacritics (piper/tashkeel/model.onnx,
    4.8 MB), plus the training code (piper/train). SpeakIt reads English only,
    and piper 1.8 imports both models lazily inside the Hebrew and Arabic
    phonemizer branches, so removing them cannot affect an English voice.

    Without this step the 0.5.0 installer is about 57 MB instead of the
    <= 40 MB gate in docs/PHASES.md Phase 12.

    To restore the full piper-site, reinstall it:
      python -m pip install --target src-tauri/piper-site piper-tts==1.8.0

.PARAMETER DryRun
    Report what would be removed without deleting anything.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts/prune-piper-site.ps1

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts/prune-piper-site.ps1 -DryRun
#>
[CmdletBinding()]
param(
    [switch]$DryRun
)

$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot

# Relative paths inside the bundled Python packages.
$targets = @(
    'src-tauri\piper-site\piper\hebrew',
    'src-tauri\piper-site\piper\tashkeel\model.onnx',
    'src-tauri\piper-site\piper\train'
)

function Get-TargetSize {
    param([string]$Path)
    if (Test-Path -LiteralPath $Path -PathType Container) {
        $sum = (Get-ChildItem -LiteralPath $Path -Recurse -File -ErrorAction SilentlyContinue |
                Measure-Object -Property Length -Sum).Sum
        if ($null -eq $sum) { return 0 }
        return [long]$sum
    }
    return (Get-Item -LiteralPath $Path).Length
}

$removedBytes = 0
foreach ($relative in $targets) {
    $path = Join-Path $repoRoot $relative
    if (-not (Test-Path -LiteralPath $path)) {
        Write-Host "Already absent: $relative"
        continue
    }

    $size = Get-TargetSize -Path $path
    if ($DryRun) {
        Write-Host ("Would remove {0} ({1:N1} MB)" -f $relative, ($size / 1MB))
        $removedBytes += $size
        continue
    }

    Remove-Item -LiteralPath $path -Recurse -Force
    if (Test-Path -LiteralPath $path) {
        throw "Could not remove '$relative'."
    }
    Write-Host ("Removed {0} ({1:N1} MB)" -f $relative, ($size / 1MB))
    $removedBytes += $size
}

Write-Host ("Optional Piper language data: {0:N1} MB {1}." -f ($removedBytes / 1MB), $(if ($DryRun) { 'to remove' } else { 'removed' }))
