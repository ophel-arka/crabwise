#requires -Version 7.4
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$root = Split-Path -Parent $PSScriptRoot
$schema = Join-Path $root 'docs/report-v1.schema.json'
$exe = Join-Path $root ('target/release/crabwise-cli' + $(if ($IsWindows) { '.exe' }))
$fixtures = Join-Path $root 'fixtures'
foreach ($name in 'comparison', 'merge') {
    $file = Join-Path $fixtures "contracts/$name-v1.json"
    if (!(Test-Json -LiteralPath $file -SchemaFile $schema)) { throw "Invalid snapshot $name" }
}
$left = Join-Path $fixtures 'q01-left.txt'
$right = Join-Path $fixtures 'q01-right.txt'
$base = Join-Path $fixtures 'm09-base.txt'
$one = Join-Path $fixtures 'm09-left.txt'
$two = Join-Path $fixtures 'm09-right.txt'
foreach ($algorithm in 'standard', 'myers', 'position', 'patience') {
    $options = @('--format', 'json', '--algorithm', $algorithm)
    $comparison = & $exe diff @options --diagnostics --inline --profile cpp --replace A B $left $right
    if ($LASTEXITCODE -ne 1 -or !(Test-Json -Json $comparison -SchemaFile $schema)) {
        throw "Invalid comparison for $algorithm"
    }
    # Unresolved without markers produces only the JSON report on stderr.
    $merge = & $exe merge @options --conflicts direct --base $base $one $two 2>&1
    if ($LASTEXITCODE -ne 1 -or !(Test-Json -Json "$merge" -SchemaFile $schema)) {
        throw "Invalid merge for $algorithm"
    }
}
foreach ($encoding in 'windows-1252','iso-8859-1','iso-8859-15','windows-1250','windows-1251','cp850','cp437','shift_jis','gb18030') {
    $legacy = & $exe diff --format json --encoding $encoding $left $right
    if ($LASTEXITCODE -ne 1 -or !(Test-Json -Json $legacy -SchemaFile $schema)) {
        throw "Invalid encoding in comparison report for $encoding"
    }
}
foreach ($encoding in 'utf16-le-no-bom','utf16-be-no-bom','iso-8859-1') {
    $merge = & $exe merge --format json --base $base $one $two --output-encoding $encoding 2>&1
    if ($LASTEXITCODE -ne 1 -or !(Test-Json -Json "$merge" -SchemaFile $schema)) {
        throw "Invalid output encoding in merge report for $encoding"
    }
}
$bad = $comparison | ConvertFrom-Json
$bad.schema_version = 2
if (Test-Json -Json ($bad | ConvertTo-Json -Depth 20) -SchemaFile $schema -ErrorAction SilentlyContinue) {
    throw 'The v1 schema accepted an unknown version'
}
$folderSchema = Join-Path $root 'docs/folders-v1.schema.json'
$contracts = Join-Path $fixtures 'contracts'
foreach ($case in @(
    @{ roots = @($contracts, $contracts); options = @(); code = 0 }
    @{ roots = @($contracts, $contracts); options = @('--left-encoding', 'windows-1252', '--ignore-unimportant', '--include', '*.txt'); code = 0 }
    @{ roots = @($contracts, $fixtures); options = @('--text', '--include', '*.json'); code = 1 }
    @{ roots = @($contracts, $fixtures); options = @('--timeout-ms', '0'); code = 2 }
)) {
    $params = $case.roots + $case.options
    $folders = & $exe folders --format json @params
    if ($LASTEXITCODE -ne $case.code -or !(Test-Json -Json $folders -SchemaFile $folderSchema)) {
        throw "Invalid folder report for $params"
    }
}
$bad = $folders | ConvertFrom-Json
$bad.counts.pending = -1
if (Test-Json -Json ($bad | ConvertTo-Json -Depth 20) -SchemaFile $folderSchema -ErrorAction SilentlyContinue) {
    throw 'The folder schema accepted negative counts'
}
$hexSchema = Join-Path $root 'docs/hex-v1.schema.json'
foreach ($mode in 'auto', 'position') {
    $hex = & $exe hex $left $right --alignment $mode --format json
    if ($LASTEXITCODE -ne 1 -or !(Test-Json -Json $hex -SchemaFile $hexSchema)) {
        throw "Invalid binary alignment for $mode"
    }
}
$bad = $hex | ConvertFrom-Json
$bad.changes[0].left.end = -1
if (Test-Json -Json ($bad | ConvertTo-Json -Depth 20) -SchemaFile $hexSchema -ErrorAction SilentlyContinue) {
    throw 'The hex schema accepted a negative byte offset'
}
$tableSchema = Join-Path $root 'docs/table-v1.schema.json'
$csv = Join-Path $fixtures 't10-left.csv'
$tsv = Join-Path $fixtures 't10-right.tsv'
foreach ($mode in 'auto','position','key') {
    $options = @('--rows', $mode, '--format', 'json')
    if ($mode -eq 'key') { $options += @('--key','id') }
    $table = & $exe table $csv $tsv @options
    if ($LASTEXITCODE -ne 1 -or !(Test-Json -Json $table -SchemaFile $tableSchema)) {
        throw "Invalid table report for $mode"
    }
}
$legacyTable = & $exe table $csv $tsv --format json --encoding windows-1252
if ($LASTEXITCODE -ne 1 -or !(Test-Json -Json $legacyTable -SchemaFile $tableSchema)) {
    throw 'Invalid table report for Windows-1252'
}
$bad = $table | ConvertFrom-Json
$bad.tables[0].records[0].cells[0].source_bytes.start = -1
if (Test-Json -Json ($bad | ConvertTo-Json -Depth 20) -SchemaFile $tableSchema -ErrorAction SilentlyContinue) {
    throw 'The table schema accepted a negative source offset'
}
Write-Output 'JSON v1 validated for comparison, merge, folders, hex and tables.'
exit 0
