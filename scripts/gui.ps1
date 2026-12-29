#Requires -Version 7.4
param(
    [Parameter(Position=0)]
    [ValidateSet('build', 'test', 'model', 'parity', 'window', 'clippy', 'run')]
    [string] $Command = 'build',
    [switch] $Release,
    [switch] $Measure,
    [switch] $Dpi,
    [switch] $Offline,
    [switch] $Setup,
    [string[]] $GuiArgs = @(),
    [Parameter(ValueFromRemainingArguments)]
    [string[]] $RemainingArgs = @()
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $root 'crates/crabwise-gui/Cargo.toml'
$toolsDir = Join-Path $root 'target/tools'

function Get-VerifiedArchive {
    param([string] $Path, [string] $Url, [string] $Sha256)
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        $partial = "$Path.partial"
        Invoke-WebRequest -Uri $Url -OutFile $partial -ErrorAction Stop
        if ((Get-FileHash -LiteralPath $partial -Algorithm SHA256).Hash -ne $Sha256) {
            Remove-Item -LiteralPath $partial
            throw "SHA256 mismatch for $Url"
        }
        Move-Item -LiteralPath $partial -Destination $Path
    }
    if ((Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -ne $Sha256) {
        throw "SHA256 mismatch for $Path"
    }
}

function Assert-MicrosoftSignature {
    param([string] $Path)
    $signature = Get-AuthenticodeSignature -LiteralPath $Path
    if ($signature.Status -ne 'Valid' -or
        $signature.SignerCertificate.Subject -notmatch '(^|,\s*)O=Microsoft Corporation(,|$)') {
        throw "Invalid Microsoft Authenticode signature: $Path ($($signature.Status))"
    }
}

$envNames = @('PATH', 'CC', 'CXX', 'AR', 'CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER', 'RUSTFLAGS', 'GPUI_FXC_PATH', 'CRABWISE_CLI')
$savedEnv = @{}
foreach ($name in $envNames) {
    $savedEnv[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
}

Push-Location $root
try {
    $hostLine = rustc -vV | Where-Object { $_ -like 'host:*' }
    if ($LASTEXITCODE -ne 0 -or -not $hostLine) {
        throw 'Could not determine Rust host target.'
    }
    if ($hostLine -eq 'host: x86_64-pc-windows-gnu') {
        $llvmName = 'llvm-mingw-20261202-ucrt-x86_64'
        $llvmBin = Join-Path $toolsDir "$llvmName/bin"
        $fxc = Join-Path $toolsDir 'fxc.exe'
        $d3d = Join-Path $toolsDir 'd3dcompiler_47.dll'
        $llvmRequired = @('x86_64-w64-mingw32-clang.exe', 'x86_64-w64-mingw32-clang++.exe', 'llvm-ar.exe')
        $llvmMissing = $llvmRequired | Where-Object {
            -not (Test-Path -LiteralPath (Join-Path $llvmBin $_) -PathType Leaf)
        }

        if ($llvmMissing -or -not (Test-Path -LiteralPath $fxc -PathType Leaf) -or
            -not (Test-Path -LiteralPath $d3d -PathType Leaf)) {
            if (-not $Setup) {
                throw 'Portable build tools are missing. Run scripts/gui.ps1 -Setup to provision them.'
            }
            if ($Offline) {
                throw '-Setup requires network access when archives are missing. Remove -Offline to provision tools.'
            }
            New-Item -ItemType Directory -Path $toolsDir -Force | Out-Null
            if ($llvmMissing) {
                $archive = Join-Path $toolsDir "$llvmName.zip"
                Get-VerifiedArchive $archive "https://github.com/mstorsjo/llvm-mingw/releases/download/20261202/$llvmName.zip" '89853ceeae5863c9e69b13576d0da910b586aff5b250a3a4c2951cd71b497158'
                Expand-Archive -LiteralPath $archive -DestinationPath $toolsDir -Force
            }
            if (-not (Test-Path -LiteralPath $fxc -PathType Leaf) -or
                -not (Test-Path -LiteralPath $d3d -PathType Leaf)) {
                $package = 'microsoft.windows.sdk.cpp.10.0.26100.9457.nupkg'
                $archive = Join-Path $toolsDir $package
                Get-VerifiedArchive $archive "https://api.nuget.org/v3-flatcontainer/microsoft.windows.sdk.cpp/10.0.26100.9457/$package" '1C8B332ABBA402808880DDBA4D70E663F834DED44CF4771A2C191E9485E7CDCD'
                $zip = [IO.Compression.ZipFile]::OpenRead($archive)
                try {
                    $members = @{
                        'c/bin/10.0.26100.0/x64/fxc.exe' = $fxc
                        'c/Redist/D3D/x64/d3dcompiler_47.dll' = $d3d
                    }
                    foreach ($member in $members.Keys) {
                        $entry = $zip.GetEntry($member)
                        if ($null -eq $entry) { throw "SDK archive is missing $member" }
                        $destination = $members[$member]
                        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $destination, $true)
                        Assert-MicrosoftSignature $destination
                    }
                } finally {
                    $zip.Dispose()
                }
            }
        }

        Assert-MicrosoftSignature $fxc
        Assert-MicrosoftSignature $d3d
        $env:PATH = "$llvmBin;$env:PATH"
        $env:CC = 'x86_64-w64-mingw32-clang'
        $env:CXX = 'x86_64-w64-mingw32-clang++'
        $env:AR = 'llvm-ar'
        # LLD handles the combined Windows import tables. Use Rust's own CRT
        # and GCC runtime archives with the LLVM-MinGW compiler driver.
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $env:CC
        $env:RUSTFLAGS = "$env:RUSTFLAGS -C link-self-contained=yes".Trim()
        $env:GPUI_FXC_PATH = (Resolve-Path -LiteralPath $fxc).Path
    } elseif ($hostLine -notin 'host: x86_64-pc-windows-msvc', 'host: x86_64-unknown-linux-gnu') {
        throw "Unsupported Rust host: $hostLine"
    }

    $applicationArgs = @($GuiArgs) + @($RemainingArgs)
    if ($applicationArgs.Count -gt 0 -and $applicationArgs[0] -eq '--') {
        $applicationArgs = @($applicationArgs | Select-Object -Skip 1)
    }
    if ($applicationArgs.Count -gt 0 -and $Command -ne 'run') {
        throw 'GUI arguments require the run command.'
    }

    $action = switch ($Command) {
        'model' { 'test' }
        'parity' { 'test' }
        'window' { 'test' }
        default { $Command }
    }
    $cargoArgs = @($action, '--locked', '--manifest-path', $manifest)
    if ($Release) { $cargoArgs += '--release' }
    if ($Command -eq 'model') { $cargoArgs += @('--no-default-features', '--tests') }
    if ($Measure) { $cargoArgs += @('--features', 'measure-gui') }
    if ($Dpi) {
        if ($Command -ne 'window') { throw '-Dpi requires the window test.' }
        $cargoArgs += @('--features', 'dpi-tests')
    }
    if ($Offline) { $cargoArgs += '--offline' }
    if ($applicationArgs.Count -gt 0) { $cargoArgs += @('--') + $applicationArgs }
    if ($Command -eq 'window') { $cargoArgs += @('--bin', 'crabwise', '--', '--ignored', '--test-threads=1', '--no-capture') }
    if ($Command -eq 'clippy') { $cargoArgs += @('--all-targets', '--', '-D', 'warnings') }
    if ($Command -eq 'parity') {
        $cli = if ($IsWindows) { 'crabwise-cli.exe' } else { 'crabwise-cli' }
        $env:CRABWISE_CLI = (Resolve-Path -LiteralPath "target/release/$cli").Path
        $cargoArgs += @('--test', 'cli_parity', '--test', 'merge_parity', '--test', 'folder_parity', '--test', 'hex_parity', '--test', 'table_parity', '--', '--ignored')
    }
    cargo @cargoArgs
    $exitCode = $LASTEXITCODE
} finally {
    foreach ($name in $envNames) {
        # An empty RUSTFLAGS overrides the target's flags, including MSVC's static CRT.
        if ($null -eq $savedEnv[$name]) {
            Remove-Item -LiteralPath "Env:$name" -ErrorAction SilentlyContinue
        } else {
            [Environment]::SetEnvironmentVariable($name, $savedEnv[$name], 'Process')
        }
    }
    Pop-Location
}
exit $exitCode
