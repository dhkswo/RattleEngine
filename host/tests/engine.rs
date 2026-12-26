// Built with overflow checks, so an operator that Rattle would have to prove is caught here if it ever fails.
use rattle_engine::engine::Engine;
use rattle_engine::lexer::depth;
use rattle_engine::text::{Out, parse_number};

fn feed(e: &mut Engine, script: &str) -> Vec<(bool, String)> {
    let mut replies = Vec::new();
    let mut held = String::new();
    for line in script.lines() {
        held += line;
        if depth(held.as_bytes()) > 0 {
            held.push('\n');
            continue;
        }
        let r = e.run(held.as_bytes());
        replies.push((r.ok, String::from_utf8(r.text).unwrap()));
        held.clear();
    }
    assert!(held.is_empty(), "unclosed: {held}");
    replies
}

// A dump, whose last line is only its reply.
fn rebuild(e: &mut Engine, dump: &str) {
    for (ok, text) in feed(e, dump.trim_end().rsplit_once('\n').unwrap().0) {
        assert!(ok, "{text}");
    }
}

fn good(e: &mut Engine, script: &str) -> String {
    let all = feed(e, script);
    for (ok, text) in &all {
        assert!(ok, "{text}");
    }
    all.last().map(|r| r.1.clone()).unwrap_or_default()
}

fn game(name: &str) -> Engine {
    let mut e = Engine::new();
    good(&mut e, &std::fs::read_to_string(format!("../games/{name}.rw")).unwrap());
    e
}

fn err(e: &mut Engine, command: &str, code: &str) {
    let r = e.run(command.as_bytes());
    let text = String::from_utf8(r.text).unwrap();
    assert!(text.lines().last().unwrap().starts_with(&format!("err {code} ")), "{command}: {text}");
}

#[test]
fn numbers_round_trip() {
    for v in (0..200000i64).chain((1 << 40)..(1 << 40) + 70000) {
        let mut out = Out::new();
        out.num(v);
        assert_eq!(parse_number(&out.b, 0), (v, out.b.len()));
    }
}

#[test]
fn math() {
    let mut e = Engine::new();
    for d in -720..=720 {
        let r = good(&mut e, &format!("eval sin({d}), cos({d})"));
        let v: Vec<f64> = r.split_whitespace().skip(1).map(|s| s.parse().unwrap()).collect();
        assert!((v[0] - (d as f64).to_radians().sin()).abs() < 1e-4, "{d} {r}");
        assert!((v[1] - (d as f64).to_radians().cos()).abs() < 1e-4, "{d} {r}");
    }
    for d in -179..=180 {
        let r = good(&mut e, &format!("eval atan2(sin({d})*9, cos({d})*9)"));
        let v: f64 = r[3..].trim().parse().unwrap();
        assert!((v - d as f64).abs() < 0.02 || (v - d as f64).abs() > 359.9, "{d} {r}");
    }
    good(&mut e, "expect abs(sqrt(1000000) - 1000) < 0.001");
    good(&mut e, "expect 1 + 2 * 3 == 7 && !(1 > 2) || 1 / 0");
    good(&mut e, "expect rand(2, 5) >= 2 && rand(2, 5) < 5");
}

#[test]
fn every_error_is_reported() {
    let mut e = game("platformer");
    let before = e.world.hash();
    err(&mut e, "stp 3", "bad_command");
    err(&mut e, "spawn x pos=1", "bad_syntax");
    err(&mut e, "spawn x bounc=1", "bad_prop");
    err(&mut e, "spawn x bounce=2", "bad_value");
    err(&mut e, "spawn x body=1.5", "bad_value");
    err(&mut e, "spawn x mass=0", "bad_value");
    err(&mut e, "spawn x from nope", "bad_name");
    err(&mut e, "spawn player", "name_taken");
    err(&mut e, "spawn x id=5", "read_only");
    err(&mut e, "spawn x parent=@nobody", "no_entity");
    err(&mut e, "rule r on tick #nope { }", "bad_name");
    err(&mut e, "rule r on tick { $nope = 1; }", "bad_name");
    err(&mut e, "rule r on tick { let a = 1 let b = 2 }", "bad_syntax");
    err(&mut e, "do @player.age = 3;", "read_only");
    err(&mut e, "do @player.parent = @player;", "bad_value");
    err(&mut e, "eval 1/0", "div_zero");
    err(&mut e, "eval @nobody.pos.x", "no_entity");
    err(&mut e, "do while 1 { }", "budget");
    err(&mut e, "expect 1 == 2", "expect_failed");
    err(&mut e, "load nope", "bad_name");
    assert_eq!(e.world.hash(), before, "a failed command changed the world");
}

#[test]
fn bodies_rest_stack_and_slide() {
    let mut e = Engine::new();
    good(&mut e, "spawn floor body=static pos=0,-0.5,0 size=20,1,20");
    good(&mut e, "spawn a body=dynamic pos=0,3,0\nspawn b body=dynamic pos=0.2,4.5,0\nspawn c body=dynamic pos=0,6,0.1\nspawn s body=dynamic shape=sphere pos=5,4,0");
    good(&mut e, "step 240");
    good(&mut e, "expect abs(@a.pos.y - 0.5) < 0.02\nexpect abs(@b.pos.y - 1.5) < 0.03\nexpect abs(@c.pos.y - 2.5) < 0.04\nexpect abs(@s.pos.y - 0.5) < 0.02");
    good(&mut e, "expect @a.ground == @floor && @b.ground == @a && @c.ground == @b");
    good(&mut e, "do @a.vel.x = 0; @s.vel.x = 0;\nstep 60\nexpect abs(@s.pos.x - 5) < 0.01");
}

#[test]
fn no_catching_on_seams() {
    let mut e = Engine::new();
    for x in -10..30 {
        good(&mut e, &format!("spawn body=static friction=0 pos={x},-0.5,0"));
    }
    good(&mut e, "spawn a body=dynamic friction=0 pos=-5,0.5,0 vel.x=6\nspawn b body=dynamic shape=sphere friction=0 pos=-7,0.5,0 vel.x=6\nstep 180");
    good(&mut e, "expect @a.vel.x > 5.9 && @a.pos.x > 12.5\nexpect @b.vel.x > 5.8 && abs(@b.pos.y - 0.5) < 0.02");
}

// Everything overlaps in x here, so pairs are looked for along z.
#[test]
fn a_long_road() {
    let mut e = Engine::new();
    good(&mut e, "tags box\nspawn floor body=static pos=0,-0.5,0 size=10,1,2000");
    for i in 0..400 {
        good(&mut e, &format!("spawn #box body=dynamic size=1,1,1 pos={},{},{}", i % 2, 1 + i % 3, i * 2 - 400));
    }
    good(&mut e, "spawn wall body=static pos=0,1,500 size=10,2,1\nspawn fast #box body=dynamic pos=0,0.5,480 vel=0,0,200 friction=0\nstep 120");
    good(&mut e, "expect count(#box) == 401\nexpect @fast.pos.z < 500");
    for b in e.world.ents.iter().filter(|b| b.tags != 0) {
        assert!((b.p[1] - 32768).abs() < 700, "{} at {}", b.id, b.p[1]);
    }
}

