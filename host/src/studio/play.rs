// The running game. One thread ticks, draws and mixes sound; windows only send it `Input` and show its last frame.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rattle_engine::engine::{Engine, aim};
use rattle_engine::fixed::ONE;
use rattle_engine::schema::{PLAYER, RATE};
use rattle_engine::{render, sound};

use crate::mcp::Server;
use crate::pack::Packed;
use crate::session::App;

pub enum Input {
    Open(String),
    Packed(Packed),
    Key(&'static str, bool), // a physical key
    Command(String),
    Run(bool),
    Step,
    Restart,
    Debug(bool),
    Quit,
}

#[derive(Default, Clone)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub bgr: Vec<u8>, // rows padded to 4 bytes, from the top
}

#[derive(Default, Clone)]
pub struct Status {
    pub game: String,
    pub running: bool,
    pub over: bool,
    pub tick: i64,
    pub fps: i64,
    pub draw_ms: i64,
    pub entities: usize,
    pub globals: String,
    pub keys: String, // which physical key does what
    pub ai: bool,
}

pub struct Shared {
    pub server: Mutex<Server>, // games[0] is the one on screen
    pub inputs: Mutex<VecDeque<Input>>,
    pub frame: Mutex<Frame>,
    pub status: Mutex<Status>,
    pub log: Mutex<String>, // new lines for the window to take
    pub audio: Mutex<VecDeque<Vec<i16>>>, // a tick of left, right each
    pub size: Mutex<(usize, usize)>, // of the view on screen
    pub quit: AtomicBool,
    pub ai_until: AtomicI64, // ms since `start`; until then the game waits, since the AI is working in it
    pub start: Instant,
}

// A poisoned lock means that another thread panicked. Its data is still worth showing.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    pub fn new(app: App) -> Arc<Shared> {
        Arc::new(Shared {
            server: Mutex::new(Server::new(app)),
            inputs: Mutex::default(),
            frame: Mutex::default(),
            status: Mutex::default(),
            log: Mutex::default(),
            audio: Mutex::default(),
            size: Mutex::new((960, 540)),
            quit: AtomicBool::new(false),
            ai_until: AtomicI64::new(-1),
            start: Instant::now(),
        })
    }

    pub fn send(&self, input: Input) {
        lock(&self.inputs).push_back(input);
    }

    pub fn say(&self, text: &str) {
        if !text.is_empty() {
            let mut log = lock(&self.log);
            log.push_str(text);
            if !text.ends_with('\n') {
                log.push('\n');
            }
        }
    }

    pub fn now(&self) -> i64 {
        self.start.elapsed().as_millis() as i64
    }
}

// Which physical keys stand for a key of the game. Names that say it are taken at their word; the rest get digits.
pub fn keymap(names: &[String]) -> Vec<(&'static str, String)> {
    const KNOWN: [(&str, &[&str]); 12] = [
        ("left", &["left", "a"]), ("right", &["right", "d"]), ("up", &["up", "w"]), ("down", &["down", "s"]),
        ("forward", &["up", "w"]), ("back", &["down", "s"]), ("jump", &["space"]), ("fire", &["ctrl", "f"]), ("shoot", &["ctrl", "f"]),
        ("dash", &["shift"]), ("run", &["shift"]), ("use", &["e"]),
    ];
    const DIGITS: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];
    let mut out: Vec<(&'static str, String)> = Vec::new();
    let mut digit = 0;
    for name in names {
        if let Some((_, keys)) = KNOWN.iter().find(|k| k.0 == name) {
            out.extend(keys.iter().map(|k| (*k, name.clone())));
        } else if let Some(key) = KEYS.iter().find(|k| **k == name) {
            out.push((key, name.clone()));
        } else if digit < DIGITS.len() {
            out.push((DIGITS[digit], name.clone()));
            digit += 1;
        }
    }
    out
}

