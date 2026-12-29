[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot

$userCargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (-not (Get-Command cargo.exe -ErrorAction SilentlyContinue)) {
    if (Test-Path -LiteralPath (Join-Path $userCargoBin 'cargo.exe')) {
        $env:Path = "$userCargoBin;$env:Path"
    }
}

if (-not (Get-Command gcc.exe -ErrorAction SilentlyContinue)) {
    $mingwCandidates = @(
        'C:\QMK_MSYS\mingw64\bin',
        'C:\msys64\mingw64\bin',
        'C:\mingw64\bin'
    )
    foreach ($dir in $mingwCandidates) {
        if (Test-Path -LiteralPath (Join-Path $dir 'gcc.exe')) {
            $env:Path = "$dir;$env:Path"
            break
        }
    }
}

$localCargoHome = Join-Path $PSScriptRoot '.cargo_home'
$siblingCargoHome = Join-Path (Split-Path -Parent $PSScriptRoot) 'CatCursor\.cargo_home'
if (-not $env:CARGO_HOME) {
    if (Test-Path -LiteralPath $localCargoHome) {
        $env:CARGO_HOME = $localCargoHome
    } elseif (Test-Path -LiteralPath $siblingCargoHome) {
        $env:CARGO_HOME = $siblingCargoHome
    }
}

& cargo.exe build --release --bins
if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }

Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'target\release\CakeCursor.exe') -Destination (Join-Path $PSScriptRoot 'CakeCursor.exe') -Force
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'target\release\CakeEditor.exe') -Destination (Join-Path $PSScriptRoot 'CakeEditor.exe') -Force
Write-Host "Built standalone binaries:"
Write-Host "  $(Join-Path $PSScriptRoot 'CakeCursor.exe')"
Write-Host "  $(Join-Path $PSScriptRoot 'CakeEditor.exe')"
