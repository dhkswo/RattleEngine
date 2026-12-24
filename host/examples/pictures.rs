// Draws the games from many sides, and prints the time of a picture and one hash of all: a faster renderer must keep the hash.
use rattle_engine::engine::Engine;
use rattle_engine::render;
use std::time::Instant;

fn main() {
    let mut all = 0xcbf29ce484222325u64;
    for game in ["courtyard", "platformer", "tag", "workshop", "crowd"] {
        let mut e = Engine::new();
        let text = if game == "crowd" {
            let mut t = String::from("tags a\nspawn floor body=static pos=0,-0.5,0 size=200,1,200\nworld cam=0,14,34 look=0,0,0\n");
            for i in 0..1000 {
                t += &format!("spawn #a body=dynamic {} pos={},{},{}\n", if i % 2 == 0 { "shape=sphere" } else { "yaw=30" }, (i % 20) * 2 - 20, 1 + i / 400 * 2, (i / 20 % 20) * 2 - 20);
            }
            t
        } else {
            std::fs::read_to_string(format!("{}/../games/{game}.rw", env!("CARGO_MANIFEST_DIR"))).unwrap()
        };
        let mut held = String::new();
        for l in text.lines() {
            held += l;
            held.push('\n');
            if rattle_engine::lexer::depth(held.as_bytes()) <= 0 {
                let r = e.run(std::mem::take(&mut held).as_bytes());
                assert!(r.ok, "{}", String::from_utf8_lossy(&r.text));
            }
        }
        let (mut time, mut n) = (0.0, 0);
        for view in ["", "world cam=3,2,9 look=0,1,0", "world cam=0,30,0.01 look=0,0,0", "world cam=-6,1,-6 look=0,0.5,0 fov=100", "world ortho=14", "world ortho=0 cam=0,0.4,3 look=5,3,-9 sun=1,0.2,0.3"] {
            e.run(view.as_bytes());
            for _ in 0..2 {
                e.run(b"step 20");
                let t = Instant::now();
                let p = render::picture(&e.world, &e.bank, 480, 270);
                time += t.elapsed().as_secs_f64() * 1000.0;
                n += 1;
                for b in p {
                    all = (all ^ b as u64).wrapping_mul(0x100000001b3);
                }
            }
        }
        println!("{game} ms={:.1}", time / n as f64);
    }
    println!("hash={all:016x}");
}
