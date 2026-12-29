#requires -Version 7.4
# PowerShell 7.4+ redirects native stdout to files without transcoding it.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$repo = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $repo ('target/release/crabwise-cli' + $(if ($IsWindows) { '.exe' }))
$fixtures = Join-Path $repo 'fixtures'
$pairs = @(
    @('d01-empty.txt', 'd01-blank.txt'),
    @('d02-body.txt', 'd02-edges.txt'),
    @('d03-left.txt', 'd03-right.txt'),
    @('d05-left.txt', 'd05-right.txt'),
    @('d06-left.txt', 'd06-right.txt'),
    @('d09-left.txt', 'd09-right.txt'),
    @('p04-left.java', 'p04-right.java'),
    @('q01-left.txt', 'q01-right.txt')
)

$work = [IO.Directory]::CreateTempSubdirectory('crabwise-patch-').FullName
$old = Join-Path $work 'left.txt'
$new = Join-Path $work 'right.txt'
$patch = Join-Path $work 'changes.diff'
$checked = 0
Push-Location -LiteralPath $work
try {
    foreach ($pair in $pairs) {
        foreach ($direction in 0, 1) {
            $source = Join-Path $fixtures $pair[$direction]
            $expected = Join-Path $fixtures $pair[1 - $direction]
            foreach ($context in 0, 3) {
                [IO.File]::Copy($source, $old, $true)
                [IO.File]::Copy($expected, $new, $true)
                & $exe diff -U $context left.txt right.txt > $patch
                if ($LASTEXITCODE -ne 1) { throw "diff failed for $source" }

                # Git patches the destination path. Start with the original bytes.
                [IO.File]::Copy($old, $new, $true)
                git -c core.autocrlf=false apply --no-index --unidiff-zero --whitespace=nowarn -p0 changes.diff
                if ($LASTEXITCODE -ne 0) { throw "git apply failed for $source with -U $context" }
                if (![Linq.Enumerable]::SequenceEqual([IO.File]::ReadAllBytes($expected), [IO.File]::ReadAllBytes($new))) {
                    throw "Unexpected bytes for $expected with -U $context"
                }
                $checked++
            }
        }
    }
    Write-Output "$checked patches applied and verified byte for byte."
} finally {
    Pop-Location
    foreach ($file in $old, $new, $patch) { [IO.File]::Delete($file) }
    [IO.Directory]::Delete($work)
}
