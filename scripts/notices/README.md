# Notices for graphics dependencies

The license texts in this directory come from the revisions recorded in each Rust package's `.cargo_vcs_info.json`. The crates.io manifests declare the MIT license. The upstream repositories keep the text at their root.

- [taffy 0.16.1](https://github.com/DioxusLabs/taffy/blob/d0ab9cf7344d702d2d24774d31e5237bde989c14/LICENSE)
- [harfrust 0.5.2](https://github.com/harfbuzz/harfrust/blob/efdae3142ab76a2f1524d72cff9e3dfdc5afd7ca/LICENSE)
- [zed-xim-ctext and zed-xim-parser 0.3.0](https://github.com/zed-industries/xim-rs/blob/79288e8e39c58620da46eb2be632b304e81b05bb/LICENSE)

When a crate includes notices, the packaging script uses the files from the crate. If a local text is missing and the crate offers Apache 2.0, the script includes the standard text from the Rust distribution. For seahash 4.1.0 it retains the authors and MIT declaration from the manifest alongside Rust's MIT text. The index in `licenses/NOTICE.txt` maps each component to its full license text. Identical texts appear only once.
