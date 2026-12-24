// Inlines engine/src/*.rt into one file. The sources stay in the part of Rattle's Rust dialect that rustc accepts too.
use std::{env, fs, path::Path};

fn read(path: &str) -> String {
    println!("cargo:rerun-if-changed={path}");
    let text = fs::read_to_string(path).expect(path);
    text.lines().filter(|l| !l.starts_with("#![dialect(")).map(|l| format!("{l}\n")).collect()
}

fn main() {
    let mut out = String::from("extern crate alloc;\n");
    for line in read("../engine/src/lib.rt").lines() {
        match line.strip_prefix("pub mod ").and_then(|l| l.strip_suffix(';')) {
            Some(name) => out += &format!("pub mod {name} {{\n{}}}\n", read(&format!("../engine/src/{name}.rt"))),
            None => out += &format!("{line}\n"),
        }
    }
    let dir = env::var("OUT_DIR").unwrap();
    fs::write(Path::new(&dir).join("engine.rs"), out).unwrap();
    let app = read("../app/src/main.rt").replace("engine::", "rattle_engine::").replace("rattle_engine::rattle_engine::", "rattle_engine::engine::");
    fs::write(Path::new(&dir).join("app.rs"), app).unwrap();
}
