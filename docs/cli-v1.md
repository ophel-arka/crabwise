# Crabwise CLI reference, version 1

To try the examples, extract Extras alongside the programs and run the commands from that folder. From a source checkout, use `.\target\release\crabwise-cli.exe` instead of `.\crabwise-cli.exe`. All commands work with local files. Run `--help` on its own or after a command name to see available options.

```powershell
$cw = '.\crabwise-cli.exe'
& $cw compare fixtures/q01-left.txt fixtures/q01-right.txt
& $cw table fixtures/t10-left.csv fixtures/t10-right.tsv --key id --format json
& $cw hex fixtures/q01-left.txt fixtures/q01-right.txt --format json
& $cw diff --format json --diagnostics --inline fixtures/q01-left.txt fixtures/q01-right.txt
$LASTEXITCODE
$m = @('merge', '--base', 'fixtures/m09-base.txt', 'fixtures/m09-left.txt', 'fixtures/m09-right.txt')
& $cw @m --markers
& $cw @m --resolve 1=both -o result.txt
```

The comparison prints `different` and the diff reports one replacement. In the merge, both revisions add `X` and disagree on `Z` versus `W`. The explicit resolution produces five lines in order, `a`, `X`, `Z`, `W` and `c`. Writing to an existing file requires `--overwrite`.

## Exit codes and output streams

