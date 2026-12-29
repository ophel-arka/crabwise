#Requires -Version 7.4
# Dot-source this file to select MSVC for this PowerShell session only.
[CmdletBinding()]
param(
    [switch] $Setup,
    [string] $ToolsRoot
)
if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64') {
    throw 'This build requires Windows x64.'
}
if ($MyInvocation.InvocationName -ne '.') {
    throw 'Use dot sourcing to configure this session: . .\scripts\msvc.ps1'
}

function Initialize-CrabwiseMsvc {
    $toolchain = '1.100.1-x86_64-pc-windows-msvc'
    if ($Setup) {
        rustup toolchain install $toolchain --profile minimal --component rustfmt --component clippy --no-self-update
        if ($LASTEXITCODE) { throw 'MSVC Rust toolchain installation failed.' }
    }
    if (-not (rustup toolchain list | Where-Object { $_.Split(' ')[0] -eq $toolchain })) {
        throw "Run . .\scripts\msvc.ps1 -Setup to install $toolchain."
    }
    if ($null -ne $env:RUSTFLAGS -or $null -ne $env:CARGO_ENCODED_RUSTFLAGS) {
        throw 'RUSTFLAGS or CARGO_ENCODED_RUSTFLAGS would override the portable build flags. Use a clean shell.'
    }

    if ($ToolsRoot) {
        # Existing unpacked VC and SDK trees, e.g. an isolated build agent.
        $root = (Resolve-Path -LiteralPath $ToolsRoot).Path
        $vc = Get-ChildItem -LiteralPath "$root\VC\Tools\MSVC" -Directory |
            Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
        $sdk = Join-Path $root 'sdk'
        $sdkVersion = (Get-ChildItem -LiteralPath "$sdk\Include" -Directory |
            Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1).Name
        $tools = $vc.FullName
        foreach ($file in @("$tools\bin\Hostx64\x64\cl.exe", "$tools\bin\Hostx64\x64\link.exe",
                           "$tools\lib\x64\libcmt.lib", "$tools\lib\x64\msvcrt.lib",
                           "$sdk\Lib\$sdkVersion\ucrt\x64\libucrt.lib", "$sdk\Lib\$sdkVersion\um\x64\kernel32.lib",
                           "$sdk\bin\$sdkVersion\x64\rc.exe", "$sdk\bin\$sdkVersion\x64\fxc.exe")) {
            if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing $file" }
        }
        $env:PATH = "$tools\bin\Hostx64\x64;$sdk\bin\$sdkVersion\x64;$env:PATH"
        $env:INCLUDE = "$tools\include;$sdk\Include\$sdkVersion\ucrt;$sdk\Include\$sdkVersion\shared;$sdk\Include\$sdkVersion\um;$sdk\Include\$sdkVersion\winrt"
        $env:LIB = "$tools\lib\x64;$sdk\Lib\$sdkVersion\ucrt\x64;$sdk\Lib\$sdkVersion\um\x64"
        $env:VCINSTALLDIR = "$root\VC\"
        $env:VCToolsInstallDir = "$tools\"
        $env:WindowsSdkDir = "$sdk\"
        $env:WindowsSDKVersion = "$sdkVersion\"
        $env:VSCMD_ARG_HOST_ARCH = 'x64'
        $env:VSCMD_ARG_TGT_ARCH = 'x64'
    } elseif ($env:VSCMD_ARG_TGT_ARCH -ne 'x64') {
        $vswhere = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio\Installer\vswhere.exe'
        if (Test-Path -LiteralPath $vswhere) {
            $vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        }
        if (-not $vs) { throw 'Install Visual Studio Build Tools with Desktop development with C++ and Windows SDK.' }
        Import-Module "$vs\Common7\Tools\Microsoft.VisualStudio.DevShell.dll"
        Enter-VsDevShell -VsInstallPath $vs -SkipAutomaticLocation -DevCmdArguments '-arch=x64 -host_arch=x64'
    }

    foreach ($exe in 'cl.exe', 'link.exe', 'rc.exe', 'fxc.exe', 'dumpbin.exe') {
        if (-not (Get-Command $exe -CommandType Application -ErrorAction SilentlyContinue)) {
            throw "Missing $exe. Check C++ x64 tools and Windows SDK."
        }
    }
    $env:GPUI_FXC_PATH = (Get-Command fxc.exe -CommandType Application).Source
    $env:RC = (Get-Command rc.exe -CommandType Application).Source
    $env:RUSTUP_TOOLCHAIN = $toolchain
    rustc --version
    if ($LASTEXITCODE) { throw "Cannot use $toolchain" }
    Write-Host "MSVC x64 $env:VCToolsInstallDir / Windows SDK $env:WindowsSDKVersion"
}
Initialize-CrabwiseMsvc
