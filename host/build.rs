// Inlines engine/src/*.rt into one file. The sources stay in the part of Rattle's Rust dialect that rustc accepts too.
use std::{env, fs, path::Path};

fn read(path: &str) -> String {
    println!("cargo:rerun-if-changed={path}");
    let text = fs::read_to_string(path).expect(path);
    text.lines().filter(|l| !l.starts_with("#![dialect(")).map(|l| format!("{l}\n")).collect()
}

// Puts each `mod name;` of a root module in its place.
fn inline(folder: &str, root: &str) -> String {
    let mut out = String::new();
    for line in read(&format!("{folder}/{root}")).lines() {
        let start = if line.starts_with("pub ") { "pub mod " } else { "mod " };
        match line.strip_prefix(start).and_then(|l| l.strip_suffix(';')) {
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
