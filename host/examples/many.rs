// How the cost grows with the number of things: a tick, and what a picture needs before anything is drawn.
//   cargo run --release --example many
use rattle_engine::engine::Engine;
use rattle_engine::render;
use std::time::Instant;

fn run(e: &mut Engine, c: &str) {
    let r = e.run(c.as_bytes());
    assert!(r.ok, "{c}: {}", String::from_utf8_lossy(&r.text));
}

fn time(times: u32, mut f: impl FnMut()) -> f64 {
    let t = Instant::now();
    for _ in 0..times {
        f();
    }
    t.elapsed().as_secs_f64() * 1000.0 / times as f64
}

// `kind`: what each thing is. They stand on a floor, 40 in a row, in layers of 1600.
fn world(n: i64, kind: &str) -> Engine {
    let mut e = Engine::new();
    run(&mut e, "tags a");
    run(&mut e, "spawn floor body=static pos=0,-0.5,0 size=200,1,200");
    run(&mut e, "world cam=0,30,60");
    for i in 0..n {
        run(&mut e, &format!("spawn #a {kind} {} pos={},{},{}", if i % 2 == 0 { "shape=sphere" } else { "" }, (i % 40) * 2 - 40, 1 + i / 1600 * 2, (i / 40 % 40) * 2 - 40));
    }
    e
}

fn main() {
    for (name, kind, rule) in [
        ("static", "body=static", ""),
        ("dynamic", "body=dynamic", ""),
        ("dynamic + rule", "body=dynamic", "rule r on tick #a { self.vel.x += sin(tick() + self.id) * 0.1; }"),
        ("none + rule", "", "rule r on tick #a { self.yaw += 1; }"),
    ] {
        for n in [500, 2000, 4000] {
            let mut e = world(n, kind);
            if !rule.is_empty() {
                run(&mut e, rule);
            }
            run(&mut e, "step 90");
            let tick = time(20, || run(&mut e, "step 1"));
            let items = time(20, || drop(render::items(&e.world, &e.bank)));
            let hash = time(20, || { std::hint::black_box(e.world.hash()); });
            let picture = time(1, || drop(render::rows(&e.world, &e.bank, &render::scene(&e.world, &e.bank, 480, 270), 0, 270)));
            println!("{name:15} {n:5}  tick {tick:7.3}  items {items:6.3}  hash {hash:6.3}  picture {picture:6.1} ms");
        }
    }
}