// In a game for several players at one keyboard, the first has the arrows and the second has the letters.
pub fn share(map: Vec<(&'static str, String)>) -> Vec<(&'static str, String, i64)> {
    let mut out: Vec<_> = map.into_iter().map(|(key, name)| (key, name, if ["w", "a", "s", "d", "f"].contains(&key) { 2 } else { 1 })).collect();
    if let Some(jump) = out.iter().find(|k| k.0 == "space").map(|k| k.1.clone()) {
        out.push(("q", jump, 2));
    }
    out
}

pub const KEYS: [&str; 44] = [
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z", "0", "1",
    "2", "3", "4", "5", "6", "7", "8", "9", "left", "right", "up", "down", "space", "shift", "ctrl", "enter",
];

// Draws with all cores.
pub fn draw(e: &mut Engine, width: usize, height: usize) -> Frame {
    let eye = e.eye;
    let old = aim(&mut e.world, &eye);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(height);
    let (world, bank) = (&e.world, &e.bank);
    // More strips than threads, since some rows are harder than others.
    let strips = threads * 4;
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done: Mutex<Vec<(usize, Vec<u8>)>> = Mutex::default();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= strips {
                        return;
                    }
                    let (from, to) = (k * height / strips, (k + 1) * height / strips);
                    let rgb = render::rows(world, bank, width as i64, height as i64, from as i64, to as i64);
                    lock(&done).push((from, rgb));
                }
            });
        }
    });
    e.world.settings = old;
    let stride = (width * 3 + 3) & !3;
    let mut bgr = vec![0; stride * height];
    for (from, rgb) in done.into_inner().unwrap_or_else(|e| e.into_inner()) {
        for (i, p) in rgb.chunks_exact(3).enumerate() {
            let at = (from + i / width) * stride + i % width * 3;
            bgr[at..at + 3].copy_from_slice(&[p[2], p[1], p[0]]);
        }
    }
    Frame { width, height, bgr }
}

