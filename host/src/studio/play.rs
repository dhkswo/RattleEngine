// The running game. One thread ticks, draws and mixes sound; windows only send it `Input` and show its last frame.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rattle_engine::bounce::{self, Probes};
use rattle_engine::engine::{Engine, aim};
use rattle_engine::fixed::ONE;
use rattle_engine::schema::{CAM, INDIRECT, LOOK, PITCH, PLAYER, POS, RATE, ROLL, YAW};
use rattle_engine::world::World;
use rattle_engine::{render, sound};

use crate::chat::Settings;
use crate::edit::{Edit, Editor, Scene};
use crate::gpu::Gpu;
use crate::mcp::Server;
use crate::pack::Packed;
use crate::session::App;

pub enum Input {
    Open(String),
    Packed(Packed),
    Key(&'static str, bool), // a physical key
    Command(String),
    Play(bool), // from the start, or back to the start to edit
    Run(bool),  // goes on or pauses
    Step,
    Restart,
    Edit(Edit),
    Look(String), // at an asset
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

// What a picture of the running game cost, in microseconds.
#[derive(Default, Clone, Copy)]
pub struct Pace {
    pub ticks: u32,
    pub draw: u32,
    pub wait: u32, // of `draw`, for the card to finish
    pub lines: u32, // rows of the picture
}

pub const PACES: usize = 240;

pub struct Shared {
    pub server: Mutex<Server>, // games[0] is the one on screen
    pub inputs: Mutex<VecDeque<Input>>,
    pub frame: Mutex<Frame>,
    pub status: Mutex<Status>,
    pub scene: Mutex<Scene>,
    pub preview: Mutex<crate::assets::Preview>,
    pub pace: Mutex<VecDeque<Pace>>, // of the last pictures
    pub log: Mutex<String>, // new lines for the window to take
    pub audio: Mutex<VecDeque<Vec<i16>>>, // a tick of left, right each
    pub size: Mutex<(usize, usize)>, // of the view on screen
    pub quit: AtomicBool,
    pub use_gpu: AtomicBool, // if there is one that works
    pub drawer: Mutex<String>, // what draws, for people
    pub quality: AtomicI64, // 3 = all of the light, 2 and 1 = less, 0 = as much as this computer can
    pub graded: AtomicI64, // what the last picture had
    pub max_fps: AtomicI64, // pictures a second at most; 0 for as many as this computer can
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
            scene: Mutex::default(),
            preview: Mutex::default(),
            pace: Mutex::default(),
            log: Mutex::default(),
            audio: Mutex::default(),
            size: Mutex::new((960, 540)),
            quit: AtomicBool::new(false),
            use_gpu: AtomicBool::new(false),
            drawer: Mutex::default(),
            quality: AtomicI64::new(0),
            graded: AtomicI64::new(3),
            max_fps: AtomicI64::new(60),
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

pub const PADS: usize = 2;

// The keys of the gamepads. The first four are for going, the rest for whatever the game has.
pub const PAD: [[&str; 12]; PADS] = [
    ["pad left", "pad right", "pad up", "pad down", "pad A", "pad B", "pad X", "pad Y", "pad RB", "pad LB", "pad start", "pad back"],
    ["pad2 left", "pad2 right", "pad2 up", "pad2 down", "pad2 A", "pad2 B", "pad2 X", "pad2 Y", "pad2 RB", "pad2 LB", "pad2 start", "pad2 back"],
];

// Which button of a pad stands for a key of the game, as places in PAD.
pub fn padmap(names: &[String]) -> Vec<(usize, String)> {
    const KNOWN: [(&str, usize); 13] = [
        ("left", 0), ("right", 1), ("up", 2), ("down", 3), ("forward", 2), ("back", 3), ("jump", 4), ("space", 4), ("dash", 5), ("run", 5), ("fire", 6), ("shoot", 6), ("use", 7),
    ];
    let known = |name: &String| KNOWN.iter().find(|k| k.0 == name).map(|k| k.1);
    let mut free: Vec<usize> = (4..12).filter(|b| !names.iter().any(|n| known(n) == Some(*b))).collect();
    // WASD as names of keys go with the stick, if nothing else does.
    let letters = if names.iter().any(|n| known(n).is_some_and(|b| b < 4)) { [""; 4] } else { ["a", "d", "w", "s"] };
    let mut out = Vec::new();
    for name in names {
        if let Some(b) = known(name).or_else(|| letters.iter().position(|l| l == name)) {
            out.push((b, name.clone()));
        } else if !free.is_empty() {
            out.push((free.remove(0), name.clone()));
        }
    }
    out
}

// Draws with all cores.
fn by_cores(e: &Engine, scene: &render::Scene, width: usize, height: usize) -> Frame {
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
                    let rgb = render::rows(world, bank, scene, from as i64, to as i64);
                    lock(&done).push((from, rgb));
                }
            });
        }
    });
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

