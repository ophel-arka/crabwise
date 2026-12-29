#Requires -Version 5.1
# Extract the optional resources next to the Windows desktop executables.
param([string] $Folder = $PSScriptRoot, [switch] $NoWindow)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $Folder).Path
$cli = 'crabwise-cli.exe'
$desktop = 'crabwise.exe'
$version = (Get-Item -LiteralPath (Join-Path $root $desktop)).VersionInfo
if ($version.OriginalFilename -cne $desktop -or
    (Get-Content -LiteralPath "$root\LICENSE" -TotalCount 1) -cne 'MIT License') {
    throw 'Unexpected desktop package.'
}

# Restrict the child processes to Windows and a new, empty profile.
$profileDir = Join-Path ([IO.Path]::GetTempPath()) "crabwise-$([guid]::NewGuid())"
$null = New-Item -Path $profileDir -ItemType Directory
$scratch = Join-Path $profileDir 'temp'
$null = New-Item -Path $scratch -ItemType Directory
function New-CrabwiseTestProcess([string] $Program, [string] $Arguments, [string] $WorkingFolder = $root) {
    $start = New-Object System.Diagnostics.ProcessStartInfo
    $start.FileName = Join-Path $root $Program
    $start.Arguments = $Arguments
    $start.WorkingDirectory = $WorkingFolder
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.EnvironmentVariables.Clear()
    $start.EnvironmentVariables['SystemRoot'] = $env:SystemRoot
    $start.EnvironmentVariables['WINDIR'] = $env:SystemRoot
    $start.EnvironmentVariables['PATH'] = "$env:SystemRoot\System32"
    foreach ($key in 'APPDATA','LOCALAPPDATA','USERPROFILE') {
        $start.EnvironmentVariables[$key] = $profileDir
    }
    $start.EnvironmentVariables['TEMP'] = $scratch
    $start.EnvironmentVariables['TMP'] = $scratch
    [Diagnostics.Process]::Start($start)
}
function Test-CrabwiseCommand([string] $Arguments, [int] $Expected) {
    $process = New-CrabwiseTestProcess $cli $Arguments
    try {
        if (-not $process.WaitForExit(15000) -or $process.ExitCode -ne $Expected) {
            throw "Unexpected result for $Arguments"
        }
    } finally {
        if (-not $process.HasExited) { $process.Kill() }
        $process.Dispose()
    }
}
function Test-CrabwiseWindow([string] $Arguments, [string] $WorkingFolder) {
    $gui = New-CrabwiseTestProcess $desktop $Arguments $WorkingFolder
    try {
        for ($n = 0; $n -lt 150 -and -not $gui.HasExited; $n++) {
            Start-Sleep -Milliseconds 100
            $gui.Refresh()
            if ($gui.MainWindowHandle -ne 0 -and $gui.Responding) { break }
        }
        if ($gui.HasExited -or $gui.MainWindowHandle -eq 0 -or -not $gui.Responding) {
            throw "No responsive desktop window for $Arguments"
        }
        Start-Sleep -Milliseconds 800
        if (-not $gui.CloseMainWindow() -or -not $gui.WaitForExit(10000) -or $gui.ExitCode -ne 0) {
            throw 'The test window did not close normally.'
        }
    } finally {
        if (-not $gui.HasExited) { $gui.Kill() }
        $gui.Dispose()
    }
}
try {
    $notices = Get-Content -Raw -Encoding UTF8 -LiteralPath "$root\licenses\NOTICE.txt"
    if ($notices -notmatch 'gpui-0\.' -or $notices -notmatch 'fluent-bundle-0\.') {
        throw 'Missing desktop dependency notices.'
    }
    Test-CrabwiseCommand '--version' 0
    Test-CrabwiseCommand 'compare examples/diff/before/orders.py examples/diff/after/orders.py' 1
    Test-CrabwiseCommand 'compare fixtures/q01-left.txt fixtures/q01-right.txt' 1
    Test-CrabwiseCommand 'table fixtures/t10-left.csv fixtures/t10-right.tsv --key id' 1
    Test-CrabwiseCommand 'folders fixtures fixtures' 0
    $grammars = Join-Path $profileDir 'Crabwise\grammars'
    if (Test-Path -LiteralPath $grammars) { throw 'Unexpected grammar library from a default CLI command.' }
    if (-not $NoWindow) {
        Test-CrabwiseWindow '' $root
        Test-CrabwiseWindow '--merge' $root
        $settings = Join-Path $profileDir 'Crabwise\settings.json'
        if (Test-Path -LiteralPath $settings) {
            $saved = Get-Content -Raw -Encoding UTF8 -LiteralPath $settings | ConvertFrom-Json
            if ($saved.recent_sessions) { throw 'Empty startup created a recent session.' }
        }
        Test-CrabwiseWindow '--table fixtures/t10-left.csv fixtures/t10-right.tsv --key id' $root
    } else {
        Test-CrabwiseCommand 'profiles --user-grammars --show rust' 0
    }
    if (@(Get-ChildItem -LiteralPath $grammars -Filter '*.json' -File).Count -ne 19) {
        throw 'Missing factory grammars in isolated profile.'
    }
    Copy-Item -LiteralPath (Join-Path $root 'examples\grammars\notes.json') -Destination $grammars
    $leftNote = Join-Path $scratch 'a.notes'
    $rightNote = Join-Path $scratch 'b.notes'
    [IO.File]::WriteAllText($leftNote, 'section one # A')
    [IO.File]::WriteAllText($rightNote, 'section one # B')
    $noteArgs = 'compare --ignore-unimportant "{0}" "{1}"' -f $leftNote, $rightNote
    Test-CrabwiseCommand "$noteArgs --user-grammars" 0
    Test-CrabwiseCommand $noteArgs 1
    if (-not $NoWindow) {
        # Existing preferences and history should survive opening another comparison.
        $null = [IO.Directory]::CreateDirectory((Split-Path -Parent $settings))
        $prior = @("$root\fixtures\q01-left.txt", "$root\fixtures\q01-right.txt")
        $previous = @{ dark = $true; language = 'it'; accent = 'Blue'; font_size = 17; diff_view = 'unified' }
        $previous.recent_sessions = @(,$prior)
        [IO.File]::WriteAllText($settings, ($previous | ConvertTo-Json -Depth 4))
        $custom = Join-Path $grammars 'notes.json'
        $example = Join-Path $root 'examples\grammars\notes.json'
        $expectedHash = (Get-FileHash -LiteralPath $example).Hash
        [IO.File]::WriteAllText("$profileDir\diff", 'left')
        [IO.File]::WriteAllText("$profileDir\merge", 'right')
        Test-CrabwiseWindow 'diff merge' $profileDir
        $saved = Get-Content -Raw -Encoding UTF8 -LiteralPath $settings | ConvertFrom-Json
        if (-not $saved.dark -or $saved.language -ne 'it' -or $saved.font_size -ne 17 -or
            $saved.accent -ne 'Blue' -or $saved.diff_view -ne 'unified' -or
            (Get-FileHash -LiteralPath $custom).Hash -ne $expectedHash -or
            $saved.recent_sessions.Count -ne 2 -or
            $saved.recent_sessions[0][0] -ne "$profileDir\diff" -or
            $saved.recent_sessions[0][1] -ne "$profileDir\merge" -or
            ($saved.recent_sessions[1] -join '|') -ne ($prior -join '|')) {
            throw 'Desktop file arguments, preferences or recent sessions changed unexpectedly.'
        }
    }
    Write-Output "Verified $($version.ProductVersion), window tested: $(-not $NoWindow)"
} finally {
    $expectedParent = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\')
    if ([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($profileDir)) -eq $expectedParent -and
        [IO.Path]::GetFileName($profileDir) -match '^crabwise-[0-9a-f-]{36}$') {
        Remove-Item -LiteralPath $profileDir -Recurse -Force
    }
}
