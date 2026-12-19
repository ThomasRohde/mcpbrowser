// The browser ships the same static editor as Pages. Only public Canvas
// runtime assets are eligible. No filesystem paths come from a web request.
use std::{env, fs, path::Path};

fn collect(root: &Path, dir: &Path, entries: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let file = entry.path();
        if kind.is_dir() {
            collect(root, &file, entries);
        } else if kind.is_file() {
            let path = file
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/");
            let mime = match file.extension().and_then(|v| v.to_str()) {
                Some("html") if path == "index.html" => "text/html",
                Some("js") if path.starts_with("js/") => "text/javascript",
                Some("css") => "text/css",
                Some("svg") => "image/svg+xml",
                Some("woff2") => "font/woff2",
                Some("txt") if path.starts_with("fonts/") => "text/plain",
                _ => continue,
            };
            entries.push(format!("{path:?} => Some(({mime:?}, include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../site/canvas/\", {path:?})))),"));
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=../../site/canvas");
    let root = Path::new("../../site/canvas");
    let mut entries = vec![];
    collect(root, root, &mut entries);
    entries.sort();
    let code = format!(
        "fn asset(path: &str) -> Option<(&'static str,&'static [u8])> {{match path {{\n{}\n_ => None}}}}",
        entries.join("\n")
    );
    fs::write(
        Path::new(&env::var("OUT_DIR").unwrap()).join("assets.rs"),
        code,
    )
    .unwrap();
}