fn show(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn number(v: i64) -> String {
    let mut out = rattle_engine::text::Out::new();
    out.num(v);
    show(&out.b)
}

struct Game {
    shared: Arc<Shared>,
    running: bool,
    debug: bool,
    packed: Option<Packed>,
    held: Vec<&'static str>,
    map: Vec<(&'static str, String, i64)>, // key, name in the game, player or 0
    due: Instant, // when the next tick should run
    lines: usize, // of picture
    sounded: i64, // the last tick whose sound was mixed
}

pub fn run(shared: Arc<Shared>, notify: impl Fn()) {
    let mut g = Game { shared, running: false, debug: true, packed: None, held: Vec::new(), map: Vec::new(), due: Instant::now(), lines: 180, sounded: 0 };
    let (mut frames, mut second, mut fps) = (0, Instant::now(), 0);
    let mut drawn = (u64::MAX, (0, 0), false);
    while !g.shared.quit.load(Ordering::Relaxed) {
        let inputs: Vec<Input> = lock(&g.shared.inputs).drain(..).collect();
        let shared = g.shared.clone();
        let mut server = lock(&shared.server);
        let app = &mut server.games[0].app;
        for input in inputs {
            g.input(app, input);
        }
        let ai = shared.now() < shared.ai_until.load(Ordering::Relaxed);
        g.tick(app, ai);
        // Draw when something may have changed.
        let size = *lock(&shared.size);
        let state = (app.engine.world.hash() ^ app.engine.world.tick as u64, size, g.running);
        let mut draw_ms = None;
        if state != drawn && size.0 > 0 && size.1 > 0 {
            drawn = state;
            let t = Instant::now();
            // A picture that stands still may take longer.
            let height = if g.running && !ai { g.lines } else { 540 }.min(size.1).max(1);
            let frame = draw(&mut app.engine, (height * size.0 / size.1).max(1), height);
            let ms = t.elapsed().as_millis() as i64;
            *lock(&shared.frame) = frame;
            draw_ms = Some(ms);
            frames += 1;
            // As sharp as this computer can draw in time.
            if !g.running || ai {
                // This one says nothing about the pictures of a running game.
            } else if ms > 24 && g.lines > 120 {
                g.lines -= g.lines / 8;
            } else if ms < 10 && g.lines < 720 {
                g.lines += g.lines / 8;
            }
        }
        if second.elapsed() >= Duration::from_secs(1) {
            fps = frames;
            frames = 0;
            second = Instant::now();
        }
        g.status(app, fps, draw_ms, ai);
        drop(server);
        notify();
        let rest = if g.running { g.due.saturating_duration_since(Instant::now()) } else { Duration::from_millis(30) };
        std::thread::sleep(rest.clamp(Duration::from_millis(1), Duration::from_millis(30)));
    }
}

impl Game {
    // Runs a command as if typed, and shows its reply without the bare `ok`.
    fn command(&mut self, app: &mut App, text: &str) -> bool {
        let r = app.perform(text.as_bytes());
        let reply = show(&r.text);
        if reply != "ok\n" {
            self.shared.say(&reply);
        }
        r.ok
    }

    fn input(&mut self, app: &mut App, input: Input) {
        match input {
            Input::Open(path) => {
                self.packed = None;
                self.shared.say(&format!("> open {path}"));
                let ok = self.command(app, &format!("open {path}"));
                self.opened(app, ok);
            }
            Input::Packed(p) => {
                self.debug = false;
                self.packed = Some(p);
                self.unpack(app);
            }
            Input::Key(key, down) => {
                if down == self.held.contains(&key) {
                    return;
                }
                if down { self.held.push(key) } else { self.held.retain(|k| *k != key) }
                self.remap(app);
                for (physical, name, player) in self.map.clone() {
                    if physical == key {
                        let by = if player > 0 { format!(" by {player}") } else { String::new() };
                        app.run(format!("{} {name}{by}", if down { "press" } else { "release" }).as_bytes());
                    }
                }
            }
            Input::Command(text) => {
                self.shared.say(&format!("> {text}"));
                self.command(app, &text);
            }
            Input::Run(on) => {
                self.running = on;
                self.due = Instant::now();
            }
            Input::Step => {
                self.running = false;
                self.one(app);
            }
            Input::Restart => {
                if self.packed.is_some() {
                    self.unpack(app);
                } else if !app.game.is_empty() {
                    let path = app.game.clone();
                    let ok = self.command(app, &format!("open {path}"));
                    self.opened(app, ok);
                }
            }
            Input::Debug(on) => self.debug = on,
            Input::Quit => self.shared.quit.store(true, Ordering::Relaxed),
        }
    }

    fn unpack(&mut self, app: &mut App) {
        app.engine = Engine::new();
        let mut out = Vec::new();
        if let Some(p) = &self.packed {
            for (path, bytes) in &p.files {
                app.load_text(bytes, path, &mut out);
            }
        }
        self.opened(app, true);
    }

    fn opened(&mut self, app: &mut App, ok: bool) {
        if self.debug {
            self.command(app, "check");
        }
        self.held.clear();
        self.map.clear();
        self.running = ok || !self.debug;
        self.due = Instant::now();
        self.sounded = 0;
        lock(&self.shared.audio).clear();
    }

    fn remap(&mut self, app: &App) {
        // `raw next` and the like need no keys; only names that rules have used are here.
        let names: Vec<String> = app.engine.world.keys.iter().map(|k| show(&k.name)).collect();
        let map = keymap(&names);
        // In a shared game each window plays one of them.
        let several = !app.shares() && app.engine.world.ents.iter().any(|e| e.p[PLAYER] > 0);
        self.map = if several { share(map) } else { map.into_iter().map(|(key, name)| (key, name, 0)).collect() };
    }

    // Runs the ticks that are due.
    fn tick(&mut self, app: &mut App, ai: bool) {
        if !self.running || ai || app.engine.world.over {
            self.due = Instant::now();
            return;
        }
        let rate = (app.engine.world.settings[RATE] / ONE).max(1) as u32;
        let mut ran = 0;
        while self.running && self.due <= Instant::now() && !app.engine.world.over {
            self.one(app);
            self.due += Duration::from_secs(1) / rate;
            ran += 1;
            if ran == 6 {
                // Too slow for real time. Go on from here rather than run after it.
                self.due = Instant::now();
                break;
            }
        }
    }

    fn one(&mut self, app: &mut App) {
        let r = app.run(b"step 1");
        let text = show(&r.text);
        if text.contains("err waiting") {
            return; // for the others in a shared game
        }
        // All but the reply itself.
        let news: String = text.lines().filter(|l| !l.starts_with("ok ")).map(|l| format!("{l}\n")).collect();
        self.shared.say(&news);
        let fault = text.lines().any(|l| l.starts_with("ev ") && l.contains(" fault "));
        if self.debug && (fault || !r.ok) {
            self.running = false;
            self.shared.say("오류가 나서 멈췄습니다. 쉬핑 모드에서는 멈추지 않고 계속합니다.");
        }
        self.mix(app);
    }

    // The sound of the tick that has just run.
    fn mix(&mut self, app: &App) {
        let w = &app.engine.world;
        if w.tick == self.sounded {
            return;
        }
        self.sounded = w.tick;
        let rate = (w.settings[RATE] / ONE).max(1);
        let from = w.tick * sound::PER_SECOND / rate;
        let n = (w.tick + 1) * sound::PER_SECOND / rate - from;
        let mut both = vec![0i64; n as usize * 2];
        sound::mix(w, &app.engine.bank.sounds, from, n, &mut both);
        let mut audio = lock(&self.shared.audio);
        audio.push_back(both.iter().map(|v| (*v).clamp(-32767, 32767) as i16).collect());
        // A quarter of a second at most, or sound would fall behind the picture.
        while audio.len() as i64 > rate / 4 {
            audio.pop_front();
        }
    }

    fn status(&mut self, app: &App, fps: i64, draw_ms: Option<i64>, ai: bool) {
        self.remap(app);
        let w = &app.engine.world;
        let mut s = lock(&self.shared.status);
        s.game = match &self.packed {
            Some(p) => p.name.clone(),
            None => app.game.clone(),
        };
        s.running = self.running;
        s.over = w.over;
        s.tick = w.tick;
        s.fps = fps;
        s.draw_ms = draw_ms.unwrap_or(s.draw_ms);
        s.entities = w.ents.len();
        s.globals = w.globals.iter().map(|g| format!("{}={}  ", show(&g.name), number(g.value))).collect();
        s.keys = self.map.iter().map(|(key, name, by)| if *by > 0 { format!("{key}={name}({by}P)  ") } else { format!("{key}={name}  ") }).collect();
        s.ai = ai;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(what: &str, mut f: impl FnMut() -> bool) {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn plays_a_game() {
        let shared = Shared::new(App::new());
        let copy = shared.clone();
        let thread = std::thread::spawn(move || run(copy, || {}));
        shared.send(Input::Open("../games/tag.rw".into()));
        wait("it runs", || lock(&shared.status).tick > 20);
        let keys = lock(&shared.status).keys.clone();
        assert!(keys.contains("space=jump(1P)") && keys.contains("d=right(2P)"), "{keys}");
        shared.send(Input::Key("right", true));
        shared.send(Input::Key("space", true));
        wait("red moves", || show(&lock(&shared.server).games[0].app.run(b"eval @red.vel.x > 0 && @red.pos.y > 0.6 && @blue.vel.x == 0").text) == "ok 1\n");
        shared.send(Input::Key("right", false));
        assert!(lock(&shared.audio).iter().all(|a| a.len() == 735 || a.len() == 734 || a.len() == 736));
        let frame = lock(&shared.frame).clone();
        assert!(frame.width > 0 && frame.bgr.len() == ((frame.width * 3 + 3) & !3) * frame.height);
        // A rule that fails stops the game in debug, and not in shipping.
        shared.send(Input::Command("rule bad on tick { $calm = 1 / 0; }".into()));
        wait("it stops", || !lock(&shared.status).running);
        assert!(lock(&shared.log).contains("fault"));
        shared.send(Input::Debug(false));
        shared.send(Input::Run(true));
        let tick = lock(&shared.status).tick;
        wait("it goes on", || lock(&shared.status).tick > tick + 5);
        // While the AI works, the game waits.
        shared.ai_until.store(i64::MAX, Ordering::Relaxed);
        wait("it waits", || lock(&shared.status).ai);
        let tick = lock(&shared.status).tick;
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(lock(&shared.status).tick, tick);
        shared.send(Input::Quit);
        thread.join().unwrap();
    }

    #[test]
    fn strips_make_the_same_picture() {
        let mut app = App::new();
        app.load_game("../games/courtyard.rw", &mut Vec::new());
        let f = draw(&mut app.engine, 81, 45);
        let rgb = render::picture(&app.engine.world, &app.engine.bank, 81, 45);
        for (i, p) in rgb.chunks_exact(3).enumerate() {
            let at = i / 81 * 244 + i % 81 * 3;
            assert_eq!([f.bgr[at + 2], f.bgr[at + 1], f.bgr[at]], p);
        }
    }

    #[test]
    fn keys_without_a_known_name_get_digits() {
        let names: Vec<String> = ["fire", "wave", "q", "open_door"].map(String::from).to_vec();
        let map = keymap(&names);
        assert_eq!(map.iter().map(|(k, n)| format!("{k}={n}")).collect::<Vec<_>>(), ["ctrl=fire", "f=fire", "1=wave", "q=q", "2=open_door"]);
    }
}
