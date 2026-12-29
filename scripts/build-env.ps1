#Requires -Version 5.1
<#
.SYNOPSIS
    Configures the Windows build environment for whisper-rs.

.DESCRIPTION
    whisper-rs-sys runs bindgen against whisper.h and builds whisper.cpp with
    CMake. Its bundled bindings are Linux ABI, so Windows builds must generate
    bindings with libclang and the MSVC + Windows SDK headers.

    Dot-source this script before running Cargo or Tauri on Windows:

        . .\scripts\build-env.ps1

    It sets LIBCLANG_PATH, CLANG_PATH, BINDGEN_EXTRA_CLANG_ARGS and puts LLVM
    and Visual Studio's CMake on PATH. In GitHub Actions it also writes the
    variables to GITHUB_ENV / GITHUB_PATH so later steps see them.

    LLVM is a build-only tool. It is never bundled into the installer and
    installed users never need it.
#>

function Get-VsInstallPaths {
    $paths = New-Object System.Collections.Generic.List[string]
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (Test-Path -LiteralPath $vswhere) {
        $found = & $vswhere -latest -products * -property installationPath 2>$null
        foreach ($path in @($found)) {
            if ($path -and (Test-Path -LiteralPath $path)) {
                $paths.Add($path)
            }
        }
    }

    $roots = @(
        (Join-Path $env:ProgramFiles 'Microsoft Visual Studio'),
        (Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio')
    )
    foreach ($root in $roots) {
        if (-not $root -or -not (Test-Path -LiteralPath $root)) {
            continue
        }
        $years = Get-ChildItem -LiteralPath $root -Directory -ErrorAction SilentlyContinue
        foreach ($year in $years) {
            $editions = Get-ChildItem -LiteralPath $year.FullName -Directory -ErrorAction SilentlyContinue
            foreach ($edition in $editions) {
                $paths.Add($edition.FullName)
            }
        }
    }

    return $paths | Select-Object -Unique
}

function Get-VersionSortKey {
    param([string]$Name)
    $parsed = $null
    if ([version]::TryParse($Name, [ref]$parsed)) {
        return $parsed
    }
    return [version]'0.0'
}

function Resolve-LlvmBin {
    $candidates = New-Object System.Collections.Generic.List[string]
    if ($env:LIBCLANG_PATH) { $candidates.Add($env:LIBCLANG_PATH) }
    if ($env:LLVM_PATH) { $candidates.Add((Join-Path $env:LLVM_PATH 'bin')) }
    $candidates.Add((Join-Path $env:ProgramFiles 'LLVM\bin'))
    if (${env:ProgramFiles(x86)}) {
        $candidates.Add((Join-Path ${env:ProgramFiles(x86)} 'LLVM\bin'))
    }
    $clangCmd = Get-Command clang.exe -ErrorAction SilentlyContinue
    if ($clangCmd) {
        $candidates.Add((Split-Path -Parent $clangCmd.Source))
    }

    foreach ($candidate in $candidates) {
        if (-not $candidate) { continue }
        if (Test-Path -LiteralPath (Join-Path $candidate 'libclang.dll')) {
            return (Resolve-Path -LiteralPath $candidate).Path
        }
    }
    return $null
}

function Resolve-MsvcInclude {
    $candidates = New-Object System.Collections.Generic.List[string]
    if ($env:VCToolsInstallDir) {
        $candidates.Add((Join-Path $env:VCToolsInstallDir 'include'))
    }

    foreach ($vs in Get-VsInstallPaths) {
        $msvcRoot = Join-Path $vs 'VC\Tools\MSVC'
        if (-not (Test-Path -LiteralPath $msvcRoot)) { continue }
        $versions = Get-ChildItem -LiteralPath $msvcRoot -Directory -ErrorAction SilentlyContinue |
            Sort-Object -Property @{ Expression = { Get-VersionSortKey $_.Name } } -Descending
        foreach ($version in $versions) {
            $candidates.Add((Join-Path $version.FullName 'include'))
        }
    }

    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate)) {
            return (Resolve-Path -LiteralPath $candidate).Path
        }
    }
    return $null
}

