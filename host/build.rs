// Inlines engine/src/*.rt into one file. The sources stay in the part of Rattle's Rust dialect that rustc accepts too.
use std::{env, fs, path::Path};

fn read(path: &str) -> String {
    println!("cargo:rerun-if-changed={path}");
    let text = fs::read_to_string(path).expect(path);
    text.lines().filter(|l| !l.starts_with("#![dialect(")).map(|l| format!("{l}\n")).collect()
}

// The files that `source` shows, as a module in place of app/src/library.rt.
fn library() -> String {
    let mut names: Vec<String> = vec!["AGENTS.md".into()];
    for folder in ["engine/src", "app/src", "docs", "games"] {
        println!("cargo:rerun-if-changed=../{folder}");
        for entry in fs::read_dir(format!("../{folder}")).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            if [".rt", ".md", ".rw"].iter().any(|end| name.ends_with(end)) {
                names.push(format!("{folder}/{name}"));
            }
        }
    }
    names.sort();
    let mut out = String::from("const FILES: &[(&str, &[u8])] = &[\n");
    for name in names {
        let path = fs::canonicalize(format!("../{name}")).unwrap();
        out += &format!("(\"{name}\", include_bytes!({path:?})),\n");
    }
    out + "];
pub fn names() -> Vec<String> { FILES.iter().map(|f| f.0.to_string()).collect() }
pub fn file(name: &str) -> Option<Vec<u8>> { FILES.iter().find(|f| f.0 == name).map(|f| f.1.to_vec()) }
"
}

// Puts each `mod name;` of a root module in its place.
fn inline(folder: &str, root: &str) -> String {
    let mut out = String::new();
    for line in read(&format!("{folder}/{root}")).lines() {
        let start = if line.starts_with("pub ") { "pub mod " } else { "mod " };
        match line.strip_prefix(start).and_then(|l| l.strip_suffix(';')) {
            Some("library") => out += &format!("mod library {{\n{}}}\n", library()),
            Some(name) => out += &format!("{start}{name} {{\n{}}}\n", read(&format!("{folder}/{name}.rt"))),
            None => out += &format!("{line}\n"),
        }
    }
    out
}

fn main() {
    let dir = env::var("OUT_DIR").unwrap();
    let engine = String::from("extern crate alloc;\n") + &inline("../engine/src", "lib.rt");
    fs::write(Path::new(&dir).join("engine.rs"), engine).unwrap();
    // The package's library is this crate's `engine`.
    let app = inline("../app/src", "main.rt").replace("use engine::", "use rattle_engine::");
    fs::write(Path::new(&dir).join("app.rs"), app).unwrap();
}
