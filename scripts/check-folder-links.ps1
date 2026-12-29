#Requires -Version 7.4
# Only create junctions in a new disposable fixture. Remove the junctions themselves.
$ErrorActionPreference = 'Stop'
if (-not $IsWindows) { throw 'This check uses Windows directory junctions.' }
$target = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../target')).Path
$cli = Join-Path $target 'release/crabwise-cli.exe'
$root = Join-Path $target ('folder-links-' + [guid]::NewGuid().ToString('N'))
$left = Join-Path $root 'left'
$right = Join-Path $root 'right'
$outside = Join-Path $root 'outside'
$cycle = Join-Path $left 'cycle'
$escape = Join-Path $right 'escape'
New-Item -ItemType Directory -Path $left, $right, $outside | Out-Null
Set-Content -LiteralPath (Join-Path $outside 'unrelated.txt') -Value 'outside'
try {
    New-Item -ItemType Junction -Path $cycle -Target $left | Out-Null
    New-Item -ItemType Junction -Path $escape -Target $outside | Out-Null
    $report = & $cli folders --format json $left $right | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or $report.counts.skipped -ne 2 -or $report.entries.Count -ne 2) {
        throw 'Expected two skipped junctions and no traversed children.'
    }
    $report = & $cli folders --format json $escape $left | ConvertFrom-Json
    if ($LASTEXITCODE -ne 2 -or $report.counts.error -ne 1 -or $report.inventory_complete) {
        throw 'A junction must not be accepted as a scan root.'
    }
    Write-Output 'OK. Cycle and external junction skipped. Linked root rejected.'
} finally {
    foreach ($link in $cycle, $escape) {
        $item = Get-Item -LiteralPath $link -Force -ErrorAction SilentlyContinue
        if ($item -and $item.LinkType -eq 'Junction' -and $item.FullName -eq $link) {
            Remove-Item -LiteralPath $link -Force
        }
    }
}
exit 0
