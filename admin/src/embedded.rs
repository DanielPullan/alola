//! The files in the program itself, which `build.rs` puts there.

include!(concat!(env!("OUT_DIR"), "/files.rs"));

/// A file of the app's page by its path, with its kind.
pub fn page(path: &str) -> Option<(&'static str, &'static [u8])> {
    let name = match path.strip_prefix('/')? {
        "" => "index.html",
        "index.html" => return None,
        name => name,
    };
    let (_, bytes) = PAGE.iter().find(|(own, _)| *own == name)?;
    let kind = match name.rsplit_once('.')?.1 {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        _ => "text/javascript; charset=utf-8",
    };
    Some((kind, bytes))
}
