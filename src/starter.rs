//! `alola new`: a small blog to start with, which is in the program itself.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};

macro_rules! files {
    ($($name:literal)*) => {
        [$(($name, include_bytes!(concat!("../starter/", $name)) as &[u8])),*]
    };
}

/// The files in `starter/`. A test finds one that is missing here.
const FILES: &[(&str, &[u8])] = &files![
    "assets/harbour.png"
    "assets/icon.svg"
    "config/config.yml"
    "content/404.md"
    "content/about.md"
    "content/blog/first-post.md"
    "content/blog/index.md"
    "content/blog/pictures-and-links.md"
    "content/index.md"
    "content/search.md"
    "content/tags/index.md"
    "content/tags/pictures.md"
    "content/tags/writing.md"
    "themes/slipway/blog.twig"
    "themes/slipway/index.twig"
    "themes/slipway/layout.twig"
    "themes/slipway/parts/cards.twig"
    "themes/slipway/parts/link.twig"
    "themes/slipway/pico-theme.yml"
    "themes/slipway/post.twig"
    "themes/slipway/search.twig"
    "themes/slipway/style.css"
    "themes/slipway/tag.twig"
    "themes/slipway/tags.twig"
    "themes/slipway/theme.js"
];

/// Writes the blog into a folder, which must be new or empty.
pub fn make(folder: &Path) -> Result<()> {
    let cannot = |path: &Path| format!("cannot write {}", path.display());
    if let Some(why) = crate::windows::refuses(folder) {
        bail!("{}: {why}", folder.display());
    }
    match fs::read_dir(folder) {
        Ok(mut entries) => {
            if entries.next().is_some() {
                bail!(
                    "{} is not empty (hint: `alola new` needs a new folder)",
                    folder.display()
                );
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e).with_context(|| cannot(folder)),
    }
    for (name, bytes) in FILES {
        let path = folder.join(name);
        if let Some(above) = path.parent() {
            fs::create_dir_all(above).with_context(|| cannot(above))?;
        }
        let mut file = fs::File::create_new(&path).with_context(|| cannot(&path))?;
        file.write_all(bytes).with_context(|| cannot(&path))?;
    }
    Ok(())
}