// Draws with the graphics card if it works and the person hasn't turned it off, or else with all cores.
struct Painter {
    card: Option<Result<Gpu, String>>, // None before the first try
    drawn: bool, // once at least
    light: Option<Probes>, // that bounced in the picture before
    grade: Grade,
    steady: Steady,
    waited: Duration, // for the card, by the last picture
    settings: Settings,
}

// How much of the light is worked out, if the person leaves that to the studio. Before pictures get smaller than people
// would like, mirrors and most lamps' shadows go. Bounced light stays, since a dark room without it is another room.
struct Grade {
    plain: bool,
    since: Instant,
    wait: Duration, // before the next try with all of it; longer each time that it was too much
}

impl Grade {
    fn new() -> Grade {
        Grade { plain: false, since: Instant::now(), wait: Duration::from_secs(10) }
    }

    // `late` and `early`: the last picture took too long, or little of its time. True if it changed.
    fn judge(&mut self, late: bool, early: bool, now: Instant) -> bool {
        if !self.plain && late {
            self.wait = (self.wait * 2).min(Duration::from_secs(600));
        } else if !(self.plain && early && now.duration_since(self.since) >= self.wait) {
            return false;
        }
        (self.plain, self.since) = (!self.plain, now);
        true
    }
}

// How large a picture this computer draws in time, from what the last ones took.
#[derive(Default)]
struct Steady {
    spent: Vec<Duration>,
    from: Option<(usize, Duration)>, // the size before the last step down, and what a picture took then
    rest: Option<Instant>, // until then smaller is no help
}

impl Steady {
    // After a picture of `height` rows: how many the next may have, if that changes. `wanted`: the rows there is room for.
    fn next(&mut self, grade: &mut Grade, card: bool, height: usize, wanted: usize, took: Duration, time: Duration, now: Instant) -> Option<usize> {
        // One slow picture says nothing, so the middle one of a few counts.
        self.spent.push(took);
        if self.spent.len() < 7 {
            return None;
        }
        self.spent.sort();
        let took = self.spent[3];
        self.spent.clear();
        let late = took > time * 17 / 20;
        // Below so many rows, less light is better than a coarser picture.
        let fine = if card { 540 } else { 240 };
        // Where two thirds of the time don't depend on the size, a smaller picture is only a worse one.
        let in_vain = self.from.filter(|&(rows, was)| {
            let (fewer, faster) = (1.0 - (height as f64 / rows as f64).powi(2), 1.0 - took.as_secs_f64() / was.as_secs_f64());
            late && faster < fewer / 3.0
        });
        if in_vain.is_some() {
            self.rest = Some(now + Duration::from_secs(30));
        }
        self.from = None;
        if grade.judge(late && (height <= fine || in_vain.is_some()), took < time / 2 && height >= wanted.min(fine * 2), now) {
            return in_vain.map(|i| i.0);
        }
        if let Some((rows, _)) = in_vain {
            return Some(rows);
        }
        if late && height > 120 && self.rest.is_none_or(|r| now >= r) {
            self.from = Some((height, took));
            let part = (time.as_secs_f64() * 0.75 / took.as_secs_f64()).sqrt().clamp(0.5, 0.875);
            return Some(((height as f64 * part) as usize).max(120));
        }
        (took < time * 3 / 5 && height < wanted).then(|| (height + height / 8).min(wanted))
    }
}

// The card in the PC that should draw in place of `used`: one with a lot more memory of its own.
fn faster(used: &str, cards: &[(String, u64)]) -> Option<String> {
    let own = cards.iter().filter(|c| used.contains(&c.0)).map(|c| c.1).max()?;
    let best = cards.iter().max_by_key(|c| c.1)?;
    (best.1 >= 1 << 30 && best.1 / 2 > own).then(|| best.0.clone())
}

// Stands in the settings folder from the first use of the card until it has drawn. If a driver takes the program down
// with it, the next start finds the file and leaves the card alone until the person turns it on again.
pub const TRYING: &str = "gpu-trying.txt";

impl Painter {
    // Whether the card draws the next picture.
    fn by_card(&mut self, shared: &Shared) -> bool {
        let wanted = shared.use_gpu.load(Ordering::Relaxed);
        if !wanted {
            // What went wrong is forgotten too, so that turning it on is a new try.
            if self.card.take().is_some() || lock(&shared.drawer).is_empty() {
                *lock(&shared.drawer) = "CPU (설정에서 그래픽 카드를 껐습니다)".into();
            }
            return false;
        }
        if self.card.is_none() {
            let card = if self.settings.folder.join(TRYING).exists() {
                Err("지난번에 그래픽 카드를 쓰다가 프로그램이 꺼졌습니다. 다시 써 보려면 설정에서 껐다가 켜세요".to_string())
            } else {
                let _ = self.settings.write(TRYING, "");
                self.drawn = false;
                // Tests have no card, and say so.
                let soft_too = std::env::var_os("RATTLE_SOFT_GPU").is_some();
                let card = Gpu::new().and_then(|g| if g.soft && !soft_too { Err("쓸 수 있는 그래픽 카드가 없습니다".into()) } else { Ok(g) });
                if card.is_err() {
                    self.settled();
                }
                card
            };
            *lock(&shared.drawer) = match &card {
                Ok(g) => {
                    let better = faster(&g.name, &crate::gpu::cards());
                    let advice = better.map(|b| format!("\n더 빠른 카드가 있습니다: {b}. Windows 설정의 시스템, 디스플레이, 그래픽에서 이 프로그램을 추가하고 고성능으로 고른 뒤 다시 켜 주세요."));
                    format!("그래픽 카드 {}{}", g.name, advice.unwrap_or_default())
                }
                Err(why) => format!("CPU ({why})"),
            };
            self.card = Some(card);
        }
        if let Some(Ok(card)) = &self.card {
            card.answer();
        }
        matches!(self.card, Some(Ok(_)))
    }

