//! Puts the files of the app's page and the pictures of the themes into the program, all
//! that there are, so that none can be forgotten.

use std::path::{Path, PathBuf};
use std::{env, fs, io};

/// The files with one of these endings, by name.
fn files(folder: &Path, endings: &[&str]) -> io::Result<Vec<(String, PathBuf)>> {
    println!("cargo:rerun-if-changed={}", folder.display());
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if !name.starts_with('.') && endings.iter().any(|ending| name.ends_with(ending)) {
            println!("cargo:rerun-if-changed={}", path.display());
            found.push((name.into_owned(), path));
        }
    }
    found.sort();
    Ok(found)
}

fn list(name: &str, files: &[(String, PathBuf)]) -> String {
    let lines = files.iter().map(|(name, path)| {
        let path = path.display().to_string();
        format!("    ({name:?}, include_bytes!({path:?})),\n")
    });
    let lines: String = lines.collect();
    format!("pub static {name}: &[(&str, &[u8])] = &[\n{lines}];\n")
}

fn main() -> io::Result<()> {
    let own = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let page = files(&own.join("ui"), &[".html", ".css", ".js"])?;
    let pictures = files(&own.join("../docs/pictures/themes"), &[".jpg"])?;
    let text = list("PAGE", &page) + &list("THEME_PICTURES", &pictures);
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap_or_default());
    fs::write(out.join("files.rs"), text)
}