#[test]
fn fast_things_do_not_tunnel() {
    let mut e = Engine::new();
    good(&mut e, "world gravity=0,0,0\nspawn wall body=static pos=10,0,0 size=0.3,9,9");
    good(&mut e, "spawn a body=dynamic size=0.4,0.4,0.4 vel.x=90\nspawn b body=dynamic shape=sphere pos=0,2,0 size=0.4,0.4,0.4 vel.x=90 bounce=1\nstep 60");
    good(&mut e, "expect @a.pos.x < 10\nexpect @b.pos.x < 10 && @b.vel.x < -89");
}

#[test]
fn a_lift_carries() {
    let mut e = Engine::new();
    good(&mut e, "spawn lift body=kinematic size=4,0.5,4 vel=2,1,0 friction=1\nspawn box body=dynamic pos=0,0.8,0 friction=1\nstep 120");
    good(&mut e, "expect abs(@box.pos.x - @lift.pos.x) < 0.3\nexpect abs(@box.pos.y - @lift.pos.y - 0.75) < 0.05");
}

#[test]
fn events_and_order() {
    let mut e = Engine::new();
    good(&mut e, "tags p q\nvar n=0\nglobal g=0 left=0\nprefab gate #q body=static sensor=1");
    good(&mut e, "rule a on hit #p #q { $g += 1; }\nrule b on leave #p #q { $left += 1; }\nrule c on signal later #p { self.n += 1; }\nrule d on start { after(5, later, 0); }");
    good(&mut e, "world gravity=0,0,0\nspawn from gate pos=3,0,0\nspawn x #p body=dynamic vel.x=5\nstep 120");
    good(&mut e, "expect $g == 1 && $left == 1 && @x.n == 1");
    let r = good(&mut e, "press fire 3\nstep 1\nexpect key(fire)\nstep 5\nexpect !key(fire)\nevents 9");
    assert!(r.contains("press fire") && r.contains("release fire"), "{r}");
}

#[test]
fn faults_do_not_stop_the_game() {
    let mut e = Engine::new();
    good(&mut e, "global g=0\nrule bad on tick { $g = 1 / 0; }\nrule fine on tick { $g += 1; }");
    let r = good(&mut e, "step 10");
    assert_eq!(r.matches("fault").count(), 1, "{r}");
    good(&mut e, "expect $g == 10");
}

#[test]
fn dump_and_saves_restore_the_future() {
    for name in ["courtyard", "platformer"] {
        let mut e = game(name);
        good(&mut e, "press right\nstep 47\npress jump 4\nstep 6\nsave s");
        let text = String::from_utf8(e.run(b"dump").text).unwrap();
        let (script, _) = text.rsplit_once("\nok").unwrap();
        let mut f = Engine::new();
        good(&mut f, script);
        assert_eq!(e.world.hash(), f.world.hash(), "{name}");
        let a = good(&mut e, "step 200");
        assert_eq!(a, good(&mut f, "step 200"), "{name}");
        assert_eq!(a, good(&mut e, "load s\nstep 200"), "{name}");
    }
}

#[test]
fn platformer_can_be_won() {
    let mut e = game("platformer");
    let r = good(&mut e, "press right\nstep until @player.pos.x > 0.3\npress jump 2\nstep 9\nstep until @player.pos.x > 5.3 && @player.ground != 0\npress jump 2\nstep 9\nstep until @player.pos.x > 11 && @player.ground != 0\npress jump 2\nstep 9\nstep until @player.pos.x > 16.8 && @player.ground != 0\npress jump 2\nstep 200");
    assert!(r.contains("end") && r.contains("goal"), "{r}{}", String::from_utf8(e.run(b"state").text).unwrap());
}

// The rules shown in AGENTS.md, played to their end.
#[test]
fn the_documented_rules_work() {
    let doc = std::fs::read_to_string("../AGENTS.md").unwrap();
    let block = doc.split("## Rules by example\n\n```\n").nth(1).unwrap().split("```").next().unwrap();
    let (head, rules) = block.split_once("\n\n").unwrap();
    let mut e = Engine::new();
    good(&mut e, &format!("tags lift enemy\nspawn floor body=static pos=0,-0.5,0 size=40,1,40\n{head}"));
    good(&mut e, "spawn player #player body=dynamic pos=0,0.5,0 friction=0\nspawn #enemy body=dynamic pos=0,0.5,6\nspawn #enemy body=dynamic pos=0,0.5,9");
    good(&mut e, rules);
    let r = good(&mut e, "press fire\nstep 900");
    assert!(r.contains("end win") && !r.contains("fault"), "{r}");
}

#[test]
fn views_agree() {
    let mut e = Engine::new();
    good(&mut e, "world cam=0,0,10 look=0,0,0\nspawn ball shape=sphere size=2,2,2 body=static\nspawn cube pos=0,0,-5 size=2,2,2 yaw=45 body=static");
    let r = good(&mut e, "look 40 20");
    assert!(r.contains("A @ball") && r.contains("near=9"), "{r}");
    let r = good(&mut e, "ray 0 0 10 0 0 -1");
    assert!(r.contains("hit=@ball dist=9 ") && r.contains("normal=0,0,1"), "{r}");
    let shot = e.run(b"shot a.png 64 36");
    assert_eq!(&shot.file[..4], &[137, 80, 78, 71]);
}

struct Dice(u64);
impl Dice {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n as u64) as usize
    }
}

#[test]
fn textures() {
    let mut e = Engine::new();
    assert_eq!(good(&mut e, "texture t 16 { color = rgb(u, v, 0); }"), "warn copies meet at a visible seam: let every pattern repeat in 0..1\nok warnings=1\n");
    assert_eq!(good(&mut e, "texture t 16 { light = 0.5 + 0.5 * noise(u * 4, v * 4, 4); a = x != 3; }"), "ok warnings=0\n");
    good(&mut e, "spawn wall pos=0,0,0 size=4,4,1 tex=t color=0xffffff\nspawn back pos=0,0,-3 size=9,9,1 glow=1\nworld cam=0,0,10 look=0,0,0 ortho=4");
    assert!(good(&mut e, "look 64 32").contains("B @back"), "rays pass through holes");
    good(&mut e, "do @wall.tex = none;");
    assert!(!good(&mut e, "look 64 32").contains("@back"));
    good(&mut e, "do @wall.tex = t;");
    // The product follows its name, and a failed change keeps the old one.
    let before = e.run(b"shot a.png 40 40").file;
    err(&mut e, "texture t 16 { while true { } }", "budget");
    err(&mut e, "texture t 1000 { }", "bad_value");
    err(&mut e, "texture t 16 { light = rand(0, 1); }", "bad_value");
    err(&mut e, "texture t 16 { light = $nope; }", "bad_name");
    err(&mut e, "texture none 16 { }", "name_taken");
    err(&mut e, "mesh t v 0 0 0 f 0 0 0", "name_taken");
    err(&mut e, "spawn tex=5", "bad_value");
    err(&mut e, "asset tt", "bad_name");
    assert!(before == e.run(b"shot a.png 40 40").file);
    good(&mut e, "save s\ntexture t 16 { color = 0xff0000; }");
    assert!(before != e.run(b"shot a.png 40 40").file);
    good(&mut e, "load s");
    assert!(before == e.run(b"shot a.png 40 40").file);
    let dump = good(&mut e, "dump");
    let mut f = Engine::new();
    rebuild(&mut f, &dump);
    assert!(before == f.run(b"shot a.png 40 40").file);
    assert!(e.run(b"asset t t.png").file.starts_with(b"\x89PNG"));
    // The example that `help assets` gives has to work.
    let help = good(&mut e, "help assets");
    let example = help.lines().find_map(|l| l.find("texture brick").map(|i| &l[i..])).unwrap();
    assert_eq!(good(&mut Engine::new(), example), "ok warnings=0\n");
}