    fn settled(&self) {
        let _ = std::fs::remove_file(self.settings.folder.join(TRYING));
    }

    // `goes`: the picture follows the one before in a running game.
    fn draw(&mut self, shared: &Shared, e: &mut Engine, width: usize, height: usize, goes: bool) -> Frame {
        let eye = e.eye;
        let old = aim(&mut e.world, &eye);
        let quality = match shared.quality.load(Ordering::Relaxed) {
            0 if self.grade.plain => 2,
            0 => 3,
            q => q,
        };
        shared.graded.store(quality, Ordering::Relaxed);
        if quality == 1 {
            e.world.settings[INDIRECT] = 0;
        }
        if let Some(Ok(card)) = &mut self.card {
            card.shadowed = [0, 0, 4, usize::MAX][quality as usize & 3];
        }
        let mut light = self.light.take().filter(|_| goes);
        // While the card draws with the bounced light of the picture before, another thread works out the next.
        let ahead = light.is_some() && e.world.settings[INDIRECT] > 0 && matches!(self.card, Some(Ok(_)));
        let indirect = e.world.settings[INDIRECT];
        if ahead {
            e.world.settings[INDIRECT] = 0;
        }
        let mut scene = render::next_scene(&e.world, &e.bank, width as i64, height as i64, &light);
        if ahead {
            e.world.settings[INDIRECT] = indirect;
            scene.probes = light.take();
        }
        if quality < 3 {
            scene.mirrors.of.fill(0);
            scene.mirrors.seen.clear();
        }
        let (e, seen) = (&mut *e, &scene);
        let (frame, next) = std::thread::scope(|s| {
            let (world, bank) = (&e.world, &e.bank);
            let next = ahead.then(|| s.spawn(move || bounce::probes(world, bank, seen, &seen.probes)));
            (self.paint(shared, e, seen, width, height), next.and_then(|n| n.join().ok()))
        });
        self.light = next.or(scene.probes.take());
        e.world.settings = old;
        frame
    }

    fn paint(&mut self, shared: &Shared, e: &Engine, scene: &render::Scene, width: usize, height: usize) -> Frame {
        if let Some(Ok(card)) = &mut self.card {
            let done = card.draw(e, scene, width, height);
            self.waited = card.waited;
            if !std::mem::replace(&mut self.drawn, true) || done.is_err() {
                self.settled();
            }
            match done {
                Ok(frame) => return frame,
                Err(why) => {
                    *lock(&shared.drawer) = format!("CPU (그래픽 카드가 멈췄습니다: {why})");
                    self.card = Some(Err(why));
                }
            }
        }
        by_cores(e, scene, width, height)
    }
}

// For a look at a card, also from a script. The answer goes to a file beside the picture, since this program has no console.
#[cfg(windows)]
pub fn one_picture(game: &str, out: &str, w: &str, h: &str) {
    let answer = (|| {
        let mut app = App::new();
        app.custom = "Custom".into();
        let r = app.run(format!("open {game}").as_bytes());
        if !r.ok {
            return Err(show(&r.text));
        }
        app.run(b"step 30");
        let (w, h) = (w.parse().map_err(|_| "width")?, h.parse().map_err(|_| "height")?);
        let mut gpu = Gpu::new()?;
        let mut light = None;
        let draw = |e: &Engine, gpu: &mut Gpu, light: &mut Option<Probes>| {
            let mut scene = render::next_scene(&e.world, &e.bank, w as i64, h as i64, light);
            let f = gpu.draw(e, &scene, w, h);
            *light = scene.probes.take();
            f
        };
        let mut f = draw(&app.engine, &mut gpu, &mut light)?;
        let start = Instant::now();
        for _ in 0..10 {
            f = draw(&app.engine, &mut gpu, &mut light)?;
        }
        let ms = start.elapsed().as_secs_f64() * 100.0;
        // The same while the game goes on, without what its ticks take.
        let (mut moving, before) = (Duration::ZERO, gpu.sides);
        for _ in 0..30 {
            app.run(b"step 1");
            let start = Instant::now();
            draw(&app.engine, &mut gpu, &mut light)?;
            moving += start.elapsed();
        }
        let sides = (gpu.sides.0 - before.0, gpu.sides.1 - before.1);
        // The shadows that were kept have to look as new ones do.
        let old = draw(&app.engine, &mut gpu, &mut light)?;
        gpu.forget();
        let new = draw(&app.engine, &mut gpu, &mut light)?;
        let off = old.bgr.iter().zip(&new.bgr).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
        let moving = moving.as_secs_f64() * 1000.0 / 30.0;
        let stride = (w * 3 + 3) & !3;
        let rgb: Vec<u8> = f.bgr.chunks(stride).flat_map(|row| row[..w * 3].chunks(3).flat_map(|p| [p[2], p[1], p[0]])).collect();
        std::fs::write(out, rattle_engine::png::encode(&rgb, w, h)).map_err(|e| e.to_string())?;
        let cards: Vec<String> = crate::gpu::cards().iter().map(|c| format!("\n{} own_mb={}", c.0, c.1 >> 20)).collect();
        Ok(format!("{} software={} ms={ms:.2} moving_ms={moving:.2} lamp_sides={}/{} off={off}{}", gpu.name, gpu.soft, sides.0, sides.1, cards.concat()))
    })();
    let _ = std::fs::write(format!("{out}.txt"), answer.unwrap_or_else(|e: String| format!("error: {e}")));
}

