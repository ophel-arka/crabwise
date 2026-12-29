# Crabwise grammars

The examples are available in the optional Extras ZIP and in the `examples` folder of the source tree.

## Add a grammar

1. Open **Settings → Grammars** from Home or from a comparison window.
2. Choose **Import JSON** and select [notes.json](../examples/grammars/notes.json). Alternatively, click the folder path and copy the file there. Either method is sufficient.
3. Start a new comparison with two `.notes` files. Try `section one # A` on the left and `section one # B` on the right. Crabwise selects the `notes` profile automatically. Only the comment differs, so **Hide unimportant differences** treats the two files as equivalent.

Open sessions keep their own rules, even when recalculating results. The GUI reads the folder at startup and when opening new inputs for a diff, a merge or a text-based folder comparison. To remove an extra grammar, move the JSON file out of the folder or change its suffix to something like `.json.bak`.

### Grammar folder and validation

The `grammars` folder sits alongside `settings.json`. Crabwise looks for user grammars there and leaves the projects being compared out of the search.

| Platform | Location |
| --- | --- |
| Windows | `%APPDATA%\Crabwise\grammars` |
| Linux | `$XDG_CONFIG_HOME/Crabwise/grammars` or `~/.config/Crabwise/grammars` |
| macOS | `~/Library/Application Support/Crabwise/grammars` |

On first launch the GUI creates 19 files, one for each of the 18 grammars and one for `plain`. You can edit them directly. For example, to add a C++ suffix, edit `extensions` in `cpp.json` and keep `"name": "cpp"`. Each original definition must be a standalone object without `extends`. These filenames are reserved. The dedicated Rust scanner remains associated with `rust`.

The scanner reads regular `*.json` files directly in the folder. It skips subfolders and links. Save files in UTF-8 with or without a BOM and keep each file within 1 MiB. The importer validates the data before copying the original bytes. It rejects duplicate filenames even when only the case differs.

Validation covers fields, rules, regular expressions, references, names and extensions. Dependencies between files are resolved independently of their filenames. Inside an array, declare the parent first.

If validation fails, the page displays the path and reason. Crabwise skips the entire file. When an original is invalid, the built-in definition remains available. Updates recreate missing originals and preserve existing files, including local edits.

### Restore the originals

**Restore originals** asks for confirmation. Before replacing anything, Crabwise backs up every original that differs from its built-in version, including invalid JSON files. The backup goes into a new subfolder of `grammar-backups` alongside `grammars`. You can open the backup from the settings page. If the backup fails, the restore stops before any replacements. Extra grammars stay in place.

### Use the same rules in the terminal

The CLI normally uses built-in definitions and files passed with `--grammar FILE`. To include the GUI folder, add `--user-grammars` to `profiles`, `compare`, `diff`, `merge` or `folders`. The folder loads before explicit files. Like `--grammar`, this option enables text comparison. Run `profiles --user-grammars` to list validation errors across all files.

```powershell
.\crabwise-cli.exe profiles --user-grammars --show notes
.\crabwise-cli.exe compare --user-grammars --ignore-unimportant a.notes b.notes
```

## Compare two source files

Text comparison selects a grammar by extension and scans each document with independent lexical state. When both extensions select the same profile, such as `.c` and `.hpp`, Crabwise uses it. Different formats fall back to `plain`. Extension matching is case-insensitive. An explicit `--profile` overrides automatic selection.

Run these examples in PowerShell from the folder where you extracted the programs and Extras.

```powershell
$cw = '.\crabwise-cli.exe'
& $cw profiles
& $cw profiles --show cpp
& $cw diff --format json .\fixtures\g01-left.cpp .\fixtures\g01-right.cpp
& $cw diff --grammar .\examples\grammars\java-text-blocks.json .\fixtures\p04-left.java .\fixtures\p04-right.java
```

The third example detects C/C++ automatically. The quoted URL is a string. The edits in the line and block comments are unimportant unless you pass `--keep-comments`. The fourth example selects the Java variant loaded from the file.

JSON reports include `rules.profile`, the effective weight rules and per-line `spans`. Each span has a role, a half-open UTF-8 byte range and a significance flag. Coordinates and text always refer to the original input.