#[test]
fn models_and_anims() {
    let mut e = Engine::new();
    let help = good(&mut e, "help assets");
    let example = |word: &str| help.lines().find_map(|l| l.find(word).map(|i| l[i..].to_string())).unwrap();
    assert_eq!(good(&mut e, &example("model hero")), "ok warnings=0\n");
    assert_eq!(good(&mut e, &example("anim walk")), "ok warnings=0\n");
    good(&mut e, "anim fall 0.5 { body.pitch = keys(p, 0, 90); leg_l.x = p; }");
    good(&mut e, "spawn a shape=model model=hero anim=walk size=1,2,1\nspawn b shape=model model=hero");
    good(&mut e, "step 19\nexpect @a.shown == walk\nexpect abs(@a.phase - 0.5) < 0.001\nexpect @a.mix == 1");
    // A change fades, and once stops at the end.
    good(&mut e, "do @a.anim = fall; @a.once = 1;\nstep 1\nexpect @a.back == walk\nexpect @a.mix < 1\nexpect @a.phase == 0");
    let fading = good(&mut e, "dump");
    good(&mut e, "step 40\nexpect @a.phase == 1\nexpect @a.mix == 1");
    let mut f = Engine::new();
    rebuild(&mut f, &fading);
    good(&mut f, "step 40");
    assert_eq!(e.world.hash(), f.world.hash());
    assert!(e.run(b"shot a.png 64 64").file == f.run(b"shot a.png 64 64").file);
    // A joint carries what hangs on it: the arm turns about the shoulder, and the hand with it.
    good(&mut e, "reset\nmodel m { arm size=1,1,1 off=0,-2,0; hand of arm at=0,-4,0 size=1,1,1; }\nanim up 1 { arm.pitch = 90; }");
    good(&mut e, "spawn m shape=model model=m anim=up\nworld cam=0,50,0 look=0,0,0 ortho=20");
    let rows: Vec<String> = good(&mut e, "look 40 20").lines().take(20).map(String::from).collect();
    let near: Vec<usize> = (0..20).filter(|y| rows[*y].contains('A')).collect();
    assert!(near.iter().all(|y| *y < 10) && near[0] <= 6, "both point to -z, which is up in this view: {near:?}");
    err(&mut e, "model m { a; a; }", "name_taken");
    err(&mut e, "model m { a of b; }", "bad_name");
    err(&mut e, "model m { }", "bad_value");
    err(&mut e, "model m { a shape=model; }", "bad_value");
    err(&mut e, "anim w 1 { arm.bend = 3; }", "bad_prop");
    err(&mut e, "anim w 0 { arm.x = 3; }", "bad_value");
    err(&mut e, "do @m.anim = m;", "bad_value");
    err(&mut e, "do @m.shown = up;", "read_only");
    assert!(good(&mut e, "model f { a size=1,1,1; b of a at=0,3,0; }").starts_with("warn b floats"));
    assert!(good(&mut e, "anim j 1 { arm.pitch = p * 90; }").starts_with("warn arm.pitch jumps by 90"));
    assert!(e.run(b"asset up a.png").file.starts_with(b"\x89PNG"));
    err(&mut e, "asset none a.png", "bad_name");
}

#[test]
fn sounds_and_tunes() {
    let mut e = Engine::new();
    let help = good(&mut e, "help assets");
    for word in ["sound jump", "sound pluck", "sound hit", "tune theme"] {
        let line = help.lines().find_map(|l| l.find(word).map(|i| l[i..].to_string())).unwrap();
        assert_eq!(good(&mut e, &line), "ok warnings=0\n", "{word}");
    }
    // A wave has the pitch that was asked for, and so do notes.
    good(&mut e, "sound tone 0.25 { out = sine(hz) * 0.5; }\ntune up 240 { tone \"a4 - - - a5 - - - | x . . . a3 - - -\" }");
    assert!(good(&mut e, "asset tone").lines().skip(1).take(14).all(|l| ["hz=439", "hz=440", "hz=441"].iter().any(|h| l.ends_with(h))));
    let up = good(&mut e, "asset up");
    let hz: Vec<i64> = up.lines().filter_map(|l| l.split("hz=").nth(1)).map(|n| n.parse().unwrap()).collect();
    assert!((hz[1] - 440).abs() < 5 && (hz[5] - 880).abs() < 9 && (hz[9] - 440).abs() < 5 && (hz[13] - 220).abs() < 5, "{hz:?}");
    // low() takes away what is high.
    good(&mut e, "sound dull 0.3 { out = low(sine(8000), 200); }\nsound kept 0.3 { out = low(sine(50), 2000); }");
    assert!(good(&mut e, "asset dull").starts_with("seconds=0.29999 peak=0.0"));
    assert!(good(&mut e, "asset kept").contains("peak=0.99") || good(&mut e, "asset kept").contains("peak=1"));
    assert!(good(&mut e, "sound no 0.1 { }").starts_with("warn it is silent"));
    assert!(good(&mut e, "sound hard 0.1 { out = sine(hz) * 3; }").starts_with("warn clipped samples"));
    // Played by rules, heard from the camera, and not part of the hash.
    good(&mut e, "tags b\nworld cam=0,0,10 look=0,0,0\nspawn right #b pos=20,0,0\nrule s on start { music(theme, 0.5); music(theme, 1); }");
    good(&mut e, "rule p on tick when tick() == 30 { play(tone, 1, @right); }\nrule q on tick when tick() == 60 { stop(theme); }\nstep 90");
    let mix = good(&mut e, "mix");
    assert!(mix.starts_with("play tick=1 name=theme left=0.5 right=0.5 until=60\nplay tick=30 name=tone left=0.1"), "{mix}");
    let file = e.run(b"mix a.wav").file;
    assert!(file.starts_with(b"RIFF") && file.len() == 44 + 90 * 22050 / 60 * 4);
    let mut f = Engine::new();
    rebuild(&mut f, &good(&mut e, "dump"));
    assert_eq!(e.world.hash(), f.world.hash());
    assert!(f.run(b"mix a.wav").file == file);
    // A new version of a sound is heard in the tunes that use it.
    let old = e.run(b"asset theme a.wav").file;
    good(&mut e, "sound pluck 0.2 { out = tri(hz) * (0.2 - t); }");
    assert!(e.run(b"asset theme a.wav").file != old);
    err(&mut e, "tune t 120 { pluck \"c4 h4\"; }", "bad_syntax");
    err(&mut e, "tune t 120 { theme \"c4\"; }", "bad_value");
    err(&mut e, "tune t 5 { pluck \"c4\"; }", "bad_value");
    err(&mut e, "tune t 120 { pluck \"\"; }", "bad_value");
    err(&mut e, "rule z on tick { let q = sine(4); }", "bad_name");
    err(&mut e, "rule z on tick { play(right, 1, 0); }", "bad_name");
}