// The number in the settings: 0 or 10 to 500.
pub fn read_fps(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() {
        return Some(60);
    }
    text.parse().ok().filter(|n| *n == 0 || (10..=500).contains(n))
}

// Where everything stood before the last tick. Ticks come at a fixed rate, so pictures in between show things on their way.
#[derive(Default)]
struct Before {
    ents: Vec<(i64, [i64; 6])>, // id; position, yaw, pitch, roll
    view: Vec<i64>,             // the camera, then what it looks at
}

const MOVES: [usize; 6] = [POS, POS + 1, POS + 2, YAW, PITCH, ROLL];

impl Before {
    fn of(w: &World) -> Before {
        Before { ents: w.ents.iter().map(|e| (e.id, MOVES.map(|k| e.p[k]))).collect(), view: view(w) }
    }

    // Moves the world back towards here, `part` of ONE being now. Give what it returns to `set` afterwards.
    fn blend(&self, w: &mut World, part: i64) -> Before {
        let now = Before::of(w);
        // Further than this in a tick is a jump, not a way.
        let jumps = |a: &[i64], b: &[i64]| a.iter().zip(b).any(|(a, b)| (a - b).abs() > 3 * ONE);
        let mix = |a: i64, b: i64| a + (((b - a) as i128 * part as i128) >> 16) as i64;
        let turn = |a: i64, b: i64| {
            let d = (b - a).rem_euclid(360 * ONE);
            mix(b - if d > 180 * ONE { d - 360 * ONE } else { d }, b)
        };
        let mut old = self.ents.iter().peekable(); // both are in the order of ids
        let ents = now.ents.iter().map(|(id, b)| {
            while old.peek().is_some_and(|o| o.0 < *id) {
                old.next();
            }
            match old.peek() {
                Some((same, a)) if same == id && !jumps(&a[..3], &b[..3]) => {
                    (*id, [mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2]), turn(a[3], b[3]), turn(a[4], b[4]), turn(a[5], b[5])])
                }
                _ => (*id, *b),
            }
        }).collect();
        let still = self.view.len() != now.view.len() || jumps(&self.view, &now.view);
        let view = if still { now.view.clone() } else { self.view.iter().zip(&now.view).map(|(a, b)| mix(*a, *b)).collect() };
        Before { ents, view }.set(w);
        now
    }

    fn set(&self, w: &mut World) {
        for (e, (_, p)) in w.ents.iter_mut().zip(&self.ents) {
            for (k, v) in MOVES.iter().zip(p) {
                e.p[*k] = *v;
            }
        }
        for (k, v) in self.view.iter().enumerate() {
            w.settings[if k < 3 { CAM + k } else { LOOK + k - 3 }] = *v;
        }
    }
}

fn view(w: &World) -> Vec<i64> {
    [&w.settings[CAM..CAM + 3], &w.settings[LOOK..LOOK + 3]].concat()
}