function Resolve-SdkIncludeRoot {
    $roots = New-Object System.Collections.Generic.List[string]
    if ($env:WindowsSdkDir) {
        $roots.Add((Join-Path $env:WindowsSdkDir 'Include'))
    }
    if (${env:ProgramFiles(x86)}) {
        $roots.Add((Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\Include'))
    }

    foreach ($root in $roots) {
        if (-not $root -or -not (Test-Path -LiteralPath $root)) { continue }
        $versions = Get-ChildItem -LiteralPath $root -Directory -ErrorAction SilentlyContinue |
            Sort-Object -Property @{ Expression = { Get-VersionSortKey $_.Name } } -Descending
        foreach ($version in $versions) {
            if ((Test-Path -LiteralPath (Join-Path $version.FullName 'ucrt')) -and
                (Test-Path -LiteralPath (Join-Path $version.FullName 'um'))) {
                return $version.FullName
            }
        }
    }
    return $null
}

function Resolve-CmakeBin {
    $cmakeCmd = Get-Command cmake.exe -ErrorAction SilentlyContinue
    if ($cmakeCmd) {
        return (Split-Path -Parent $cmakeCmd.Source)
    }

    foreach ($vs in Get-VsInstallPaths) {
        $candidate = Join-Path $vs 'Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin'
        if (Test-Path -LiteralPath (Join-Path $candidate 'cmake.exe')) {
            return $candidate
        }
    }
    return $null
}

function Add-GitHubFileLine {
    param([string]$Path, [string]$Line)
    [System.IO.File]::AppendAllText(
        $Path,
        $Line + "`n",
        [System.Text.UTF8Encoding]::new($false)
    )
}

$llvmBin = Resolve-LlvmBin
if (-not $llvmBin) {
    throw 'LLVM/libclang was not found. Install LLVM (winget install --id LLVM.LLVM --exact) or set LIBCLANG_PATH to the folder containing libclang.dll.'
}

$msvcInclude = Resolve-MsvcInclude
if (-not $msvcInclude) {
    throw 'MSVC C++ headers were not found. Install Visual Studio or Build Tools with the C++ workload.'
}

$sdkInclude = Resolve-SdkIncludeRoot
if (-not $sdkInclude) {
    throw 'Windows SDK headers were not found under Windows Kits\10\Include.'
}

$clangArgs = @('--target=x86_64-pc-windows-msvc', ('-isystem "{0}"' -f $msvcInclude))
foreach ($sdkPart in @('ucrt', 'shared', 'um', 'winrt', 'cppwinrt')) {
    $sdkPartDir = Join-Path $sdkInclude $sdkPart
    if (Test-Path -LiteralPath $sdkPartDir) {
        $clangArgs += ('-isystem "{0}"' -f $sdkPartDir)
    }
}
$clangArgsLine = $clangArgs -join ' '

$env:LIBCLANG_PATH = $llvmBin
$clangExe = Join-Path $llvmBin 'clang.exe'
if (Test-Path -LiteralPath $clangExe) {
    $env:CLANG_PATH = $clangExe
} else {
    Remove-Item Env:CLANG_PATH -ErrorAction SilentlyContinue
}
$env:BINDGEN_EXTRA_CLANG_ARGS = $clangArgsLine

$pathParts = @($env:PATH -split ';' | Where-Object { $_ })
if ($pathParts -notcontains $llvmBin) {
    $env:PATH = "$llvmBin;$env:PATH"
}
$cmakeBin = Resolve-CmakeBin
if ($cmakeBin -and ($pathParts -notcontains $cmakeBin)) {
    $env:PATH = "$cmakeBin;$env:PATH"
}

if ($env:GITHUB_ENV) {
    Add-GitHubFileLine -Path $env:GITHUB_ENV -Line "LIBCLANG_PATH=$llvmBin"
    if ($env:CLANG_PATH) {
        Add-GitHubFileLine -Path $env:GITHUB_ENV -Line "CLANG_PATH=$($env:CLANG_PATH)"
    }
    Add-GitHubFileLine -Path $env:GITHUB_ENV -Line "BINDGEN_EXTRA_CLANG_ARGS=$clangArgsLine"
}
if ($env:GITHUB_PATH) {
    Add-GitHubFileLine -Path $env:GITHUB_PATH -Line $llvmBin
    if ($cmakeBin) {
        Add-GitHubFileLine -Path $env:GITHUB_PATH -Line $cmakeBin
    }
}

Write-Host "Build environment ready: LLVM '$llvmBin', MSVC '$msvcInclude', SDK '$sdkInclude'."
