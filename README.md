# Crabwise

Compare local files and folders, copy changes between revisions, and resolve three-way merges. The desktop app and command-line tool use the same Rust engine.

[Get started](#choose-a-download) · [User guide](docs/guide.md) · [Build from source](#build-from-source) · [Contribute](CONTRIBUTING.md)

> I started Crabwise for my own use. None of the diff and merge tools I tried quite fit the way I work, so I decided to build my own app from scratch.
>
> I **vibe-coded the entire project with AI agents**. I described what I wanted, tried each version on my own files, and guided the agents as they wrote and refined the code.

![Connected view links changes in the tax rate and shipping rules between two revisions of orders.py](docs/screenshots/connected-diff.png)

## Choose a download

| Package | Contents |
| --- | --- |
| **Desktop** | Graphical app, command-line tool and licenses |
| **CLI** | Command-line tool and licenses |
| **Extras** | Optional ZIP with guides, examples, test inputs, Git integration and a Windows desktop check |

Choose either Desktop or CLI and download the matching `.sha256` file to verify the package. Desktop already includes the CLI. You can add Extras at any time.

- **Windows x64** · Extract the ZIP to an empty folder. Run `crabwise.exe` or use `.\crabwise-cli.exe --help` in PowerShell.
- **Ubuntu 24.04 and Debian 13, amd64** · If you have the Desktop package, run `sudo apt install ./crabwise_0.1.0-1_amd64.deb` from the download folder. Open Crabwise from the applications menu or run `crabwise-cli --help` in a terminal. See the [Linux guide](docs/guide.md#linux) for the CLI-only package and checksum verification.
- **Portable Linux x86-64** · Extract the archive to an empty folder with `tar -xzf package-name.tar.gz`. Run `./crabwise` or `./crabwise-cli --help`. Check the [Linux requirements](docs/guide.md#linux) first.

## Compare files and merge changes

Drop two files onto the window. Press **F7** to go to the next change, **Ctrl+Z** to undo an edit, **Ctrl+L** to change languages or **F9** to open settings. Text comparisons support side-by-side, unified and connected views. Folder, CSV/TSV and binary comparisons are read-only.

For a three-way merge, place the common ancestor in the middle and each revision on either side. Pick one version of a conflict, combine changes or edit the result directly. Try the [sample merge](examples/merge) on copies of the files.

![Three-way merge with the base between the two revisions and the editable receipt below](docs/screenshots/three-way-merge.png)

To use the CLI, replace the example paths with your own. On Linux, replace `.\crabwise-cli.exe` with `crabwise-cli` for an APT installation or `./crabwise-cli` for a portable installation.

```powershell
.\crabwise-cli.exe diff before.txt after.txt
.\crabwise-cli.exe merge --base base.txt left.txt right.txt -o result.txt
```

A comparison exits with **0** for a match or **1** for differences. A merge exits with **0** for success or **1** for unresolved conflicts. Both return **2** on error.

[User guide and Git integration](docs/guide.md) · [CLI reference](docs/cli-v1.md) · [Encodings](docs/encodings.md) · [Grammars](docs/grammars.md) · [Translations](docs/translations.md)

## Build from source

Use Rust 1.100.1 with Cargo. Windows builds require the Visual Studio x64 C++ tools and a Windows SDK with `rc.exe` and `fxc.exe`. In PowerShell 7.4 or later, run `. .\scripts\msvc.ps1 -Setup` once, then `. .\scripts\msvc.ps1` in each new session.

On Ubuntu 24.04, install the [desktop dependencies](docs/guide.md#linux) and the build tools.

```sh
sudo apt install build-essential pkg-config clang cmake libx11-dev libx11-xcb-dev \
    libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libfontconfig1-dev \
    libfreetype-dev libvulkan-dev libssl-dev libzstd-dev
```

Run these commands from the repository root. For the CLI alone, run the first two.

```sh
cargo build --workspace --release --locked
cargo test --workspace --locked
cargo build --manifest-path crates/crabwise-gui/Cargo.toml --release --locked
cargo test --manifest-path crates/crabwise-gui/Cargo.toml --release --locked
```

The binaries are in `target/release` and `crates/crabwise-gui/target/release`.

### Package and verify

To build the archives in `target/dist`, use an up-to-date Python 3.11 or later. On Ubuntu, use `python3`. The verification script requires Git and tests the standalone programs before adding optional resources.

```sh
python -B scripts/package_cli.py
python -B scripts/package_cli.py --desktop
python -B scripts/package_cli.py --extras
python -B scripts/check_release.py
```

To build `.deb` packages on Ubuntu 24.04 amd64, install `dpkg-dev` and `desktop-file-utils`, then run `python3 -B scripts/package_deb.py`. The script reads both Linux archives and their `.sha256` files from `target/dist`.

Set `CRABWISE_DEB_MAINTAINER` to a public contact that can receive mail in the form `Name <email>`. GitHub Actions reads the repository variable of the same name. The default placeholder and GitHub's commit-only addresses produce test packages in `target/deb-test`, outside the distribution folder.

## Contributing

See the [contribution guide](CONTRIBUTING.md) to report bugs, add a translation or submit a change. Please [report security issues privately](SECURITY.md).

## License

Crabwise's original code is available under the [MIT License](LICENSE). Third-party notices and licenses are in `licenses` in portable archives and in `/usr/share/doc/crabwise` or `/usr/share/doc/crabwise-cli` for APT installations.