fn show(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn number(v: i64) -> String {
    let mut out = rattle_engine::text::Out::new();
    out.num(v);
    show(&out.b)
}

const MOST_LINES: usize = 2160;

struct Game {
    shared: Arc<Shared>,
    running: bool,
    debug: bool,
    packed: Option<Packed>,
    held: Vec<&'static str>,
    padded: bool, // a gamepad has been used
    map: Vec<(&'static str, String, i64)>, // key, name in the game, player or 0
    due: Instant, // when the next tick should run
    lines: usize, // of picture
    before: Before,
    editor: Editor,
    ticked: Duration, // spent on ticks since the last picture
    wrote: bool, // the editor has changed the file
    quiet: bool,
    sounded: i64, // the last tick whose sound was mixed
}

pub fn run(shared: Arc<Shared>, notify: impl Fn()) {
    let mut g = Game { shared, running: false, debug: true, packed: None, held: Vec::new(), padded: false, map: Vec::new(), due: Instant::now(), lines: 180, before: Before::default(), editor: Editor::default(), ticked: Duration::ZERO, wrote: false, quiet: false, sounded: 0 };
    let (mut frames, mut second, mut fps) = (0, Instant::now(), 0);
    let mut painter = Painter { card: None, drawn: false, light: None, grade: Grade::new(), steady: Steady::default(), waited: Duration::ZERO, settings: Settings::new() };
    let mut carded = false;
    #[cfg(windows)]
    let mut pads = crate::pad::Pads::default();
    let mut drawn = (u64::MAX, (0, 0), 0, g.editor.looks());
    let mut rough = false; // the last picture was drawn quickly, and wants a better one once nothing moves
    let mut shown = Instant::now(); // when the windows last got to know the scene
    let mut next = Instant::now(); // when the next picture may come
    while !g.shared.quit.load(Ordering::Relaxed) {
        #[cfg(windows)]
        g.pads(pads.down());
        let inputs: Vec<Input> = lock(&g.shared.inputs).drain(..).collect();
        let shared = g.shared.clone();
        let mut server = lock(&shared.server);
        let app = &mut server.games[0].app;
        let edited = !inputs.is_empty();
        for input in inputs {
            g.input(app, input);
        }
        if edited || shown.elapsed() >= Duration::from_millis(100) {
            shown = Instant::now();
            let scene = g.editor.scene(app);
            *lock(&shared.scene) = scene;
            // An AI wrote the file: show it as it is now, unless the game has moved on or the AI is still at it.
            if g.editor.stale && shared.now() >= shared.ai_until.load(Ordering::Relaxed) {
                g.editor.stale = false;
                if !g.editor.playing && app.engine.world.tick == 0 {
                    g.input(app, Input::Restart);
                }
            }
        }
        if std::mem::take(&mut g.wrote) {
            let path = server.games[0].app.game.clone();
            server.team.has_written(crate::team::PERSON, path.as_bytes());
        }
        let app = &mut server.games[0].app;
        let ai = shared.now() < shared.ai_until.load(Ordering::Relaxed);
        g.tick(app, ai);
        // Draw when something may have changed and it is time.
        let size = *lock(&shared.size);
        let most = shared.max_fps.load(Ordering::Relaxed);
        let period = Duration::from_micros(if most > 0 { 1_000_000 / most as u64 } else { 0 });
        let goes = g.running && !ai && !app.engine.world.over;
        let part = if goes { g.part(app, most) } else { ONE };
        let state = (app.engine.world.hash() ^ app.engine.world.tick as u64 ^ (shared.quality.load(Ordering::Relaxed) as u64) << 60, size, part, g.editor.looks());
        let card = size.0 > 0 && size.1 > 0 && painter.by_card(&shared);
        if card != carded {
            carded = card;
            g.lines = if card { MOST_LINES } else { 180 };
            drawn.0 = u64::MAX;
        }
        let mut draw_ms = None;
        let t = Instant::now();
        // A little early is fine: a thread never wakes up on the dot.
        let better = rough && state == drawn && t.duration_since(next) >= Duration::from_millis(150) && t > next;
        if (state != drawn || better) && size.0 > 0 && size.1 > 0 && t + Duration::from_millis(1) >= next {
            drawn = state;
            next = (next + period).max(t);
            // A picture that stands still may take longer.
            rough = !goes && !better && !card;
            let height = if goes { g.lines } else if card { MOST_LINES } else if better { 900 } else { 360 }.min(size.1).max(1);
            let now = if part < ONE { Some(g.before.blend(&mut app.engine.world, part)) } else { None };
            let e = &mut app.engine;
            let eye = e.eye;
            let old = match g.editor.looks().0 {
                Some(view) => {
                    e.eye = None;
                    view.enter(&mut e.world)
                }
                None => aim(&mut e.world, &eye),
            };
            painter.waited = Duration::ZERO;
            let mut frame = painter.draw(&shared, e, (height * size.0 / size.1).max(1), height, goes);
            if g.debug {
                g.editor.paint(&e.world, &old, &mut frame);
            }
            e.world.settings = old;
            e.eye = eye;
            if let Some(now) = now {
                now.set(&mut app.engine.world);
            }
            let took = t.elapsed();
            *lock(&shared.frame) = frame;
            draw_ms = Some(took.as_millis() as i64);
            frames += 1;
            let ticked = std::mem::take(&mut g.ticked);
            if goes {
                let mut all = lock(&shared.pace);
                all.push_back(Pace { ticks: ticked.as_micros() as u32, draw: took.as_micros() as u32, wait: painter.waited.as_micros() as u32, lines: height as u32 });
                while all.len() > PACES {
                    all.pop_front();
                }
            }
            // As sharp as this computer can draw in time.
            let time = Duration::from_micros(1_000_000 / if most > 0 { most as u64 } else { 60 });
            // Only the pictures of a running game say how fast the next ones are.
            if goes {
                let wanted = size.1.min(if card { MOST_LINES } else { 720 }).max(1);
                if let Some(lines) = painter.steady.next(&mut painter.grade, card, height, wanted, took, time, Instant::now()) {
                    g.lines = lines;
                }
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
        let wake = if !g.running { None } else if part < ONE { Some(g.due.min(next)) } else { Some(g.due) };
        let rest = wake.map_or(Duration::from_millis(30), |w| w.saturating_duration_since(Instant::now()));
        std::thread::sleep(rest.clamp(Duration::from_millis(1), Duration::from_millis(30)));
    }
}

impl Game {
    // Runs a command as if typed, and shows its reply without the bare `ok`.
    fn command(&mut self, app: &mut App, text: &str) -> bool {
        let r = app.perform(text.as_bytes());
        let reply = show(&r.text);
        // Every edit opens the game again. That it went well needs no line.
        let dull = reply == "ok\n" || self.quiet && r.ok && (reply.starts_with("ok loaded=") || reply == "ok warnings=0\n");
        if !dull {
            self.shared.say(&reply);
        }
        r.ok
    }

    // What the gamepads hold down now, as keys that go down and up.
    fn pads(&mut self, down: Vec<&'static str>) {
        self.padded |= !down.is_empty();
        let up = self.held.iter().filter(|k| k.starts_with("pad") && !down.contains(k)).map(|k| Input::Key(k, false));
        let new = down.iter().filter(|k| !self.held.contains(k)).map(|k| Input::Key(k, true));
        let all: Vec<Input> = up.chain(new).collect();
        all.into_iter().for_each(|i| self.shared.send(i));
    }

    fn input(&mut self, app: &mut App, input: Input) {
        match input {
            Input::Open(path) => {
                self.packed = None;
                let old = std::mem::take(&mut self.editor);
                self.editor.tool = old.tool;
                self.editor.snap = old.snap;
                self.shared.say(&format!("> open {path}"));
                let ok = self.command(app, &format!("open {path}"));
                self.opened(app, ok);
            }
            Input::Packed(p) => {
                self.debug = false;
                self.packed = Some(p);
                self.editor.playing = true;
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
            Input::Play(on) => {
                self.editor.playing = on;
                self.input(app, Input::Restart);
            }
            Input::Run(on) => {
                if on && !self.editor.playing {
                    return self.input(app, Input::Play(true));
                }
                self.running = on;
                self.due = Instant::now();
            }
            Input::Step => {
                self.editor.playing = true;
                self.running = false;
                self.one(app);
            }
            Input::Look(key) => *lock(&self.shared.preview) = crate::assets::look(app, &key),
            Input::Edit(edit) => {
                let size = *lock(&self.shared.size);
                if self.editor.edit(app, edit, size.0.max(1) as f64 / size.1.max(1) as f64) {
                    self.wrote = true;
                    self.input(app, Input::Restart);
                }
            }
            Input::Restart => {
                if self.packed.is_some() {
                    self.unpack(app);
                } else if !app.game.is_empty() {
                    let path = app.game.clone();
                    self.quiet = true;
                    let ok = self.command(app, &format!("open {path}"));
                    self.opened(app, ok);
                    self.quiet = false;
                }
            }
            Input::Debug(on) => {
                self.debug = on;
                self.editor.playing = !on;
            }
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
        self.running = self.editor.playing && (ok || !self.debug);
        self.due = Instant::now();
        self.sounded = 0;
        self.before = Before::default();
        lock(&self.shared.audio).clear();
    }

    fn remap(&mut self, app: &App) {
        // `raw next` and the like need no keys; only names that rules have used are here.
        let names: Vec<String> = app.engine.world.keys.iter().map(|k| show(&k.name)).collect();
        let map = keymap(&names);
        // In a shared game each window plays one of them.
        let several = !app.shares() && app.engine.world.ents.iter().any(|e| e.p[PLAYER] > 0);
        self.map = if several { share(map) } else { map.into_iter().map(|(key, name)| (key, name, 0)).collect() };
        for (i, pad) in PAD.iter().enumerate() {
            self.map.extend(padmap(&names).into_iter().map(|(b, name)| (pad[b], name, if several { i as i64 + 1 } else { 0 })));
        }
    }

    // How far the time is on its way from the last tick to the next, if pictures come faster than ticks. ONE: all the way.
    fn part(&self, app: &App, most: i64) -> i64 {
        let rate = (app.engine.world.settings[RATE] / ONE).max(1);
        if most > 0 && most <= rate {
            return ONE;
        }
        let left = self.due.saturating_duration_since(Instant::now()).as_micros() as i64;
        (ONE - left * rate * ONE / 1_000_000).clamp(0, ONE - 1)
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
            let t = Instant::now();
            self.one(app);
            self.ticked += t.elapsed();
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
        self.before = Before::of(&app.engine.world);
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
        s.keys = self.map.iter().filter(|k| KEYS.contains(&k.0) || self.padded && k.0.starts_with("pad ")).map(|(key, name, by)| if *by > 0 { format!("{key}={name}({by}P)  ") } else { format!("{key}={name}  ") }).collect();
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
        shared.send(Input::Play(true));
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
        assert!(lock(&shared.pace).iter().any(|p| p.ticks > 0 && p.draw > 0 && p.lines > 0));
        // Back to editing: the start of the game, standing still.
        shared.ai_until.store(-1, Ordering::Relaxed);
        shared.send(Input::Debug(true));
        shared.send(Input::Play(false));
        shared.send(Input::Edit(Edit::Down(0.5, 0.5)));
        wait("it is back", || lock(&shared.status).tick == 0 && !lock(&shared.scene).playing && lock(&shared.scene).selected.starts_with('e'));
        shared.send(Input::Quit);
        thread.join().unwrap();
    }

    #[test]
    fn gamepads_play_any_game() {
        let of = |names: &[&str]| padmap(&names.iter().map(|n| n.to_string()).collect::<Vec<_>>()).into_iter().map(|(b, n)| format!("{}={n}", PAD[0][b])).collect::<Vec<_>>().join(" ");
        assert_eq!(of(&["left", "right", "jump", "fire", "bomb", "q"]), "pad left=left pad right=right pad A=jump pad X=fire pad B=bomb pad Y=q");
        assert_eq!(of(&["w", "a", "s", "d", "space"]), "pad up=w pad left=a pad down=s pad right=d pad A=space");
        assert_eq!(of(&["left", "a"]), "pad left=left pad A=a");
        let mut g = Game { shared: Shared::new(App::new()), running: false, debug: true, packed: None, held: vec!["pad A", "a"], padded: false, map: Vec::new(), due: Instant::now(), lines: 180, before: Before::default(), editor: Editor::default(), ticked: Duration::ZERO, wrote: false, quiet: false, sounded: 0 };
        g.pads(vec!["pad B"]);
        let sent: Vec<(&str, bool)> = lock(&g.shared.inputs).iter().filter_map(|i| if let Input::Key(k, d) = i { Some((*k, *d)) } else { None }).collect();
        assert_eq!(sent, [("pad A", false), ("pad B", true)]);
    }

    #[test]
    fn knows_the_faster_card() {
        let (arc, nvidia) = (("Intel(R) Arc(TM) Graphics".to_string(), 128 << 20), ("NVIDIA GeForce RTX 4060 Laptop GPU".to_string(), 8 << 30));
        let both = [arc.clone(), nvidia.clone(), ("Microsoft Basic Render Driver".into(), 0)];
        assert_eq!(faster("Intel(R) Arc(TM) Graphics", &both), Some(nvidia.0));
        assert_eq!(faster("NVIDIA GeForce RTX 4060 Laptop GPU/PCIe/SSE2", &both), None);
        assert_eq!(faster("Intel(R) Arc(TM) Graphics", &[arc]), None);
        assert_eq!(faster("llvmpipe", &both), None);
    }

    #[test]
    fn pictures_between_ticks() {
        assert_eq!(["", " 144 ", "0", "10", "9", "501", "x"].map(read_fps), [Some(60), Some(144), Some(0), Some(10), None, None, None]);
        let mut app = App::new();
        app.run(b"spawn a pos=1,0,0 yaw=350");
        app.run(b"spawn b pos=0,0,0");
        let before = Before::of(&app.engine.world);
        app.run(b"do { @a.pos.x = 2; @a.yaw = 10; @b.pos.x = 50; world.cam.x = world.cam.x + 1; }");
        app.run(b"spawn c pos=7,0,0");
        let (hash, cam) = (app.engine.world.hash(), app.engine.world.settings[CAM]);
        let now = before.blend(&mut app.engine.world, ONE / 4);
        let p = |app: &App, i: usize| MOVES.map(|k| app.engine.world.ents[i].p[k]);
        assert_eq!(p(&app, 0)[0], ONE + ONE / 4);
        assert_eq!((p(&app, 0)[3] - 355 * ONE).rem_euclid(360 * ONE), 0, "the short way round");
        assert_eq!((p(&app, 1)[0], p(&app, 2)[0]), (50 * ONE, 7 * ONE), "a jump and a newcomer");
        assert_eq!(app.engine.world.settings[CAM], cam - ONE * 3 / 4);
        now.set(&mut app.engine.world);
        assert_eq!(app.engine.world.hash(), hash);
    }

    // Slow machines may stay below, but never above, and the ticks don't change.
    #[test]
    fn keeps_pictures_large_enough() {
        // What a picture costs: so much whatever its size, so much for 1080 rows, and a slow one now and then.
        let play = |same: f64, by_size: f64, plain: f64| {
            let (mut steady, mut grade, mut lines) = (Steady::default(), Grade::new(), 1080);
            let (time, mut now, mut least) = (Duration::from_micros(16_667), Instant::now(), 1080);
            for i in 0..3000 {
                let light = if grade.plain { plain } else { 1.0 };
                let ms = same + by_size * light * (lines as f64 / 1080.0).powi(2) + if i % 9 == 0 { 12.0 } else { 0.0 };
                let took = Duration::from_secs_f64(ms / 1000.0);
                now += took.max(time);
                if let Some(n) = steady.next(&mut grade, true, lines, 1080, took, time, now) {
                    lines = n;
                }
                least = least.min(lines);
            }
            (lines, least)
        };
        // A slow picture now and then costs nothing, and neither does work that a smaller picture doesn't save.
        assert_eq!(play(9.0, 2.0, 1.0), (1080, 1080));
        let (last, least) = play(20.0, 0.5, 1.0);
        assert!(last >= 900 && least >= 540, "{last} {least}");
        let (last, _) = play(40.0, 100.0, 1.0);
        assert!((200..=800).contains(&last), "{last}");
        // A card that is too slow for the size gets one that it draws in time.
        let (last, _) = play(2.0, 50.0, 0.8);
        assert!((350..=640).contains(&last), "{last}");
        let (last, _) = play(1.0, 600.0, 0.9);
        assert!((120..=200).contains(&last), "{last}");
    }

    #[test]
    fn keeps_to_the_most() {
        let shared = Shared::new(App::new());
        *lock(&shared.size) = (64, 36);
        let copy = shared.clone();
        let thread = std::thread::spawn(move || run(copy, || {}));
        shared.send(Input::Open("../games/tag.rw".into()));
        shared.send(Input::Play(true));
        let mut seen = Vec::new();
        for most in [20, 60, 144] {
            shared.max_fps.store(most, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(1200));
            let tick = lock(&shared.status).tick;
            std::thread::sleep(Duration::from_millis(1000));
            let s = lock(&shared.status).clone();
            assert!(s.fps <= most + 2, "{} of {most}", s.fps);
            assert!((40..=70).contains(&(s.tick - tick)), "{} ticks", s.tick - tick);
            seen.push(s.fps);
        }
        assert!(seen[0] < seen[1] && seen[1] < seen[2], "{seen:?}");
        shared.send(Input::Quit);
        thread.join().unwrap();
    }

    #[test]
    fn less_light_when_it_takes_too_long() {
        let mut g = Grade::new();
        let at = Duration::from_secs;
        let t = g.since;
        assert!(!g.judge(false, true, t) && !g.plain);
        assert!(g.judge(true, false, t) && g.plain);
        // Not back at once, and each time later.
        assert!(!g.judge(true, false, t + at(5)) && !g.judge(false, true, t + at(19)) && g.plain);
        assert!(g.judge(false, true, t + at(21)) && !g.plain);
        assert!(g.judge(true, false, t + at(22)) && !g.judge(false, true, t + at(50)) && g.judge(false, true, t + at(63)));
        // Less light is another picture, and all of it the same again.
        let mut app = App::new();
        app.load_game("../games/lantern.rw", &mut Vec::new());
        let shared = Shared::new(App::new());
        let mut p = Painter { card: None, drawn: false, light: None, grade: Grade::new(), steady: Steady::default(), waited: Duration::ZERO, settings: Settings::new() };
        let mut draw = |q: i64| {
            shared.quality.store(q, Ordering::Relaxed);
            p.draw(&shared, &mut app.engine, 64, 36, false).bgr
        };
        let all = [draw(1), draw(2), draw(3), draw(0)];
        assert!(all[0] != all[1] && all[1] != all[2] && all[2] == all[3]);
    }

    #[test]
    fn draws_without_a_card() {
        let mut app = App::new();
        app.load_game("../games/lantern.rw", &mut Vec::new());
        let folder = std::env::temp_dir().join(format!("rattle-gpu-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let shared = Shared::new(App::new());
        shared.use_gpu.store(true, Ordering::Relaxed);
        let mut p = Painter { card: None, drawn: false, light: None, grade: Grade::new(), steady: Steady::default(), waited: Duration::ZERO, settings: Settings { folder: folder.clone() } };
        assert!(!p.by_card(&shared) && lock(&shared.drawer).starts_with("CPU ("));
        assert!(!folder.join(TRYING).exists(), "no card is no crash");
        assert_eq!(p.draw(&shared, &mut app.engine, 16, 9, false).bgr.len(), 48 * 9);
        // The file that a crash leaves behind keeps the card off until it is turned off and on.
        std::fs::write(folder.join(TRYING), "").unwrap();
        p.card = None;
        assert!(!p.by_card(&shared) && lock(&shared.drawer).contains("지난번에") && folder.join(TRYING).exists());
        shared.use_gpu.store(false, Ordering::Relaxed);
        assert!(!p.by_card(&shared) && p.card.is_none() && lock(&shared.drawer).contains("껐습니다"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn strips_make_the_same_picture() {
        let mut app = App::new();
        app.load_game("../games/courtyard.rw", &mut Vec::new());
        let f = by_cores(&app.engine, &render::scene(&app.engine.world, &app.engine.bank, 81, 45), 81, 45);
        let (world, bank) = (&app.engine.world, &app.engine.bank);
        let rgb = render::rows(world, bank, &render::scene(world, bank, 81, 45), 0, 45);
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