| Command | Exit 0 | Exit 1 | stdout | stderr |
|---|---|---|---|---|
| `compare A B` | Identical bytes | Different bytes | `identical` or `different` | Diagnostics |
| `compare --profile auto A B` | Identical, or equivalent with `--ignore-unimportant` | Other differences | `identical`, `equivalent` or `different` | Diagnostics |
| `diff A B` | Identical | Different | Unified patch, empty for identical files | Diagnostics |
| `compare` or `diff` with `--format json` | Match under the selected text rules | Other differences | A `comparison` JSON report | Diagnostics |
| `merge --base B L R` | Resolved | At least one open conflict | Result when permitted, empty with `-o` | Conflicts or a `merge` JSON report |
| `profiles` | Listed or exported successfully | — | List or grammar with `--show NAME` | Diagnostics |
| [`table A B`](guide.md#tables) | Same data and structure | Differences or ambiguous matches | Changed cells and columns or `table` JSON | Diagnostics and optional progress |
| [`hex A B`](guide.md#binary-files) | Identical bytes | Different bytes | Ranges and previews or `hex` JSON | Diagnostics and optional progress |
| [`folders A B`](guide.md#folders) | No changes in scanned paths | At least one change | Entries and counts or `folders` JSON | Diagnostics and optional progress |

**Exit 2** signals invalid arguments, read or decoding failures, processing errors, resource limits, cancellation or write failures. Check the exit code before consuming output. A failed operation may leave partial data in a pipe, or it may emit a report before a save fails. On exit 2, discard both streams for file comparisons and merges. A valid `folders` report may still describe errors on individual paths or pending entries. Use it for diagnostics only. Human-readable diagnostics can change between versions.

`--format json` emits UTF-8 reports. A merge writes its result and report to separate streams. Read both streams concurrently in automated jobs or use `-o` for the result. Shell redirection can truncate an input before Crabwise starts. Save protection applies to the destination passed to `-o`.

## Text comparison rules

- Without text options, `compare` reads files in chunks and handles binary input. `diff` produces an exact Myers patch on LF-delimited lines. For non-UTF-8 input it emits a UTF-8 preview identified in the header.
- To compare text with rules, use `--profile auto`, `--profile plain` or a profile listed by `profiles`. Automatic detection recognizes UTF-8 with or without a BOM and UTF-16LE/BE with a BOM. Decoding rejects invalid sequences and NUL. Automatic profile selection falls back to `plain` when the inputs disagree.
- `--encoding NAME` selects the input encoding for `compare`, `diff`, `merge`, `table` and `folders`. Override it with `--left-encoding`, `--right-encoding` or `--base-encoding` (merge only). Use `auto` to restore detection for one input. See [encodings](encodings.md) for UTF-16 without a BOM, Windows, ISO, DOS, Shift_JIS and GB18030. A manual selection enables text comparison in `folders`. Its report lists `input_encodings` in left, right order with `null` for an automatic selection.
- `--user-grammars` loads the [desktop grammar folder](grammars.md#grammar-folder-and-validation) before explicitly listed files and enables text rules. It applies to `profiles`, `compare`, `diff`, `merge` and `folders`. Without it, the CLI leaves that folder untouched. Run `crabwise-cli profiles --user-grammars` to check loading and see issues on stderr.
- `--grammar FILE` extends the registry in load order. `profiles --show cpp` prints a reusable grammar. Extras includes a [Java grammar example](../examples/grammars/java-text-blocks.json).
- Text mode defaults to `--algorithm standard`. Other choices are `patience`, `position` and `myers`. Use `--algorithm myers --format json` for a Myers alignment map. Add `--profile plain` for a line report. A diff with text rules can omit filtered lines. Use the exact diff to generate patches.
- `--ignore-unimportant` changes visibility and the exit criterion. The JSON report still includes the differences. `--inline` and `--diagnostics` require a JSON comparison report.

## Merge decisions

`--conflicts nearby --context-lines 1` also flags opposing edits separated by a single line. A threshold of 0 includes adjacent edits. `--conflicts direct` isolates direct collisions. `--never-align-diffs` separates lines in the diff view. During a merge, Crabwise still checks for overlaps, including deletion versus modification. Even two variants that a filter considers equivalent may require a decision.

An open conflict blocks output unless you pass `--markers`. CVS-style markers include filenames and preserve exit code 1. Repeat `--resolve ID=CHOICE` for distinct IDs. Choose a whole range with `left`, `right` or `base`, concatenate left then right with `both`, or accept independent edits with `combine` for a proximity-only conflict. IDs remain valid for the same inputs and options.

The result preserves selected line endings and uses the agreed encoding or the encoding changed by just one side. Three distinct encodings require `--output-encoding` with an explicit [encoding name](encodings.md#cli-encoding-names). An unrepresentable character stops the command with exit code 2 before writing.

The CLI rejects aliases of input paths and writes a temporary file in the destination directory. It verifies the destination before moving the result into place. Avoid concurrent writers because the final check and replacement with `--overwrite` are separate operations.

## Execution controls

| Option | Default | Meaning |
|---|---:|---|
| `--timeout-ms N` | No deadline | Cooperative deadline. A value of `0` stops execution before reading. |
| `--progress` | Off | Reports phase changes on stderr. Incompatible with JSON reports. |
| `--max-memory-mib N` | 512 | Estimated budget for the main text data structures and scratch space. For `hex` it covers both files, ranges and workspace. The operating system measures resident memory separately. |
| `--max-myers-work N` | 100,000,000 | Cumulative Myers frontier steps, including local and inline alignment. |
| `--max-work N` | 100,000,000 | Work budget for Standard and Patience. During a merge, both alignments against the base share the budget with local realignments. |
| `merge --max-output-bytes N` | No additional cap | Size of the encoded result, including BOM and markers. |

Ctrl+C and deadlines stop work at the next cancellation check. A blocking system call, an individual regex search or a sort can delay the response. Saving checks for cancellation before committing the file. Once replacement starts, the disk operation may finish.

## JSON reports v1

The [table report](table-v1.schema.json) has `kind` set to `table`. `tables` preserves complete records, headers and original byte ranges. `columns` and `rows` contain pairs of zero-based indices with `null` for a missing side. `alignment` is `auto`, `position` or `key`. `keys` and `rows[].changes` refer to logical columns. See the [table guide](guide.md#tables) for key selection.

The [binary report](hex-v1.schema.json) has `schema_version` set to `1` and `kind` set to `hex`. The `left` and `right` byte ranges start at zero and exclude the end offset. `column` is the first column in the alignment, including gaps. The [binary comparison guide](guide.md#binary-files) covers `--alignment` and `positional_fallbacks`.

The [folder report](folders-v1.schema.json) has `schema_version` set to `1` and `kind` set to `folders`. See the [folder guide](guide.md#folders) for scanning and filtering.

The [file report schema](report-v1.schema.json) describes the reports below. Tests verify the [comparison](../fixtures/contracts/comparison-v1.json) and [merge](../fixtures/contracts/merge-v1.json) examples. `profiles --show` uses the separate [grammar format](grammars.md).

- Check that `schema_version` is `1` and `kind` is `comparison` or `merge`. Ignore extra properties and property order. Removing properties or changing their meaning incompatibly requires a new schema version.
- `limits` reports global limits and `settings` reports effective algorithm options. `null` means an option is absent or does not apply. `rules` identifies the profile, filters, weights and substitutions.
- Ranges `start..end` are zero-based and exclude `end`. In edits and sections, `left`, `right` and `base` count original lines. `source_bytes` includes the line ending in the original encoding and accounts for the BOM in its offsets. Ranges in `spans`, `substitutions` and `inline` edits count UTF-8 bytes within one line, excluding its ending.
- `comparison` includes prepared documents, `outcome`, `encoding_changed` and `edits`. `visible` identifies displayed changes. `diagnostics` and `inline` are optional. Statistics and individual diagnostic decisions may change with the implementation.
- `merge` lists `encodings` in base, left, right order. `encoding` describes the result. `sections` describes origins, pairwise classes, ranges and possible causes. `rows` counts common alignment rows. Within `conflicts`, IDs start at one and `sections` is a zero-based index range. `resolution` remains `null` while the conflict is open. `unresolved` counts the open conflicts.
