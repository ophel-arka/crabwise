# Contributing to Crabwise

## Report a problem

Search existing issues first. For a new bug, include the Crabwise version, operating system, steps to reproduce, expected result and actual result. You can get the version with `crabwise-cli --version`.

A short pair of invented files usually explains a comparison issue best. For a merge, include the common ancestor as well. If the bug depends on encoding, line endings or a missing final newline, say so. Remove personal paths and private data from screenshots and logs.

Follow the [security policy](SECURITY.md) for suspected vulnerabilities.

## Make a change

1. Follow the [build instructions](README.md#build-from-source) and reproduce the issue locally.
2. Keep the patch focused. Include a regression test for behavior changes. For a UI change, describe how to try it and include a screenshot if useful.
3. Run the checks for the parts you changed. Mention the operating system and checks in your pull request.

The root workspace contains the comparison engine, file handling and CLI. The desktop app has its own Cargo workspace. Run the following commands from the repository root for the engine or CLI.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

For the desktop app, also run the following checks.

```sh
cargo fmt --manifest-path crates/crabwise-gui/Cargo.toml --all -- --check
cargo test --manifest-path crates/crabwise-gui/Cargo.toml --release --locked
```

For translations and file formats, see [Adding a language](docs/translations.md) and [Text grammars](docs/grammars.md). Keep source code, documentation and issue descriptions in English. Use the target language in translation files.

Only submit code and sample data you have permission to share. Original contributions are licensed under the [MIT License](LICENSE). Identify the source and license of any third-party material.