Without text options, `diff` produces an exact Myers patch and `compare` checks bytes. An explicit profile or grammar enables text comparison. `--ignore-unimportant` filters minor differences and changes the exit criterion. `--keep-comments` makes comments significant.

## Built-in profiles

The registry includes 18 automatic grammars and plain text. Each built-in definition stands on its own. Diff and merge use the same grammar for syntax highlighting and change classification. A merge selects a grammar automatically when base, left and right all resolve to the same profile.

### C#, TypeScript and CSS

| Profile | Automatic extensions | CLI aliases | Recognized constructs |
|---|---|---|---|
| `csharp` | `.cs`, `.csx` | `cs`, `c#` | Directives, `@` identifiers, verbatim, interpolated and raw strings, line and block comments |
| `typescript` | `.ts` (including `.d.ts`), `.tsx`, `.mts`, `.cts` | `ts`, `tsx` | Types, decorators, multiline template literals, BigInt numbers, line and block comments |
| `css` | `.css` | — | Selectors, at-rules, custom properties, hex colors, dimensions, URLs and block comments |

Choose **C#**, **TypeScript** or **CSS** from the GUI format menu. At the command line, `crabwise-cli diff --profile typescript a.txt b.txt` forces TypeScript regardless of the filenames.

These rules operate on tokens. Interpolated expressions remain part of the string. TSX uses the TypeScript grammar without dedicated JSX parsing. CSS keyword recognition ignores case, while comparisons distinguish names such as `--Theme` and `--theme`.

With the Standard algorithm, correcting a typo in a TypeScript comment counts as an unimportant change. Use `--keep-comments` to make that edit significant while retaining TypeScript highlighting.

### Rust and XML

Files ending in `.rs` select `rust` automatically. Its CLI alias is `rs`. The dedicated lexer recognizes raw strings and their delimiters, character literals and nested comments. Profile rules classify the remaining code, including keywords, primitive types, macros, numbers and lifetimes. Use `--profile plain` to compare the file as plain text.

In XML, tag names including namespace prefixes are purple, attributes are light blue and quoted values are teal. Comments are green in both themes across all grammars. Attributes may span multiple lines. Tag-like text inside CDATA keeps the normal text color. A `<!-- … -->` sequence inside CDATA still counts as a comment.

### Other built-in profiles

| Profile | Automatic extensions | Recognized constructs |
|---|---|---|
| `bash` | sh | Variables, quotes and significant comments |
| `cpp` | c, cc, cpp, h, hpp, m | Directives, block comments, escape sequences and verbatim strings |
| `cobol` | cbl, cob, `cpy*` | Sequence field, column 7 comments, columns 73–80 and hyphenated identifiers |
| `dfm` | dfm, fmx, nfm, xfm | Textual Delphi forms, strings and weights for object declarations |
| `pascal` | dpk, dpr, inc, pas | Directives, three comment styles and four line priorities |
| `html` | ascx, asp, aspx, htm, html | Tags, entities, attributes and multiline comments |
| `java` | jav, java | Comments, single-line strings and character literals |
| `javascript` | js | Strings, comments and regex literals with flags |
| `perl` | pl, pm | Sigils, quoting, substitutions and POD blocks |
| `python` | py | Triple quotes, indentation, spaces before `#` and trailing whitespace |
| `reg` | ini, reg | Keys, strings and comments starting with `;` at the beginning of a line |
| `sql` | dsql, sql | Identifiers, comments and strings with doubled quotes |
| `vb` | bas, cls, ctl, frm, vb, vbp, vbs | `Rem`, apostrophes, numbers and weights for declarations |
| `xml` | xml, xsd, xsl | Tags, namespaces, attributes, entities, CDATA and comments |

Binary DFM decoding and external conversions fall outside the grammar. The aliases `c` and `c++` select `cpp`, `js` selects `javascript` and `pas` selects `pascal`.

## Create or extend a grammar

Each UTF-8 file contains one JSON object or an array of objects in dependency order. The size limit is 1 MiB per file. The [extended Java profile](../examples/grammars/java-text-blocks.json) adds text blocks while keeping the other `java` rules. The following example defines a standalone format.

