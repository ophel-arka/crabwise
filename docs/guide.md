# Crabwise quick start

**Desktop** includes the graphical app and the CLI. Choose **CLI** if you only work in a terminal. Both packages include licenses and run without **Extras**.

## Windows

Extract the x64 ZIP to an empty folder and run `crabwise.exe`. The GUI uses Direct3D 11. To verify the download, compare `(Get-FileHash .\package-name.zip -Algorithm SHA256).Hash` with the value in the matching `.sha256` file. If you extract Extras alongside the programs, you can run `.\Test-Crabwise.ps1` in PowerShell to check the desktop app with a temporary profile.

## Linux

Use a portable `.tar.gz` archive or a `.deb` package when available. Both formats contain the same x86-64 binaries built on Ubuntu 24.04. Version 0.1.0 requires glibc 2.39 or later for Desktop and glibc 2.34 or later for the standalone CLI. The GUI uses X11 or XWayland and needs a compatible graphics driver. The desktop portal handles file selection.

### Ubuntu 24.04 and Debian 13 (amd64)

Choose **one** package. Download its `.sha256` file into the same folder and run the commands for your edition from there. Continue with the installation only if the checksum matches.

**Desktop** includes the CLI and adds Crabwise to the applications menu.

```sh
sha256sum -c crabwise_0.1.0-1_amd64.deb.sha256
sudo apt install ./crabwise_0.1.0-1_amd64.deb
```

**CLI only** works on systems without a graphical desktop.

```sh
sha256sum -c crabwise-cli_0.1.0-1_amd64.deb.sha256
sudo apt install ./crabwise-cli_0.1.0-1_amd64.deb
```

APT installs dependencies and replaces the previous edition if you switch. Check the version with `crabwise-cli --version`. Open the GUI from the applications menu or run `crabwise`.

Installing the local file leaves your APT sources unchanged. To update, repeat the installation with the new file. To uninstall, close the app, disable any Git integration and run `sudo apt remove crabwise` or `sudo apt remove crabwise-cli` for your edition.

### Portable archive

On Ubuntu 24.04, install any missing desktop dependencies with this command.

```sh
sudo apt install libxcb1 libxkbcommon0 libxkbcommon-x11-0 libvulkan1 mesa-vulkan-drivers \
    libegl1 libgl1-mesa-dri fonts-dejavu-core xdg-utils xdg-desktop-portal xdg-desktop-portal-gtk
```

Start in the download folder. Replace `package-name.tar.gz` with the name of the Desktop archive. Put its checksum file next to the archive and extract into an empty folder.

```sh
sha256sum -c package-name.tar.gz.sha256
mkdir -p "$HOME/.local/opt/crabwise"
tar -xzf package-name.tar.gz -C "$HOME/.local/opt/crabwise"
cd "$HOME/.local/opt/crabwise"
./crabwise-cli --version
./crabwise
```

## Optional examples

Extract **Extras** into the portable application folder. If you installed with APT, use a personal folder such as `$HOME/.local/opt/crabwise`. You can compare the [sample Python files](../examples/README.md) as text without running them.

## First comparison

Open **Compare files**. Drag `examples/diff/before/orders.py` to the left pane and `examples/diff/after/orders.py` to the right. Press **F7** to go to the next change. Use the arrows to transfer a block to the other side. Press **Ctrl+Z** to undo. Work on copies to preserve the originals.

For a merge, open **Three-way merge** and drag the files from `examples/merge` into the panes. Put `store.py` on the left, `base.py` in the middle and `online.py` on the right. The three conflicts concern shipping, discounts and the receipt. Choose a version, combine the changes or edit the result directly. Save it to a separate file.

In PowerShell, try the following commands from the folder where you extracted Extras. On Linux, replace `.\crabwise-cli.exe` with `crabwise-cli` if you used APT or `./crabwise-cli` for a portable installation.

```powershell
.\crabwise-cli.exe compare examples/diff/before/orders.py examples/diff/after/orders.py
.\crabwise-cli.exe diff fixtures/q01-left.txt fixtures/q01-right.txt
.\crabwise-cli.exe merge --base fixtures/m09-base.txt fixtures/m09-left.txt fixtures/m09-right.txt --resolve 1=both -o result.txt
```

