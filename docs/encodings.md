# Encodings and saving files

Crabwise treats the encoding used to read a file separately from the encoding used to write it. If you see `CafÃ©` instead of `Café`, fix the input encoding first. Converting incorrectly decoded text would preserve the error.

## Try it with the Windows ZIP

Extract Desktop and Extras into the same folder and open PowerShell there.

```powershell
.\crabwise.exe fixtures\encoding-1252.txt fixtures\encoding-utf8.txt
```

1. The left file needs an explicit encoding. Choose **Reopen with encoding → Windows-1252**. Check that the price reads `12 €`.
2. Try copying the block from right to left. Windows-1252 cannot represent ☕, so Crabwise stops the transfer.
3. In the left header, choose **Save with encoding → UTF-8** and repeat the transfer. Press **Ctrl+Z** once to undo the transfer and again to undo the conversion. Close without saving to preserve the examples.

## Open a file

1. Click the encoding in the file header. If loading fails, you can also use **Reopen with encoding** on the error screen.
2. Choose **Reopen with encoding** and the source format. For older Western European Windows files, try **Windows-1252**. **More encodings** includes groups for Europe, DOS, Japan and China.
3. Check accents, symbols and special characters. To examine the bytes, choose **Open in hex**. In a merge, this compares the chosen revision with the base. Selecting the base compares it with the left revision.

**Automatic** recognizes UTF-8 and UTF-16 byte order marks (BOMs). Without a BOM it requires valid UTF-8. For UTF-16 without a BOM, choose LE or BE explicitly. Bytes from a legacy encoding can also form valid UTF-8. Override detection if the text looks wrong. A NUL in decoded text prevents the file from opening in text mode.

Each input in a diff, merge or table comparison has its own setting. Reopening recalculates the comparison and asks for confirmation before discarding pending changes. The selection applies to the current session and follows the file when you swap sides. Replacing the file resets its encoding choice.

In folder comparisons, enable text mode to see the selectors. Each side's encoding applies to its files and carries over to comparisons opened from the tree. If a pair cannot be decoded, Crabwise keeps the byte comparison result and marks the pair as binary. For folders with mixed formats, try **Automatic** and override the encoding in individual comparisons.

## Save or transfer changes

- **Diff** · Choose **Save with encoding** in the destination header and select the target format. This converts the in-memory copy. Press **Ctrl+Z** to undo and **Ctrl+Y** to redo. Save that side to write the file. If the bytes stay identical, for example with ASCII-only content, the choice applies to future transfers without requiring a write.
- **Merge** · Select the output encoding in the result header or press **Ctrl+E**. Inputs remain read-only. When the two revisions agree, Crabwise uses their encoding. If only one revision changes the base encoding, its choice wins. If all three encodings differ, choose the output explicitly.
- **BOM and line endings** · The reader checks the actual BOM. To add or remove it, select the corresponding output variant. Conversion alone preserves LF, CRLF, CR, mixed endings and a missing final newline.
- **Unrepresentable characters** · Copying `€` into Latin-1 stops at `U+20AC`. The reported position is a zero-based UTF-8 byte offset in the destination text before encoding. Select UTF-8 and retry the transfer or save. A rejected transfer leaves the diff's undo history intact. In a merge, your edits remain available after the error.

## CLI encoding names

| Format | Accepted names |
| --- | --- |
| Automatic input detection | `auto` |
| UTF-8 | `utf8`, `utf8-bom` |
| UTF-16 with a BOM on output | `utf16-le`, `utf16-be` |
| UTF-16 without a BOM on output | `utf16-le-no-bom`, `utf16-be-no-bom` |
| Western European | `windows-1252`, `iso-8859-1` (Latin-1), `iso-8859-15` (Latin-9) |
| Central European and Cyrillic | `windows-1250`, `windows-1251` |
| DOS | `cp850`, `cp437` |
| Japanese and Chinese | `shift_jis`, `gb18030` |

The Windows GUI shows system ANSI and OEM shortcuts only for supported code pages and displays their names. Use explicit names for reproducible scripts. Hex byte `80` represents `€` in Windows-1252 and control character U+0080 in Latin-1. In Latin-9, `€` uses byte `A4`.

`--encoding` sets the shared input encoding. Override it with `--left-encoding`, `--right-encoding` or, for a merge, `--base-encoding`. Use `auto` to restore detection on a single input. Both the CLI and the GUI launcher accept these flags. `--output-encoding` applies only to the merge result.

```powershell
crabwise before.cpp after.cpp --left-encoding windows-1252
crabwise-cli diff before.cpp after.cpp --left-encoding windows-1252 --format json
crabwise-cli table archive.csv new.tsv --encoding cp850 --right-encoding auto
crabwise-cli folders before after --text --left-encoding windows-1252
crabwise-cli merge --base base.txt left.txt right.txt --encoding windows-1252 --base-encoding auto --output-encoding utf8 -o result.txt
```

Use UTF-8 inputs for an exact Git patch. With other input formats, the unified diff without text rules is a UTF-8 preview identified on its first line. Byte comparison and the hex view can handle arbitrary data.

[JSON reports v1](cli-v1.md#json-reports-v1) use explicit names such as `windows_1252`, `iso_8859_1`, `utf16_be_no_bom` and `shift_jis`. The `source_bytes` coordinates count bytes in the original file, including the BOM. Ranges within a line count UTF-8 bytes. The folder report includes `input_encodings` when at least one side has an override. The order is left, right, and `null` means automatic detection.

## Safeguards and limits

A diff checks the original bytes even after reopening with a manual encoding. Saving stages a temporary file in the destination directory, completes conversion and rechecks the destination's identity and contents before replacement. Handled errors leave the existing file intact and remove the temporary file. Avoid simultaneous writers to the same path. The final check and replacement are separate operations. Forcibly terminating the process can leave a temporary file behind.

The reader rejects truncated sequences and alternate representations that cannot round-trip to the original bytes. This particularly affects some Shift_JIS and GB18030 variants. The writer also rejects mappings that would decode to another character, such as a yen sign becoming a backslash. You can inspect the bytes in the hex view.

Windows x64 MSVC tests cover byte preservation, read boundaries, transfers and the result editor. Save tests simulate disk exhaustion and interruption, use a real Windows file lock, and check read-only files, hard links, external changes and two pending saves to the same file.