```json
{
  "name": "notes",
  "extensions": ["notes", "memo*"],
  "rules": [
    {"kind": "region", "element": "string", "start": "\"", "end": "\"", "escape": "\\"},
    {"kind": "region", "element": "comment", "start": "«", "end": "»", "multiline": true},
    {"kind": "token", "element": "comment", "pattern": "#.*"},
    {"kind": "words", "element": "keyword", "pattern": "[A-Za-z_][A-Za-z_0-9]*",
     "words": ["section", "title"], "insensitive": true}
  ],
  "ignore": ["comment"],
  "fold_case": ["keyword"],
  "weights": [["wp3", "(?i)^section\\b"]]
}
```

Run `crabwise-cli diff --grammar examples/grammars/notes.json a.notes b.notes` to select the [sample profile](../examples/grammars/notes.json) by extension. Run `crabwise-cli profiles --grammar examples/grammars/notes.json --show notes` to see the resolved definition.

To customize an existing grammar, export it with `profiles --show cpp` and give the copy a new name. To add just a few rules, set `"extends": "cpp"` on the new object.

| Field | Meaning |
|---|---|
| `name` | Unique name of up to 64 characters. Start with a lowercase ASCII letter and use only lowercase ASCII letters, digits, `-` and `_`. Built-in names and aliases are reserved. |
| `extensions` | Suffixes without a leading dot. A single trailing asterisk is allowed. Local profiles take priority over built-ins. Two local profiles with overlapping extensions cause an error. An empty list requires explicit selection. |
| `extends` | Built-in or previously registered profile. Declare extensions on the new profile. Its rules and weights take priority over inherited ones. If present, `ignore` and `fold_case` replace the inherited lists. Rust uses a dedicated lexer for raw strings and nested comments, so it cannot serve as a parent. |
| `rules` | Up to 256 ordered rules, including inherited ones. The first rule matching at the leftmost position wins. The scanner classifies unmatched whitespace automatically. |
| `xml_markup` | Enable recognition of attributes and single- or double-quoted values inside a tag. Grammars derived from `xml` inherit this option. |
| `ignore` | Roles to exclude from the significant comparison key. Defaults to `["comment"]`. An empty list keeps all roles. |
| `fold_case` | Roles to compare case-insensitively. The CLI flag `--ignore-case` also applies to the remaining roles except strings. |
| `weights` | Up to 128 pairs of priority (`wp1` through `wp5`) and regex matching the original line body. The first match wins, with CLI rules taking priority. Weights affect Standard and Patience alignment. |

The scanner accepts four kinds of rule.

- `token` applies `pattern` to part of a line.
- `region` uses two regular expressions, `start` and `end`. Set `multiline` to carry state across lines, `escape` to specify one escape character and `doubled` to handle a doubled delimiter. A `fence` character must repeat the same number of times at the end of both delimiters. For example, a C# raw string opened with four quotes can contain a run of three quotes. Regions include both delimiters.
- `words` uses `pattern` to find a complete token, then looks it up in `words`. A match receives the specified `element`. Other tokens receive `identifier`. The `insensitive` option controls vocabulary lookup. The `fold_case` list controls case sensitivity during comparison.
- `columns` assigns a role to columns `first` through `last`, inclusive and numbered from 1. Positions count Unicode scalar values without expanding tabs. Fields cannot overlap. Comments and strings retain their roles.

Available roles are `text`, `keyword`, `identifier`, `attribute`, `lifetime`, `number`, `string`, `comment`, `directive`, `operator`, `environment_var`, `line_number`, `indent`, `leading_space`, `inner_space`, `trailing_space` and `blank_space`.

Rules use Rust regular expressions without lookaround or backreferences. Lexical rules must consume at least one character. An unknown profile, invalid field or invalid regular expression causes CLI exit code 2 with no partial report.

In the core library, `GrammarRegistry::add_json` validates and registers an entire file atomically. Use `GrammarRegistry::for_extension` or `profile` to select the profile. `Rules::with_registry` compiles the rules shared by both documents, while `Rules::new` uses the built-in registry. Custom profiles own their names, so `Profile` implements `Clone` and cannot be copied implicitly.
