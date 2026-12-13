use std::env;
use std::path::{Path, PathBuf};

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let workspace_root = manifest_dir
        .ancestors()
        .nth(2)
        .expect("Failed to find workspace root");
    let assets_dir = workspace_root.join("assets");

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let exe_dir = out_dir
        .ancestors()
        .nth(3)
        .expect("Failed to determine target profile directory");

    for dir in ["tables", "dicts"] {
        let src = assets_dir.join(dir);
        if src.exists() {
            copy_dir(src, exe_dir.join(dir)).expect("Failed to copy directory");
        }
    }
}

fn copy_dir(src: impl AsRef<Path>, dst: impl AsRef<Path>) -> std::io::Result<()> {
    println!("cargo:rerun-if-changed={}", src.as_ref().display());

    std::fs::create_dir_all(&dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let target = dst.as_ref().join(entry.file_name());

        if entry.file_type()?.is_dir() {
            copy_dir(&path, &target)?;
        } else {
            println!("cargo:rerun-if-changed={}", path.display());
            std::fs::copy(&path, target)?;
        }
    }
    Ok(())
}