#[test]
fn keys_have_players() {
    let mut e = game("tag");
    good(&mut e, "press right 30 by 2\nstep 20\nexpect @blue.vel.x > 0\nexpect @red.vel.x == 0");
    let held = good(&mut e, "dump");
    good(&mut e, "step 20\nexpect @blue.vel.x == 0\npress jump by 1\nstep 5\nexpect @red.pos.y > 0.6\nexpect @blue.pos.y < 0.5");
    good(&mut e, "press jump\nstep 5\nexpect @blue.pos.y > 0.6");
    let mut f = Engine::new();
    rebuild(&mut f, &held);
    good(&mut f, "step 20\npress jump by 1\nstep 5\npress jump\nstep 5");
    assert_eq!(e.world.hash(), f.world.hash());
    err(&mut e, "press jump by 9", "bad_value");
    err(&mut e, "press jump by", "bad_syntax");
    // A camera of one's own changes nothing.
    let (hash, look) = (e.world.hash(), good(&mut e, "look 40 12"));
    good(&mut e, "follow @red 0 5 5");
    assert!(good(&mut e, "look 40 12") != look && e.world.hash() == hash);
    good(&mut e, "follow off");
    assert_eq!(good(&mut e, "look 40 12"), look);
}

#[test]
fn funcs() {
    let mut e = Engine::new();
    good(&mut e, "tags foe\nvar hp=5\nglobal n=0\nspawn a #foe");
    good(&mut e, "func heal(e, n) { if n < 0 { return 0; } e.hp = min(e.hp + n, 10); return e.hp; }");
    good(&mut e, "func twice(x) { return x * 2; }\nfunc quad(x) { let y = twice(x); return twice(y) + twice(0); }");
    good(&mut e, "func shade(a) { return blend(0xff0000, 0x00ff00, a); }\ntexture t 16 { color = shade(u); }");
    good(&mut e, "rule r on tick #foe { let k = 7; heal(self, 1); $n = quad(3) + twice(1); if heal(self, -1) == 0 { $n += k; } }");
    good(&mut e, "step 3\nexpect @a.hp == 8\nexpect $n == 21");
    // A new version reaches the rules and assets that use it.
    let old = e.run(b"asset t a.png").file;
    good(&mut e, "func twice(x) { return x * 3; }\nstep 1\nexpect $n == 37\nfunc shade(a) { return blend(0, 0xffffff, a); }");
    assert!(e.run(b"asset t a.png").file != old);
    let mut f = Engine::new();
    rebuild(&mut f, &good(&mut e, "dump"));
    good(&mut e, "step 5");
    good(&mut f, "step 5");
    assert_eq!(e.world.hash(), f.world.hash());
    err(&mut e, "func twice(x) { return quad(x); }", "budget");
    err(&mut e, "func twice(x, y) { return x; }", "bad_syntax");
    good(&mut e, "expect twice(2) == 6");
    // What is built in stays as it is.
    err(&mut e, "func min(a, b) { return a; }", "name_taken");
    err(&mut e, "func if(a) { return a; }", "name_taken");
    err(&mut e, "eval twise(2)", "bad_name");
    err(&mut e, "open x.rw", "no_host");
}

#[test]
fn custom_folder() {
    let run = |args: &[&str], script: &str| {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let mut p = Command::new(env!("CARGO_BIN_EXE_rattle-engine")).args(args).current_dir("..").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        p.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
        String::from_utf8(p.wait_with_output().unwrap().stdout).unwrap()
    };
    let play = "press right by 1\nstep 20\npress dash by 1\nstep 2\nexpect @red.vel.x > 10\n";
    assert!(run(&["--custom", "examples/Custom", "games/tag.rw"], play).ends_with("ok\n"));
    assert!(run(&["games/tag.rw"], play).contains("err expect_failed"));
    let out = run(&[], "custom examples/Custom\ncustom\nopen games/tag.rw\nexpect ease(1) == 1\nsource engine/src/vm.rt\nsource ../secret\nopen no.rw\n");
    assert!(out.starts_with("ok loaded=examples/Custom\nfile examples/Custom/kit.rw\nok folder=examples/Custom\nok loaded=games/tag.rw\nok\n"), "{out}");
    assert!(out.contains("pub struct Machine") && out.contains("err bad_file got=\"../secret\"") && out.contains("err bad_file got=\"no.rw\""));
}

