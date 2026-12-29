# Languages and translations

## Choose a language

Open **Settings → Language** or press **Ctrl+L**. On Home you can also click the language code, such as **EN**. Click the language you want or select it with the arrow keys and press **Enter**. Press **Esc** to keep your current selection. The language selector is also available on the **Appearance** tab in **Settings**.

Changes take effect immediately. The current comparison stays open with unsaved edits and undo history intact. When you exit, Crabwise stores the language code in the `language` field of `settings.json`. Existing `en` and `it` values remain valid. If a saved language is unavailable, the interface opens in English.

Translations cover the graphical interface. Paths, document contents, profile IDs, CLI options and CLI output stay unchanged. System dialogs and diagnostic details from Windows, the JSON parser or other libraries may use their own language.

## Contribute a translation

The GUI embeds Fluent `.ftl` files at build time. Add a language folder to the source tree and rebuild to include it in the application. Placing files beside `crabwise.exe` has no effect on an existing build.

1. Start with the English files in `crates/crabwise-gui/locales/en/`. The optional Extras ZIP includes a copy in `examples/locales/en/`. For a quick trial, use the [partial French template](../examples/locales/fr/locale.ftl).
2. Create a folder next to `en` and `it` under `crates/crabwise-gui/locales/`. Name it after the language code, such as `fr` or `pt-BR`. In `locale.ftl` set `locale-code` to the folder name and `locale-name` to the name that speakers use for their language.
3. Translate the text after `=` and save as UTF-8. Preserve IDs, variable names and shortcut keys. You can reorder variables and adjust plural forms. Keep button labels short, especially in settings and file headers.
4. For a partial translation, omit unfinished entries. The build lists missing messages and the app falls back to English for those entries. Each ID must occur only once in the language folder. If you start with the French template, remove its sample entries before adding the same keys to the full files.
5. Rebuild and try **Ctrl+L**. Check Home, diff, merge, folders, hex and tables. Try a narrow window, unsaved edits and counts of zero, one and several. Restart the app to check persistence. Submit the new language folder with any notes about terminology.

### Quick test in PowerShell

Run these commands from the repository root with your build tools configured. The destination `fr` folder must be available for the example.

```powershell
Copy-Item -LiteralPath .\examples\locales\fr -Destination .\crates\crabwise-gui\locales\fr -Recurse
.\scripts\gui.ps1 build -Release
.\crates\crabwise-gui\target\release\crabwise.exe
```

Choose French and check the settings and language labels. The template includes only a few entries so you can see how individual messages fall back to English. The standard build includes English and Italian.

### Write messages with counts

The following example comes from the English catalog. Use the plural categories for your language and translate each branch.

```ftl
locale-code = en
locale-name = English

shell-language = Language

count-lines =
    { $count ->
        [one] { $count } line
       *[other] { $count } lines
    }
```

Plural categories depend on the language. For example, Polish uses `[few]` and `[many]` in addition to `[one]`. Mark the fallback branch with `*`. Keep the count numeric. Use `[0]` for an exact match if needed. Each branch can rephrase the entire sentence.

### File layout

| File | Contents |
| --- | --- |
| `locale.ftl` | Language code and display name |
| `settings.ftl` | Settings page, navigation and build information |
| `shell.ftl`, `controls.ftl`, `inspect.ftl` | Home, menus, shared controls and shortcuts |
| `diff.ftl`, `merge.ftl`, `folders.ftl`, `hex.ftl`, `table.ftl` | Actions and messages specific to each of the five views |
| `grammars.ftl` | Grammar management |
| `counts.ftl`, `messages.ftl`, `errors.ftl` | Counts, messages with arguments and diagnostics |

The build collects all `*.ftl` files directly inside the language folder. Filenames organize related messages. The English catalog defines the keys and arguments. Unknown or duplicate IDs, missing or extra arguments, duplicate variants and invalid syntax cause a build error.

Crabwise supports text, comments, named variables and Fluent selectors on variables. This format excludes attributes, terms, function calls and references to other messages. When adding a message, choose a stable ID that describes its context, use a complete phrase and explain the arguments in a comment above the entry.

The build indexes static labels. The Fluent resolver loads messages with arguments for the selected language and uses the English catalog as needed.
