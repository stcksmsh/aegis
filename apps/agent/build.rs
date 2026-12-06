//! Embeds every `locales/*.json`, so a language added on Weblate needs no code change.
//! Which ones the app offers is decided at run time by how much of each is translated.

use std::path::PathBuf;

fn main() {
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../locales");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files: Vec<(String, PathBuf)> = std::fs::read_dir(&dir)
        .expect("locales/ folder")
        .filter_map(|e| {
            let path = e.ok()?.path();
            if path.extension()? != "json" {
                return None;
            }
            // Weblate names files like "pt_BR"; browsers and the API use "pt-BR".
            let code = path.file_stem()?.to_str()?.replace('_', "-");
            Some((code, path))
        })
        .collect();
    files.sort();
    let mut out = String::from("&[\n");
    for (code, path) in &files {
        println!("cargo:rerun-if-changed={}", path.display());
        out += &format!(
            "    ({code:?}, include_str!({:?})),\n",
            path.display().to_string()
        );
    }
    out += "]\n";
    let dest = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("locales.rs");
    std::fs::write(dest, out).expect("write locales.rs");
}