The first two commands return **1** because the files differ. The last creates `result.txt`, keeping both contributions to the conflict. Choose an unused filename when repeating the example. In general, **0** means a match or a completed merge, **1** means differences or conflicts, and **2** means an error. See the [CLI reference](cli-v1.md).

## Folders

Drag two folders onto Home. Entries awaiting comparison show **Not checked yet**. Use **Bytes** to change comparison criteria or apply text rules. Double-click a pair to inspect differences and press **Alt+↑** to return to the tree. From a terminal, try `crabwise-cli folders before after --text --exclude target`.

## Tables

Choose **Table compare** and open a CSV or TSV file on each side. Set the separator, header handling and alignment method. If record order can change, click a column header to use that column as a key. Crabwise marks duplicate keys as ambiguous. With Extras, try `crabwise-cli table fixtures/t10-left.csv fixtures/t10-right.tsv --key id`.

## Binary files

Open **Hex compare** or press **Ctrl+Enter** on a selected file pair in a folder comparison. Automatic alignment finds blocks shifted by an insertion or deletion. To compare the same addresses, run `crabwise-cli hex before.bin after.bin --alignment position`. The JSON field `positional_fallbacks` reports when automatic alignment falls back to position.

## Use Crabwise alongside your default Git tools

For a portable Desktop installation, copy `crabwise-git.sh` from Extras to the folder containing the executable. If you installed Desktop through APT, leave the script in the Extras folder. It will find `/usr/bin/crabwise`.

Open **Git Bash** on Windows or a shell on Linux and switch to the repository you want to configure. Set `cw` to the absolute path of the folder containing the script. For example, use `cw='/c/Tools/Crabwise'` in Git Bash.

```sh
cw="$HOME/.local/opt/crabwise"
sh "$cw/crabwise-git.sh" preview
sh "$cw/crabwise-git.sh" enable
git difftool -t crabwise-portable
git mergetool -t crabwise-portable
```

`preview` shows the three proposed keys. Only `enable` adds them. If a different configuration already uses that name, the script stops. By default the commands apply to the current repository. Add `--global` after `preview`, `enable` or `disable` to apply them to all repositories for your user account. Run `difftool` with pending changes and `mergetool` with a conflict to resolve.

In **mergetool**, resolve the conflicts and press **Ctrl+S** even after an automatic resolution. Wait for save confirmation before closing the window. Exporting conflict markers or saving a copy leaves the conflict open.

Before moving or removing the application, run `sh "$cw/crabwise-git.sh" disable` with the same scope. The script checks all three values before removing them. If you have already moved the folder, restore its original path or inspect the keys below with `git config --show-origin --get` followed by the key name. Preserve any custom values.

- `difftool.crabwise-portable.cmd`
- `mergetool.crabwise-portable.cmd`
- `mergetool.crabwise-portable.trustExitCode`

## IDE integration

Set the external tool to the absolute path of the **GUI**. Pass each path as a separate argument. Replace the placeholders with your IDE's variables.

| Operation | Arguments in order |
| --- | --- |
| Compare | `-- "LEFT" "RIGHT"` |
| Three-way merge | `--base "BASE" -o "RESULT" -- "LEFT" "RIGHT"` |
| Merge with save status | `--git-mergetool --base "BASE" -o "RESULT" -- "LEFT" "RIGHT"` |

For the last option, the IDE must wait for the process to exit. Use `crabwise-cli` for automation that reads standard output or generates patches.

## Settings and issue reports

Press **Ctrl+L** to choose a language. Press **F9** to configure themes, fonts, views and [grammars](grammars.md). Press **Ctrl+F** to search the active pane. If accented characters look wrong, reopen the file with the [correct encoding](encodings.md).

When reporting a problem, include your operating system, Crabwise version and steps to reproduce it with sample data. You can save a local diagnostic report under **Settings → About**. Review it before sharing.

To update the portable edition, use a new folder and check your integration paths. To remove it, disable Git integration, close the app and delete the program folder. For APT packages, follow the [Linux instructions](#linux). Both methods leave preferences and personal grammars in your user profile.
