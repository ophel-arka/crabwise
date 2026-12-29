#[cfg(feature = "desktop")]
mod build_locales;

#[cfg(not(feature = "desktop"))]
fn main() {}

#[cfg(feature = "desktop")]
use resvg::{tiny_skia, usvg};
#[cfg(feature = "desktop")]
use std::{env, fs, path::PathBuf};

#[cfg(feature = "desktop")]
const SYMBOL: &str = "assets/crabwise.svg";
#[cfg(feature = "desktop")]
const SIZES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];

#[cfg(feature = "desktop")]
fn png(tree: &usvg::Tree, side: u32) -> Vec<u8> {
    let scale = side as f32 / tree.size().width();
    let mut image = tiny_skia::Pixmap::new(side, side).unwrap();
    resvg::render(
        tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut image.as_mut(),
    );
    image.encode_png().expect("encode application icon")
}

#[cfg(feature = "desktop")]
fn main() {
    println!(
        "cargo:rustc-env=CRABWISE_TARGET={}",
        env::var("TARGET").unwrap()
    );
    println!("cargo:rerun-if-changed={SYMBOL}");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=locales");
    println!("cargo:rerun-if-changed=tests/locales");
    build_locales::generate(std::path::Path::new("locales"), &out.join("languages.rs"))
        .unwrap_or_else(|e| panic!("Invalid Fluent catalogue: {e}"));
    let tree = usvg::Tree::from_data(&fs::read(SYMBOL).unwrap(), &usvg::Options::default())
        .expect("parse Crabwise SVG");
    assert_eq!(tree.size().width(), tree.size().height());
    fs::write(out.join("crabwise.png"), png(&tree, 128)).unwrap();

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=assets/windows.rc");
    fs::write(
        out.join("crabwise-version.h"),
        format!(
            "#define CW_VERSION {},{},{},0\n#define CW_VERSION_STR \"{}\"\n",
            env!("CARGO_PKG_VERSION_MAJOR"),
            env!("CARGO_PKG_VERSION_MINOR"),
            env!("CARGO_PKG_VERSION_PATCH"),
            env!("CARGO_PKG_VERSION"),
        ),
    )
    .unwrap();
    // ICO directory followed by one transparent PNG for each scale.
    // In a directory entry, a zero width or height represents 256 pixels.
    let mut icon = vec![0, 0, 1, 0];
    icon.extend((SIZES.len() as u16).to_le_bytes());
    let mut pixels = Vec::new();
    let data_start = 6 + 16 * SIZES.len();
    for size in SIZES {
        let bytes = png(&tree, size);
        icon.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        icon.extend((bytes.len() as u32).to_le_bytes());
        icon.extend(((data_start + pixels.len()) as u32).to_le_bytes());
        pixels.extend(bytes);
    }
    icon.extend(pixels);
    fs::write(out.join("crabwise.ico"), icon).unwrap();
    embed_resource::compile_for(
        "assets/windows.rc",
        ["crabwise"],
        embed_resource::ParamsIncludeDirs([out]),
    )
    .manifest_required()
    .expect("embed the Windows application icon and version");
}
