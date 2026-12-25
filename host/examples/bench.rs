// Performance gate. Prints one line per case and exits with 1 if one is over its limit.
use rattle_engine::engine::Engine;
use std::time::Instant;

fn run(e: &mut Engine, c: &str) {
    let r = e.run(c.as_bytes());
    assert!(r.ok, "{c}: {}", String::from_utf8_lossy(&r.text));
}

fn case(name: &str, limit_ms: f64, times: u32, mut f: impl FnMut()) -> bool {
    f();
    let t = Instant::now();
    for _ in 0..times {
        f();
    }
    let ms = t.elapsed().as_secs_f64() * 1000.0 / times as f64;
    let ok = ms <= limit_ms;
    println!("{} {name} ms={ms:.3} limit={limit_ms}", if ok { "pass" } else { "FAIL" });
    ok
}

fn load(e: &mut Engine, text: &str) {
    let mut held = String::new();
    for l in text.lines() {
        held += l;
        held.push('\n');
        if rattle_engine::lexer::depth(held.as_bytes()) <= 0 {
            run(e, &std::mem::take(&mut held));
        }
    }
}

fn crowd(n: i64) -> Engine {
    let mut e = Engine::new();
    run(&mut e, "tags a");
    run(&mut e, "spawn floor body=static pos=0,-0.5,0 size=200,1,200");
    for i in 0..n {
        run(&mut e, &format!("spawn #a body=dynamic {} pos={},{},{}", if i % 2 == 0 { "shape=sphere" } else { "" }, (i % 20) * 2 - 20, 1 + i / 400 * 2, (i / 20 % 20) * 2 - 20));
    }
    run(&mut e, "rule r on tick #a { self.vel.x += sin(tick() + self.id) * 0.1; }");
    run(&mut e, "step 60");
    e
}

fn main() {
    let mut ok = true;
    let mut a = crowd(100);
    ok &= case("tick, 100 dynamic bodies with a rule each", 1.0, 300, || run(&mut a, "step 1"));
    let mut b = crowd(1000);
    ok &= case("tick, 1000 dynamic bodies with a rule each", 16.0, 60, || run(&mut b, "step 1"));
    let mut c = Engine::new();
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../games/courtyard.rw")).unwrap();
    load(&mut c, &text);
    run(&mut c, "do @player.hp = 1000000;");
    ok &= case("tick, courtyard game with 2 path searches", 1.0, 300, || run(&mut c, "step 1"));
    ok &= case("shot 320x180, courtyard, shadows on", 250.0, 5, || run(&mut c, "shot x.png 320 180"));
    ok &= case("look 80x24, courtyard", 10.0, 30, || run(&mut c, "look 80 24"));
    let many: Vec<String> = (0..4000).map(|i| format!("spawn thing{i} body=static pos={},{},{}", i % 40, i / 1600, i / 40 % 40)).collect();
    ok &= case("load 4000 things", 1000.0, 3, || {
        let mut e = Engine::new();
        many.iter().for_each(|line| run(&mut e, line));
    });
    ok &= case("save + load, 1000 bodies", 10.0, 30, || {
        run(&mut b, "save s");
        run(&mut b, "load s");
    });
    let mut w = Engine::new();
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../games/workshop.rw")).unwrap();
    load(&mut w, &text);
    ok &= case("shot 320x180, workshop, textures and a model", 250.0, 10, || run(&mut w, "shot a.png 320 180"));
    ok &= case("texture 128, 2 noises", 100.0, 10, || run(&mut w, "texture t 128 { light = noise(u * 8, v * 8, 8) + noise(u * 32, v * 32, 32); }"));
    ok &= case("sound of 1 second, 1 wave and a filter", 100.0, 10, || run(&mut w, "sound s 1 { out = low(saw(hz), 2000) * exp2(-t * 5); }"));
    ok &= case("tune of 32 steps, 4 instruments", 500.0, 5, || run(&mut w, "tune tn 104 { pluck \"c4 . e4 g4 . e4 c5 . a3 . c4 e4 . c4 a4 . f3 . a3 c4 . a3 f4 . g3 . b3 d4 . b3 g4 .\"; pad \"c3 - - - . . . . a2 - - - . . . .\"; kick \"x . . . x . . .\"; hat \"x . x . x . x .\" }"));
    std::process::exit(if ok { 0 } else { 1 });
}