#[test]
fn json() {
    use rattle_engine::json::{Json, base64, parse, quote};
    let Some(Json::Text(t)) = parse(br#" "a\"\\\n\u00e9\ud55c\ud83d\ude00" "#) else { panic!() };
    assert_eq!(t, "a\"\\\n\u{e9}\u{d55c}\u{1f600}".as_bytes());
    let mut out = Out::new();
    quote(&mut out, &t);
    let Some(Json::Text(back)) = parse(&out.b) else { panic!() };
    assert_eq!(back, t);
    let v = parse(br#"{"a":[1,-2.5e3,true,null,{}],"b":{"c":"d"}}"#).unwrap();
    assert_eq!(v.get(b"b").unwrap().text(b"c").unwrap(), b"d");
    for bad in ["", "{", "[1,]", "{\"a\"}", "nul", "\"a", "\"\\x\"", "\"\\ud800\\u0041\"", "1 2", "{a:1}", "-"] {
        assert!(parse(bad.as_bytes()).is_none(), "{bad}");
    }
    assert!(parse("[".repeat(100000).as_bytes()).is_none());
    for (plain, coded) in [("", ""), ("a", "YQ=="), ("ab", "YWI="), ("abc", "YWJj")] {
        let mut out = Out::new();
        base64(&mut out, plain.as_bytes());
        assert_eq!(out.b, coded.as_bytes());
    }
    let mut dice = Dice(9);
    let line = br#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"r\u00e9ad","arguments":{"n":[1,2]}}}"#;
    for _ in 0..50000 {
        let mut t = line.to_vec();
        for _ in 0..1 + dice.next(3) {
            let at = dice.next(t.len());
            t[at] = b"\"\\{}[]:,u0d8 \xff"[dice.next(14)];
        }
        parse(&t);
    }
}

#[test]
fn mcp() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let folder = std::env::temp_dir().join(format!("rattle-mcp-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut p = Command::new(env!("CARGO_BIN_EXE_rattle-engine")).arg("--mcp").current_dir(&folder).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let call = |id: u32, name: &str, arguments: &str| format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"{name}","arguments":{arguments}}}}}"#) + "\n";
    let mut input = String::from(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#) + "\n";
    input += "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n";
    input += &call(2, "write", r##"{"path":"games/a.rw","text":"spawn b #x shape=sphere\n"}"##);
    input += &call(3, "run", r#"{"commands":"open games/a.rw\nstate @b\nshot - 16 9"}"#);
    input += &call(4, "run", r#"{"commands":"state @b","game":"other"}"#);
    input += &call(5, "write", r#"{"path":"../a.rw","text":""}"#);
    input += &call(6, "read", r#"{"path":"AGENTS.md"}"#);
    // Nothing outside the folder is read or written.
    for (i, bad) in ["open ../x.rw", "open /etc/passwd", "custom ..", "shot ../a.png 16 9", "shot a.exe 16 9", "shot C:/a.png 16 9"].iter().enumerate() {
        input += &call(20 + i as u32, "run", &format!(r#"{{"commands":"{bad}"}}"#));
    }
    input += &call(30, "run", r#"{"commands":"shot a.png 16 9\nopen games/a.rw"}"#);
    input += "nonsense\n{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"x\"}\n";
    p.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = String::from_utf8(p.wait_with_output().unwrap().stdout).unwrap();
    assert!(folder.join("a.png").exists() && !folder.join("a.exe").exists());
    let _ = std::fs::remove_dir_all(&folder);
    let (inside, lines): (Vec<&str>, Vec<&str>) = out.lines().partition(|l| l.contains("\"id\":2") && !l.contains("\"id\":2,") || l.contains("\"id\":30"));
    assert_eq!((inside.len(), lines.len()), (7, 8), "{out}");
    assert!(inside[..6].iter().all(|l| l.contains("err bad_file") && l.contains("\"isError\":true")), "{inside:?}");
    assert!(inside[6].contains("\"isError\":false"), "{inside:?}");
    assert!(lines.iter().all(|l| rattle_engine::json::parse(l.as_bytes()).is_some()));
    assert!(lines[0].contains("\"protocolVersion\":\"2025-06-18\""));
    assert!(lines[2].contains("shape=sphere") && lines[2].contains("\"type\":\"image\"") && lines[2].contains("\"isError\":false"));
    assert!(lines[3].contains("no_entity") && lines[3].contains("\"isError\":true"), "games are apart");
    assert!(lines[4].contains("\"isError\":true") && lines[5].contains("RattleEngine"));
    assert!(lines[6].contains("-32700") && lines[7].contains("-32601"));
}

// Two processes play one game over TCP and end in the same state.
#[test]
fn a_shared_game() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let start = |args: &[&str], script: String| {
        let mut p = Command::new(env!("CARGO_BIN_EXE_rattle-engine")).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        p.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
        p
    };
    let port = 20000 + std::process::id() % 20000;
    let a = start(&["../games/tag.rw"], format!("host {port} 2\npress right 60\nstep 100\ndo @red.pos.y = 5;\neval key(new)\npress up 30\nstep 100\nstate\nstep 60\n"));
    std::thread::sleep(std::time::Duration::from_millis(400));
    let b = start(&[], format!("join 127.0.0.1:{port}\npress left 90\nstep 50\npress jump\nstep 150\nstate\nleave\nstep 1\n"));
    let text = |p: std::process::Child| String::from_utf8(p.wait_with_output().unwrap().stdout).unwrap();
    let (a, b) = (text(a), text(b));
    let state = |t: &str| t.lines().filter(|l| l.starts_with("ok tick=200 ents")).collect::<String>();
    assert!(a.contains("err in_session got=\"do\""), "{a}");
    assert!(state(&a).len() > 0 && state(&a) == state(&b), "{a}\n----\n{b}");
    assert!(a.contains("press jump player=2") && b.contains("press jump player=2"));
    assert!(a.contains("left player=2") && a.contains("ok tick=260"), "the host goes on alone: {a}");
}

// Nothing that a stranger sends may panic, and what is written is read back.
#[test]
fn messages() {
    use rattle_engine::net::{self, Message};
    let moves = vec![net::pressed(3, b"right", 7), net::released(1, b"a"), net::left(2)];
    let line = net::write(b'b', 42, &moves);
    assert_eq!(line, b"b 42 3+right:7 1-a 2!\n");
    let Message::Bundle(42, back) = net::read(&line[..line.len() - 1]) else { panic!() };
    assert_eq!(net::write(b'b', 42, &back), line);
    for bad in ["", "i", "i x", "i 1 2+a", "i 1 +", "i 1 !", "b 1 +a", "b 1 0+a", "b 1 9+a", "b 1 1!x", "b 1 1+a:", "i 1  +a", "h 1 12", "z 1", "i 1 +a;"] {
        let is_bad = matches!(net::read(bad.as_bytes()), Message::Bad);
        assert!(is_bad || bad == "b 1 1+a:", "{bad}");
    }
    let mut rng = Dice(5);
    let mut w = rattle_engine::world::World::new();
    for _ in 0..50000 {
        let mut t = line[..line.len() - 1].to_vec();
        for _ in 0..1 + rng.next(4) {
            let at = rng.next(t.len());
            t[at] = b" ib+-!:0129azAZ_\xff\n"[rng.next(18)];
        }
        if let Message::Bundle(_, m) | Message::Moves(_, m) = net::read(&t) {
            net::apply(&mut w, &m);
        }
    }
    assert!(w.keys.len() <= 256);
}

// Random edits of real commands. Nothing may panic, and errors may not change state.
#[test]
fn fuzz() {
    let mut lines: Vec<String> = Vec::new();
    for g in ["courtyard", "platformer", "workshop", "tag", "lantern"] {
        let text = std::fs::read_to_string(format!("../games/{g}.rw")).unwrap();
        let mut held = String::new();
        for l in text.lines() {
            held += l;
            held.push('\n');
            if depth(held.as_bytes()) <= 0 {
                lines.push(std::mem::take(&mut held));
            }
        }
    }
    for l in ["step 20", "do @player.vel = 1000, -1000, 1000;", "do spawn(spark, 16000, -16000, 0);", "state", "diff", "look 20 9", "map xz 0 0 9 9 1", "press jump 2",
        "shot a.png 16 9", "dump", "check", "help rule", "effect puff 1 30 { x = r1 / p; size = p; soft = r2; }", "raw spawn fz fx=puff fxshown=puff fxage=99999999 burst=0 id=960", "do @player.fx = puff; @player.burst = 1;", "asset puff a.png", "ray 0 9 0 0 -1 0", "eval 1073741824 * 1073741824 * -9, sqrt(1073741823), 1/0.00002", "world fov=5 ortho=4000", "raw tick 5", "raw spawn q id=900 mesh=9 shape=mesh", "raw next 1000", "raw contact 1 9", "raw due 9 respawn 77", "do @player.mesh = 4; @player.shape = mesh;", "get @player", "asset", "asset brick", "asset hero a.png", "asset walk", "do @guide.anim = wave; @guide.pace = -3;", "raw spawn z shape=model model=hero shown=walk back=wave mix=0.5 id=950", "get @player", "events 5", "rules"] {
        lines.push(l.to_string());
    }
    let words: Vec<&str> = "0 1 -1 0.5 16000 -16000 1073741823 0.00001 99999999999 ( ) { } , ; = . * / % && @player @1 #hero #new $score self other box sphere mesh dynamic kinematic pos vel size mass bounce parent=@player ttl=1 shape=mesh rand( destroy( spawn( hero hat while if".split(' ').collect();
    let mut dice = Dice(7);
    let mut e = Engine::new();
    let mut failed = 0;
    for round in 0..60000 {
        if round % 400 == 0 {
            e = game(["courtyard", "platformer", "workshop"][round / 400 % 3]);
        }
        let mut line = lines[dice.next(lines.len())].clone().into_bytes();
        for _ in 0..dice.next(4) {
            let at = dice.next(line.len() + 1);
            match dice.next(4) {
                0 if at < line.len() => {
                    line.remove(at);
                }
                1 => {
                    let w = words[dice.next(words.len())].as_bytes();
                    line.splice(at..at, w.iter().copied());
                }
                2 if at < line.len() => line[at] = 32 + dice.next(95) as u8,
                _ => {
                    let end = (at + dice.next(9)).min(line.len());
                    line.drain(at..end);
                }
            }
        }
        // A long run is legal but slow.
        if line.starts_with(b"step") {
            line = format!("step {}", dice.next(12)).into_bytes();
        }
        let before = (e.world.hash(), e.world.tags.len());
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| e.run(&line)));
        let r = r.unwrap_or_else(|_| panic!("round {round}: {}", String::from_utf8_lossy(&line)));
        if !r.ok {
            failed += 1;
            assert!((e.world.hash(), e.world.tags.len()) == before, "{}", String::from_utf8_lossy(&line));
        }
    }
    assert!(failed > 10000 && failed < 50000, "{failed}");
}

// The color of the pixel in the middle.
fn middle(e: &Engine) -> [i64; 3] {
    use rattle_engine::render;
    let rgb = render::rows(&e.world, &e.bank, &render::scene(&e.world, &e.bank, 33, 33), 0, 33);
    let at = (16 * 33 + 16) * 3;
    [rgb[at] as i64, rgb[at + 1] as i64, rgb[at + 2] as i64]
}

#[test]
fn light() {
    let mut e = Engine::new();
    good(&mut e, "world cam=0,0,5 look=0,0,0 sun=0,0,1 ambient=0 shadows=0 sky=0x000000 indirect=0\nspawn a size=2,2,2 color=0xffffff rough=1");
    let day = middle(&e);
    good(&mut e, "world sun=0,0,-1");
    let night = middle(&e);
    assert!(day[0] > 180 && night[0] < 30, "{day:?} {night:?}");
    // A red lamp before it, which doesn't reach the wall behind the camera or a thing too far away.
    good(&mut e, "spawn lamp shape=sphere size=0.1,0.1,0.1 pos=0.5,0.5,2.5 color=0xff0000 light=4");
    let red = middle(&e);
    assert!(red[0] > night[0] + 60 && red[1] < night[1] + 5, "{red:?}");
    // What stands between them throws a shadow, unless it glows, belongs to the lamp, stands behind it or shadows are off.
    good(&mut e, "world shadows=1\nspawn b size=0.4,0.4,0.2 pos=0.3,0.3,1.8");
    assert_eq!(middle(&e), night);
    for (away, back) in [("@b.glow = 1", "@b.glow = 0"), ("@b.pos = 0.6, 0.6, 2.8", "@b.pos = 0.3, 0.3, 1.8"), ("@b.visible = 0", "@b.visible = 1")] {
        good(&mut e, &format!("do {away};"));
        assert_eq!(middle(&e), red, "{away}");
        good(&mut e, &format!("do {back};"));
        assert_eq!(middle(&e), night, "{back}");
    }
    good(&mut e, "world shadows=0");
    assert_eq!(middle(&e), red);
    good(&mut e, "do destroy(@b); @lamp.light = 1;");
    assert_eq!(middle(&e), night);
    // Fog turns what is far into the horizon's color.
    good(&mut e, "world horizon=0x0000ff fog=2");
    let near = middle(&e);
    good(&mut e, "world fog=0.5");
    let far = middle(&e);
    assert!(near[2] > 100 && far[2] > 240 && far[0] < 20, "{near:?} {far:?}");
    // A metal shows its own color only in what it reflects, and a night has nothing to reflect.
    good(&mut e, "world horizon=0x000000 fog=0 ambient=0.5\ndo @a.metal = 1; @a.rough = 0;");
    assert!(middle(&e)[0] < 10);
    let dump = good(&mut e, "dump");
    let mut twin = Engine::new();
    rebuild(&mut twin, &dump);
    assert_eq!(twin.world.hash(), e.world.hash());
    assert_eq!(middle(&twin), middle(&e));
    err(&mut e, "world fog=-1", "bad_value");
    err(&mut e, "spawn b rough=2", "bad_value");
}

// Every side of a mesh is there, from every direction, also in shadow and as a shadow.
#[test]
fn meshes_are_drawn() {
    let mut e = Engine::new();
    good(&mut e, "world shadows=0\nmesh gem v 0 0.5 0 0.5 0 0 0 0 0.5 -0.5 0 0 0 0 -0.5 0 -0.5 0 f 0 2 1 0 3 2 0 4 3 0 1 4 5 1 2 5 2 3 5 3 4 5 4 1");
    let sky = middle(&e);
    good(&mut e, "spawn a shape=mesh mesh=gem size=2,2,2 color=0xff0000");
    for (x, y, z) in [(4, 1, 1), (-4, 1, 1), (1, 1, 4), (1, 1, -4), (1, -4, 1), (1, 4, 1)] {
        good(&mut e, &format!("world cam={x},{y},{z} look=0,0,0"));
        let p = middle(&e);
        assert!(p != sky && p[0] > p[1] + 20, "{x} {y} {z}: {p:?}");
    }
    good(&mut e, "world cam=0,0.2,6 look=0,1.5,0");
    assert!(middle(&e)[0] < 200, "the ray passes above");
}

// A cube of triangles looks just like a box, from every side. Bounced light is off: it knows what is inside a box, not a mesh.
#[test]
fn meshes() {
    let mut e = Engine::new();
    good(&mut e, "mesh cube v -0.5 -0.5 -0.5 0.5 -0.5 -0.5 0.5 -0.5 0.5 -0.5 -0.5 0.5 -0.5 0.5 -0.5 0.5 0.5 -0.5 0.5 0.5 0.5 -0.5 0.5 0.5 f 0 1 2 0 2 3 4 7 6 4 6 5 3 2 6 3 6 7 1 0 4 1 4 5 2 1 5 2 5 6 0 3 7 0 7 4");
    good(&mut e, "spawn it size=3,2,4 color=0xc04040\nworld look=0,0,0 indirect=0");
    for cam in ["0,0,9", "0,0,-9", "9,0,0", "-9,0,0", "5,6,7", "-7,5,-6", "4,-7,5", "-5,-6,-6"] {
        good(&mut e, &format!("world cam={cam}\ndo @it.shape = box;"));
        let solid = e.run(b"shot a.png 61 41").file;
        good(&mut e, "do @it.shape = mesh; @it.mesh = cube;");
        assert!(solid == e.run(b"shot a.png 61 41").file, "from {cam}");
    }
}

// Sorting the items by tiles of the picture and by the sun's view only saves time.
#[test]
fn sorted_pictures_show_the_same() {
    use rattle_engine::render;
    let mut dice = Dice(77);
    let mut n = |from: i64, to: i64| (from * 100 + dice.next(((to - from) * 100) as usize) as i64) as f64 / 100.0;
    let mut hits = 0;
    for round in 0..160 {
        let mut e = Engine::new();
        good(&mut e, "model man { body size=0.5,0.9,0.3 at=0,0.1,0; arm of body size=0.14,0.8,0.14 at=0.4,0.2,0; }");
        good(&mut e, "texture net 16 { color = 0xffffff; a = u < 0.5; }");
        good(&mut e, "mesh gem v 0 0.5 0 0.5 0 0 0 0 0.5 -0.5 0 0 0 0 -0.5 0 -0.5 0 f 0 2 1 0 3 2 0 4 3 0 1 4 5 1 2 5 2 3 5 3 4 5 4 1");
        // Every fourth round is about huge and thin things, every fifth about a camera in the middle of them.
        let big = if round % 4 == 0 { 60 } else { 4 };
        let space = if round % 5 == 0 { 2 } else { 12 };
        for i in 0..1 + round % 30 {
            let shape = ["shape=box", "shape=sphere", "shape=box tex=net", "shape=model model=man", "shape=box glow=1", "shape=mesh mesh=gem", "shape=sphere light=6 metal=1", "metal=1 rough=0", "shape=sphere rough=0.3"][n(0, 9) as usize];
            let turn = if i % 2 == 0 { format!("yaw={} pitch={} roll={}", n(-180, 180), n(-90, 90), n(-180, 180)) } else { String::new() };
            good(&mut e, &format!("spawn {shape} {turn} size={},{},{} pos={},{},{} color=0x{:06x}", n(0, big) + 0.02, n(0, 4) + 0.02, n(0, big) + 0.02, n(-space, space), n(-space, space), n(-space, space), i * 7919 + 0x404040));
        }
        good(&mut e, "spawn floor size=200,1,200 pos=0,-13,0");
        good(&mut e, &format!("world cam={},{},{} look={},{},{} fov={} sun={},{},{}", n(-14, 14), n(-12, 14), n(-14, 14), n(-5, 5), n(-5, 5), n(-5, 5), n(20, 130), n(-3, 3), n(0, 3) + 0.01, n(-3, 3)));
        // Nearly straight down, and a target right before the eye: short vectors, which are hard to bring to length 1.
        if round % 7 == 0 {
            good(&mut e, &format!("world cam=0,8,0 look={},0,{}", n(0, 1) / 20.0, n(0, 1) / 20.0));
        }
        if round % 11 == 0 {
            good(&mut e, "world cam=3,2,3 look=2.99,2,3.02");
        }
        if round % 3 == 0 {
            good(&mut e, &format!("world ortho={}", n(2, 40)));
        }
        let (wide, high) = (50 + round as i64 % 17, 30 + round as i64 % 9);
        let fast = render::rows(&e.world, &e.bank, &render::scene(&e.world, &e.bank, wide, high), 0, high);
        let all = render::sorted(&e.world, &e.bank, wide, high, false);
        assert!(fast == render::rows(&e.world, &e.bank, &all, 0, high), "round {round}");
        assert!(render::picture(&e.world, &e.bank, wide, high) == render::smooth(&e.world, &e.bank, &all, &fast), "round {round}");
        // A guess, right or wrong, doesn't change what a ray meets.
        let all = render::items(&e.world, &e.bank);
        let every = render::every(&all);
        let c = render::camera(&e.world, 65536);
        for i in 0..200 {
            let (o, d) = render::ray(&c, i % 20, i / 20, 20, 10);
            let a = render::trace(&e.world, &e.bank, &all, &every, 0, o, d);
            let b = render::trace(&e.world, &e.bank, &all, &every, n(0, all.len() as i64 + 1) as usize, o, d);
            assert_eq!((a.item, a.t, a.n), (b.item, b.t, b.n), "round {round}");
            hits += (a.item != 0) as usize;
        }
    }
    assert!(hits > 8000, "{hits}");
}

#[test]
fn mirrors_show_what_is_around() {
    let mut e = Engine::new();
    good(&mut e, "world shadows=0 cam=0,0,5 look=0,0,0 sky=0x000000\nspawn m size=4,4,0.2 color=0xffffff metal=1 rough=0");
    let bare = middle(&e);
    assert!(bare.iter().all(|c| *c < 60), "{bare:?}");
    // Behind the camera, so only the mirror can show it.
    for thing in ["shape=box size=3,3,1 glow=1", "shape=sphere size=3,3,3", "shape=mesh size=3,3,3", "tex=red color=0xffffff size=3,3,1"] {
        good(&mut e, &format!("texture red 16 {{ color = 0xff0000; }}\nspawn b {thing} pos=0,0,9 {}", if thing.contains("tex") { "" } else { "color=0xff0000" }));
        let red = middle(&e);
        assert!(red[0] > 70 && red[1] < 30, "{thing}: {red:?}");
        good(&mut e, "do @m.rough = 0.7;");
        let dull = middle(&e);
        assert!(dull[0].abs_diff(dull[1]) < 10, "{dull:?}");
        good(&mut e, "do @m.rough = 0; destroy(@b);\nstep 1");
        assert_eq!(middle(&e), bare);
    }
    // The nearer of two hides the other.
    good(&mut e, "spawn c glow=1 pos=0,0,7 color=0x00ff00\nspawn d glow=1 pos=0,0,9 size=3,3,1 color=0xff0000");
    let p = middle(&e);
    assert!(p[1] > 200 && p[0] < 60, "{p:?}");
}

#[test]
fn light_bounces() {
    use rattle_engine::render;
    // Into a hall that is open to one side, the sun shines on a wall beside the floor that the camera looks at.
    let hall = "world cam=0,3,0.5 look=0,0,0 sun=1,0.6,0 sky=0x808080\nspawn floor size=8,0.4,8 pos=0,-0.2,0 color=0xffffff\nspawn roof size=8,0.4,8 pos=0,5,0 color=0xffffff\nspawn far size=0.4,5,8 pos=-2.5,2.4,0 color=0xff0000\nspawn shade size=0.4,2.6,8 pos=2.5,1.2,0 color=0x202020";
    let mut e = Engine::new();
    good(&mut e, hall);
    let red = middle(&e);
    assert!(red[1].abs_diff(red[2]) < 5, "{red:?}");
    good(&mut e, "world indirect=0");
    let plain = middle(&e);
    assert!(red[0] - red[1] > plain[0].saturating_sub(plain[1]) + 4, "{red:?} {plain:?}");
    // Little of the light from everywhere gets into a closed box, unless something shines in it.
    let mut e = Engine::new();
    good(&mut e, "world cam=0,0,0 look=0,0,-1");
    for (i, at) in ["3,0,0", "-3,0,0", "0,3,0", "0,-3,0", "0,0,3", "0,0,-3"].iter().enumerate() {
        good(&mut e, &format!("spawn w{i} color=0xffffff pos={at} size={}", ["1,7,7", "1,7,7", "7,1,7", "7,1,7", "7,7,1", "7,7,1"][i]));
    }
    let dark = middle(&e);
    good(&mut e, "world indirect=0");
    let plain = middle(&e);
    assert!(dark[0] + 15 < plain[0], "{dark:?} {plain:?}");
    good(&mut e, "world indirect=1 ambient=0\nspawn sign glow=1 color=0x00ff00 pos=0,2.3,0 size=2,0.2,2");
    let green = middle(&e);
    assert!(green[1] > 40 && green[0] < 10, "{green:?}");
    // In a film the light comes to be the same after a while.
    let first = render::scene(&e.world, &e.bank, 32, 18).probes.unwrap();
    good(&mut e, "do @sign.color = 0xff0000;");
    let now = render::scene(&e.world, &e.bank, 32, 18).probes.unwrap();
    let mut film = Some(first);
    for _ in 0..200 {
        film = render::next_scene(&e.world, &e.bank, 32, 18, &film).probes;
    }
    for (a, b) in film.unwrap().all.iter().flatten().flatten().zip(now.all.iter().flatten().flatten()) {
        assert!((a - b).abs() < 3, "{a} {b}");
    }
}

#[test]
fn effects() {
    let mut e = Engine::new();
    let fire = "effect fire 1 20 { y = p * 2; size = 0.4 * (1 - p); color = 0xff0000; glow = 1; }";
    assert_eq!(good(&mut e, fire), "ok warnings=0\n");
    for (text, code) in [
        ("effect f 1 0 { }", "bad_value"), ("effect f 1 201 { }", "bad_value"), ("effect f 0 9 { }", "bad_value"), ("effect f 1 9 { vel = 1; }", "bad_name"),
        ("effect f 1 9 { size = 1 / p; }", "div_zero"), ("effect f 1 9 { let i2 = 0; while i2 < 900 { i2 += 1; } }", "budget"), ("spawn q tex=fire", "bad_value"),
    ] {
        err(&mut e, text, code);
    }
    assert!(good(&mut e, "effect f 1 9 { size = 0; }").contains("warn no particle"));
    assert!(good(&mut e, "effect f 1 9 { size = 1; }").contains("vanish at once"));
    assert_eq!(good(&mut e, "effect f 1 9 { size = 1; soft = 1 - p; }"), "ok warnings=0\n");
    let told = good(&mut e, "asset fire");
    assert!(told.contains("particles=20") && told.contains("largest=0.4"), "{told}");
    assert!(e.run(b"asset fire a.png").file.starts_with(b"\x89PNG"));

    let count = |e: &Engine| {
        let (solid, soft) = rattle_engine::render::things(&e.world, &e.bank);
        (solid.len(), soft.len())
    };
    // One that was there from the start burns in full. One that starts later grows.
    good(&mut e, "spawn a shape=none fx=fire");
    assert_eq!(count(&e), (20, 0));
    good(&mut e, "step 100\nspawn b shape=none fx=fire\nstep 30");
    let (n, _) = count(&e);
    assert!((29..=32).contains(&n), "{n}");
    good(&mut e, "do destroy(@b); @a.fx = f;\nstep 60");
    assert!((8..=9).contains(&count(&e).1));
    // A burst is over after a life, and starts again on demand.
    good(&mut e, "do @a.fx = fire; @a.burst = 1;\nstep 30");
    assert_eq!(count(&e), (20, 0));
    good(&mut e, "step 40");
    assert_eq!(count(&e), (0, 0));
    good(&mut e, "do @a.fxage = 0;\nstep 1");
    assert_eq!(count(&e), (20, 0));
    good(&mut e, "do @a.visible = 0;");
    assert_eq!(count(&e), (0, 0));
    // What is written out comes back the same, at the same moment.
    good(&mut e, "do @a.visible = 1; @a.fx = f; @a.fxage = 7;\nstep 3");
    let dump = good(&mut e, "dump");
    let mut back = Engine::new();
    let text: String = dump.lines().filter(|l| !l.starts_with("ok")).map(|l| format!("{l}\n")).collect();
    good(&mut back, &text);
    assert_eq!(good(&mut back, "dump"), dump);
    assert_eq!(e.run(b"shot a.png 64 36").file, back.run(b"shot a.png 64 36").file);
}

#[test]
fn soft_particles_hide_a_part() {
    let mut e = Engine::new();
    good(&mut e, "world shadows=0 cam=0,0,6 look=0,0,0\neffect mist 1 1 { size = 2; color = 0xffffff; soft = 0.5; glow = 1; }\nspawn wall pos=0,0,-3 size=20,20,1 color=0x000000");
    let bare = middle(&e);
    good(&mut e, "spawn m shape=none fx=mist");
    let half = middle(&e);
    assert!(bare[0] < 40 && (150..220).contains(&half[0]), "{bare:?} {half:?}");
    // Nothing of it before a thing that is nearer, and nothing when it is behind the camera or around it.
    good(&mut e, "do @wall.pos = 0, 0, 3;");
    assert!(middle(&e)[0] < 40);
    good(&mut e, "do @wall.pos = 0, 0, -3; @m.pos = 0, 0, 9;");
    assert_eq!(middle(&e), bare);
    good(&mut e, "do @m.pos = 0, 0, 6;");
    assert_eq!(middle(&e), bare);
}
