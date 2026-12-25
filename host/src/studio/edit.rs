// What the editor knows of a game: things in a list, their properties, picking and dragging in the picture, undo.
// While the game stands at its start, every change goes into the .rw file, which stays the only source. While it plays,
// changes go into the running game and are gone when it stops.
use rattle_engine::fixed::ONE;
use rattle_engine::lexer::{T_AT, T_END, T_NAME, T_TAG, T_TEXT, depth, lex};
use rattle_engine::rig;
use rattle_engine::schema::{BODY_P, CAM, FOV, LOOK, OFF, ORTHO, PARENT, PITCH, POS, ROLL, SENSOR, SHAPE_P, SIZE, VISIBLE, YAW};
use rattle_engine::world::World;

use crate::data::{self, Field};
use crate::play::Frame;
use crate::session::App;

// ---- the file ----

// An entity's id and the bytes of the command that spawned it.
type Spawn = (i64, usize, usize);

fn commands(text: &[u8]) -> Vec<(usize, usize)> {
    let (mut out, mut start) = (Vec::new(), 0);
    for i in 0..=text.len() {
        if (i == text.len() || text[i] == b'\n') && depth(&text[start..i]) <= 0 {
            out.push((start, i));
            start = i + 1;
        }
    }
    if start < text.len() {
        out.push((start, text.len()));
    }
    out
}

// The same text, but each asset stands before the first thing that wears it.
fn raised(text: &[u8]) -> Vec<u8> {
    const WORN: [(&str, &str); 5] = [("tex", "texture"), ("model", "model"), ("mesh", "mesh"), ("anim", "anim"), ("fx", "effect")];
    let mut text = text.to_vec();
    let mut i = 0;
    loop {
        let fields = data::fields(&text);
        let Some(f) = fields.get(i) else { return text };
        i += 1;
        let Some((_, kind)) = WORN.iter().find(|w| w.0 == f.name) else { continue };
        let all = commands(&text);
        let user = all.iter().find(|c| c.0 <= f.start && f.start < c.1).map_or(0, |c| c.0);
        let made = all.iter().position(|&(a, b)| {
            let mut words = text[a..b].split(|c| c.is_ascii_whitespace() || *c == b'{').filter(|w| !w.is_empty());
            words.next() == Some(kind.as_bytes()) && words.next() == Some(f.value.as_bytes())
        });
        let Some(mut first) = made.filter(|m| all[*m].0 > user) else { continue };
        let end = all[first].1;
        while first > 0 && all[first - 1].0 > user && text[all[first - 1].0..].starts_with(b"//") {
            first -= 1; // what is said of it goes along
        }
        let start = all[first].0;
        let rest = &text[(end + 1).min(text.len())..];
        // The fields before this one stay where they are in the list, since an asset has none.
        text = [&text[..user], &text[start..end], b"\n", &text[user..start], rest].concat();
    }
}

fn spawns(text: &[u8], custom: &str) -> Vec<Spawn> {
    let mut app = App::new();
    app.custom = custom.to_string();
    app.load_custom(&mut Vec::new());
    let mut out = Vec::new();
    for (a, b) in commands(text) {
        if crate::files::is_empty(&text[a..b]) {
            continue;
        }
        let before = app.engine.world.ents.last().map_or(0, |e| e.id);
        app.run(&text[a..b]);
        if let Some(e) = app.engine.world.ents.last().filter(|e| e.id > before) {
            out.push((e.id, a, b));
        }
    }
    out
}

// Where a command's last word ends, before any comment.
fn tail(text: &[u8], (a, b): (usize, usize)) -> usize {
    let Ok(t) = lex(&text[a..b]) else { return b };
    t.iter().rev().find(|t| t.kind != T_END).map_or(b, |t| a + t.b + (t.kind == T_TEXT) as usize)
}

// Puts `name=value` into a command: in place of the value that is there, or at its end.
fn put(text: &[u8], span: (usize, usize), name: &str, value: &str) -> Vec<u8> {
    let found = data::fields(&text[span.0..span.1]).into_iter().rfind(|f| f.name == name);
    let (from, to, new) = match found {
        Some(f) => (span.0 + f.start, span.0 + f.end, value.trim().to_string()),
        None => {
            let end = tail(text, span);
            (end, end, format!(" {name}={}", value.trim()))
        }
    };
    [&text[..from], new.as_bytes(), &text[to..]].concat()
}

// The values in a file that belong to `world`, `global`, `var` or `p:NAME`.
fn fields_of(text: &[u8], key: &str) -> Vec<Field> {
    let (kind, owner) = match key {
        "world" => ("세계 설정", ""),
        "global" => ("게임 값", ""),
        "var" => ("기본 값", ""),
        s => ("원형", s.strip_prefix("p:").unwrap_or("?")),
    };
    data::fields(text).into_iter().filter(|f| f.kind == kind && f.owner == owner).collect()
}

// Puts a value of one of these into a file.
fn placed(text: &[u8], key: &str, name: &str, value: &str) -> Vec<u8> {
    if let Some(f) = fields_of(text, key).into_iter().rfind(|f| f.name == name) {
        return data::replaced(text, &f, value);
    }
    // A setting that the file doesn't have yet, or a prefab's property.
    let (first, owner) = key.strip_prefix("p:").map_or((key, ""), |p| ("prefab", p));
    let is_it = |a: usize, b: usize| {
        let words: Vec<&[u8]> = text[a..b].split(|c| c.is_ascii_whitespace()).filter(|w| !w.is_empty()).collect();
        words.first() == Some(&first.as_bytes()) && (owner.is_empty() || words.get(1) == Some(&owner.as_bytes()))
    };
    match commands(text).into_iter().rfind(|(a, b)| is_it(*a, *b)) {
        Some(span) => put(text, span, name, value),
        None => [text, format!("\n{key} {name}={value}\n").as_bytes()].concat(),
    }
}

// Takes a value out of a command, also if it is written in parts, as `off.x=1`.
fn without(text: &[u8], name: &str) -> Vec<u8> {
    let mut out = text.to_vec();
    let part = |n: &str| n.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
    while let Some(f) = data::fields(&out).into_iter().rfind(|f| part(&f.name)) {
        // The name goes too, with the space before it.
        let named = out[..f.start].windows(f.name.len()).rposition(|w| w == f.name.as_bytes()).unwrap_or(f.start);
        let from = out[..named].iter().rposition(|c| !c.is_ascii_whitespace()).map_or(0, |i| i + 1);
        out.drain(from..f.end);
    }
    out
}

// The words of a spawn before its properties: where its name is, if it has one, and where they end.
fn head(text: &[u8], span: (usize, usize)) -> (Option<(usize, usize)>, usize) {
    let Ok(t) = lex(&text[span.0..span.1]) else { return (None, span.1) };
    let word = |k: usize| &text[span.0 + t[k].a..span.0 + t[k].b];
    let (mut i, mut name) = (1, None);
    if t[i].kind == T_NAME && word(i) != b"from" && data::assigns(&t, i) == 0 {
        name = Some((span.0 + t[i].a, span.0 + t[i].b));
        i += 1;
    }
    if t[i].kind == T_NAME && word(i) == b"from" && t[i + 1].kind == T_NAME {
        i += 2;
    }
    (name, span.0 + t[i - 1].b)
}

// Gives a spawn these tags and no others.
fn tagged(text: &[u8], span: (usize, usize), tags: &[String]) -> Vec<u8> {
    let mut new = text.to_vec();
    let mut end = span.1;
    for t in lex(&text[span.0..span.1]).unwrap_or_default().iter().rev().filter(|t| t.kind == T_TAG) {
        // With the mark, and the space before it.
        let from = span.0 + t.a - 1;
        let from = if text[from - 1] == b' ' { from - 1 } else { from };
        new.drain(from..span.0 + t.b);
        end -= span.0 + t.b - from;
    }
    let at = head(&new, (span.0, end)).1;
    new.splice(at..at, tags.iter().flat_map(|t| format!(" #{t}").into_bytes()));
    new
}

// Puts another name for every `@old`.
fn renamed(text: &[u8], old: &[u8], new: &[u8]) -> Vec<u8> {
    let mut out = text.to_vec();
    for (a, b) in commands(text).into_iter().rev() {
        for t in lex(&text[a..b]).unwrap_or_default().iter().rev().filter(|t| t.kind == T_AT && text[a + t.a..a + t.b] == *old) {
            out.splice(a + t.a..a + t.b, new.iter().copied());
        }
    }
    out
}

fn show(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

// ---- the camera ----

// Where the person looks from while editing: around a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub target: [f64; 3],
    pub yaw: f64, // radians
    pub pitch: f64,
    pub far: f64,
    pub ortho: f64, // height of the picture in units, or 0
}

fn real(v: i64) -> f64 {
    v as f64 / ONE as f64
}

fn fixed(v: f64) -> i64 {
    (v.clamp(-15999.0, 15999.0) * ONE as f64).round() as i64
}

fn three(v: &[i64]) -> [f64; 3] {
    [real(v[0]), real(v[1]), real(v[2])]
}

fn add(a: [f64; 3], b: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let n = dot(a, a).sqrt();
    if n < 1e-9 { [0.0, 0.0, -1.0] } else { a.map(|x| x / n) }
}

impl View {
    // From where the game's own camera is.
    pub fn of(w: &World) -> View {
        let (at, target) = (three(&w.settings[CAM..]), three(&w.settings[LOOK..]));
        let d = add(at, target, -1.0);
        let far = dot(d, d).sqrt().max(0.1);
        View { target, yaw: d[0].atan2(d[2]), pitch: (d[1] / far).clamp(-1.0, 1.0).asin(), far, ortho: real(w.settings[ORTHO]) }
    }

    fn at(&self) -> [f64; 3] {
        let (s, c) = self.pitch.sin_cos();
        add(self.target, [self.yaw.sin() * c, s, self.yaw.cos() * c], self.far)
    }

    // Looks through it. Returns the settings to put back.
    pub fn enter(&self, w: &mut World) -> Vec<i64> {
        let old = w.settings.clone();
        for (k, (at, to)) in self.at().iter().zip(self.target).enumerate() {
            w.settings[CAM + k] = fixed(*at);
            w.settings[LOOK + k] = fixed(to);
        }
        w.settings[ORTHO] = fixed(self.ortho);
        old
    }

    // The way it looks.
    fn along(&self) -> [f64; 3] {
        unit(add(self.target, self.at(), -1.0))
    }

    // Looks around from where the eye is.
    fn look_around(&mut self, dx: f64, dy: f64) {
        if self.ortho > 0.0 {
            return self.turn(dx, dy);
        }
        let eye = self.at();
        self.turn(dx / 2.0, dy / 2.0);
        self.target = add(self.target, add(eye, self.at(), -1.0), 1.0);
    }

    // Goes right, up and forward.
    fn fly(&mut self, by: [f64; 3]) {
        let forward = self.along();
        let right = unit(cross(forward, AXIS[1]));
        self.target = add(add(add(self.target, right, by[0]), AXIS[1], by[1]), forward, by[2]);
        if self.ortho > 0.0 {
            self.ortho = (self.ortho - by[2]).clamp(0.5, 4000.0);
        }
    }

    // Around what it looks at.
    fn turn(&mut self, dx: f64, dy: f64) {
        self.yaw -= dx * 4.0;
        self.pitch = (self.pitch + dy * 3.0).clamp(-1.5, 1.5);
    }

    fn zoom(&mut self, steps: f64) {
        let k = 0.85f64.powf(steps);
        self.far = (self.far * k).clamp(0.5, 4000.0);
        self.ortho = (self.ortho * k).min(4000.0);
    }
}

// The camera of a picture, for going between points of the world and places in the picture (0..1 from the top left).
struct Eye {
    at: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    high: f64,
    wide: f64,
    ortho: bool,
}

impl Eye {
    fn of(settings: &[i64], aspect: f64) -> Eye {
        let at = three(&settings[CAM..]);
        let forward = unit(add(three(&settings[LOOK..]), at, -1.0));
        let sky = if forward[0].abs() + forward[2].abs() < 0.001 { [0.0, 0.0, -1.0] } else { [0.0, 1.0, 0.0] };
        let right = unit(cross(forward, sky));
        let ortho = settings[ORTHO] != 0;
        let high = if ortho { real(settings[ORTHO]) / 2.0 } else { (real(settings[FOV]).to_radians() / 2.0).tan() };
        Eye { at, forward, right, up: cross(right, forward), high, wide: high * aspect, ortho }
    }

    fn ray(&self, x: f64, y: f64) -> ([f64; 3], [f64; 3]) {
        let (sx, sy) = ((x * 2.0 - 1.0) * self.wide, (1.0 - y * 2.0) * self.high);
        let shift = |v| add(add(v, self.right, sx), self.up, sy);
        if self.ortho { (shift(self.at), self.forward) } else { (self.at, unit(shift(self.forward))) }
    }

    // None behind the camera.
    fn place(&self, p: [f64; 3]) -> Option<(f64, f64)> {
        let d = add(p, self.at, -1.0);
        let depth = dot(d, self.forward);
        if depth < 0.05 && !self.ortho {
            return None;
        }
        let k = if self.ortho { 1.0 } else { depth };
        Some(((dot(d, self.right) / k / self.wide + 1.0) / 2.0, (1.0 - dot(d, self.up) / k / self.high) / 2.0))
    }

    // How many units a tenth of the picture's height is, at a point.
    fn tenth(&self, p: [f64; 3]) -> f64 {
        let depth = if self.ortho { 1.0 } else { dot(add(p, self.at, -1.0), self.forward).max(0.1) };
        self.high * depth * 0.2
    }
}

// An entity's box: its middle, axes and half sizes.
fn frame_of(w: &World, i: usize) -> ([f64; 3], [[f64; 3]; 3], [f64; 3]) {
    let p = &w.ents[i].p;
    let size = three(&p[SIZE..]);
    let half = if p[SHAPE_P] >> 16 == 2 { [size[0] / 2.0; 3] } else { size.map(|s| s / 2.0) };
    (three(&p[POS..]), rig::axes(p[PITCH], p[YAW], p[ROLL]).map(|a| three(&a)), half)
}

fn corners((at, axes, half): &([f64; 3], [[f64; 3]; 3], [f64; 3])) -> [[f64; 3]; 8] {
    std::array::from_fn(|n| (0..3).fold(*at, |p, k| add(p, axes[k], if n >> k & 1 == 1 { half[k] } else { -half[k] })))
}

// What a child's `off` has to be, so that it stays where it is. The engine turns it by the parent's yaw.
fn offset(child: &[i64], parent: &[i64]) -> [f64; 3] {
    let d = add(three(&child[POS..]), three(&parent[POS..]), -1.0);
    let (s, c) = real(parent[YAW]).to_radians().sin_cos();
    [d[0] * c - d[2] * s, d[1], d[2] * c + d[0] * s]
}

// The nearest thing under a place in the picture.
fn pick(w: &World, eye: &Eye, x: f64, y: f64) -> Option<(f64, i64)> {
    let (from, along) = eye.ray(x, y);
    hit(w, &boxes(w), from, along)
}

type Boxed = (usize, ([f64; 3], [[f64; 3]; 3], [f64; 3]));

fn is_seen(p: &[i64]) -> bool {
    p[VISIBLE] != 0 && p[SHAPE_P] != 0
}

// All that can be seen.
fn boxes(w: &World) -> Vec<Boxed> {
    let seen = |i: &usize| !w.ents[*i].dead && is_seen(&w.ents[*i].p);
    (0..w.ents.len()).filter(seen).map(|i| (i, frame_of(w, i))).collect()
}

fn hit(w: &World, boxes: &[Boxed], from: [f64; 3], along: [f64; 3]) -> Option<(f64, i64)> {
    let mut best: Option<(f64, i64)> = None;
    for (i, (at, axes, half)) in boxes {
        let (e, at) = (&w.ents[*i], *at);
        let d = add(from, at, -1.0);
        let hit = if e.p[SHAPE_P] >> 16 == 2 {
            let (b, c) = (dot(d, along), dot(d, d) - half[0] * half[0]);
            let root = b * b - c;
            if root < 0.0 { None } else { Some(-b - root.sqrt()) }
        } else {
            let (mut near, mut far) = (f64::MIN, f64::MAX);
            for k in 0..3 {
                let (o, v, h) = (dot(d, axes[k]), dot(along, axes[k]), half[k].max(0.02));
                if v.abs() < 1e-9 {
                    if o.abs() > h {
                        far = f64::MIN;
                    }
                    continue;
                }
                let (a, b) = ((-h - o) / v, (h - o) / v);
                near = near.max(a.min(b));
                far = far.min(a.max(b));
            }
            if near <= far { Some(near) } else { None }
        };
        if let Some(t) = hit.filter(|t| *t > 0.0)
            && best.is_none_or(|b| t < b.0)
        {
            best = Some((t, e.id));
        }
    }
    best
}

// ---- drawing over the picture ----

fn line(f: &mut Frame, a: (f64, f64), b: (f64, f64), rgb: [u8; 3], thick: i64) {
    mixed(f, a, b, rgb, thick, 1.0);
}

// `much` of the color, and the rest of what is there.
fn mixed(f: &mut Frame, a: (f64, f64), b: (f64, f64), rgb: [u8; 3], thick: i64, much: f64) {
    let (w, h) = (f.width as f64, f.height as f64);
    let (a, b) = ((a.0 * w, a.1 * h), (b.0 * w, b.1 * h));
    let n = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil().max(1.0);
    if n > 20_000.0 {
        return;
    }
    let stride = (f.width * 3 + 3) & !3;
    for i in 0..=n as i64 {
        let t = i as f64 / n;
        let (x, y) = ((a.0 + (b.0 - a.0) * t) as i64, (a.1 + (b.1 - a.1) * t) as i64);
        for (dx, dy) in (0..thick).flat_map(|dy| (0..thick).map(move |dx| (dx, dy))) {
            let (x, y) = (x + dx - thick / 2, y + dy - thick / 2);
            if x >= 0 && y >= 0 && x < f.width as i64 && y < f.height as i64 {
                let at = y as usize * stride + x as usize * 3;
                for (k, c) in f.bgr[at..at + 3].iter_mut().enumerate() {
                    *c = (rgb[2 - k] as f64 * much + *c as f64 * (1.0 - much)) as u8;
                }
            }
        }
    }
}

// The edges of a box, by its corners.
fn frame_lines(f: &mut Frame, eye: &Eye, corner: &[[f64; 3]; 8], rgb: [u8; 3], much: f64) {
    for (a, b) in (0..8).flat_map(|n| (0..3).map(move |k| (n, n | 1 << k))).filter(|(a, b)| a != b) {
        if let (Some(a), Some(b)) = (eye.place(corner[a]), eye.place(corner[b])) {
            mixed(f, a, b, rgb, 1, much);
        }
    }
}

const SENSES: [u8; 3] = [90, 230, 120]; // sensors, and what else collides
const HIDES: [u8; 3] = [150, 90, 255]; // what isn't drawn

// What the game has but doesn't show: sensors, hidden things, and where a thing collides if that isn't its picture.
fn marks(w: &World, eye: &Eye, chosen: &[i64], playing: bool, frame: &mut Frame) {
    for (i, e) in w.ents.iter().enumerate().filter(|(_, e)| !e.dead) {
        let p = &e.p;
        let (body, sensor, seen) = (p[BODY_P] != 0, p[BODY_P] != 0 && p[SENSOR] != 0, is_seen(p));
        let (at, axes, half) = frame_of(w, i);
        let turned = p[PITCH] != 0 || p[YAW] != 0 || p[ROLL] != 0;
        // The engine's colliders never turn, and that of a model or a mesh is its box.
        let other = body && p[SHAPE_P] >> 16 != 2 && (turned || p[SHAPE_P] >> 16 > 2);
        if sensor || playing && body || other && chosen.contains(&e.id) {
            let much = if sensor { 0.8 } else { 0.5 };
            if p[SHAPE_P] >> 16 == 2 {
                // A ball is round from everywhere.
                let on = |k: i32| {
                    let (s, c) = (k as f64 * std::f64::consts::TAU / 24.0).sin_cos();
                    eye.place(add(add(at, eye.right, c * half[0]), eye.up, s * half[0]))
                };
                for k in 0..24 {
                    if let (Some(a), Some(b)) = (on(k), on(k + 1)) {
                        mixed(frame, a, b, SENSES, 1, much);
                    }
                }
            } else {
                frame_lines(frame, eye, &corners(&(at, AXIS, half)), SENSES, much);
            }
        }
        if !seen {
            if !sensor {
                frame_lines(frame, eye, &corners(&(at, if body { AXIS } else { axes }, half)), HIDES, 0.7);
            }
            // Something to click on.
            if let Some((x, y)) = eye.place(at) {
                let (dx, dy) = (DOT * frame.height as f64 / frame.width as f64, DOT);
                let ends = [(x - dx, y), (x, y - dy), (x + dx, y), (x, y + dy)];
                for k in 0..4 {
                    line(frame, ends[k], ends[(k + 1) % 4], if sensor { SENSES } else { HIDES }, 1);
                }
            }
        }
    }
}

const DOT: f64 = 0.014; // of the picture's height

// The hidden thing whose mark is under the mouse.
fn marked(w: &World, eye: &Eye, aspect: f64, x: f64, y: f64) -> Option<i64> {
    let far = |i: usize| eye.place(three(&w.ents[i].p[POS..])).map(|(a, b)| ((a - x) * aspect).hypot(b - y));
    let all = (0..w.ents.len()).filter(|i| !w.ents[*i].dead && !is_seen(&w.ents[*i].p)).filter_map(|i| Some((far(i)?, w.ents[i].id)));
    all.filter(|m| m.0 < DOT * 1.4).min_by(|a, b| a.0.total_cmp(&b.0)).map(|m| m.1)
}

// The game's camera, as one sees it from elsewhere: its middle, the corners of its picture, and a mark on top.
fn camera(eye: &Eye, game: &Eye) -> ([f64; 3], [[f64; 3]; 4], [[f64; 3]; 3]) {
    let long = eye.tenth(game.at) * 1.2;
    // As big from anywhere. Its picture keeps its shape, at the distance where it is `long` high.
    let (high, wide) = (long * 0.5, long * 0.5 * game.wide / game.high);
    let deep = if game.ortho { long } else { (high / game.high).min(long * 2.0) };
    let mid = add(game.at, game.forward, deep);
    let on = |x: f64, y: f64| add(add(mid, game.right, x * wide), game.up, y * high);
    (game.at, [on(-1.0, -1.0), on(1.0, -1.0), on(1.0, 1.0), on(-1.0, 1.0)], [on(-0.5, 1.15), on(0.5, 1.15), on(0.0, 1.7)])
}

// Lines a unit apart on the ground, or ten if the eye is far, where nothing stands before them.
fn grid(w: &World, eye: &Eye, view: &View, frame: &mut Frame) {
    const HALF: i64 = 10;
    let step = if view.far.max(view.ortho) > 40.0 { 10.0 } else { 1.0 };
    let mid = [(view.target[0] / step).round() * step, 0.0, (view.target[2] / step).round() * step];
    let boxes = boxes(w);
    let free = |p: [f64; 3]| {
        let d = add(p, eye.at, -1.0);
        let (from, along, far) = if eye.ortho {
            let deep = dot(d, eye.forward);
            (add(p, eye.forward, -deep), eye.forward, deep)
        } else {
            (eye.at, unit(d), dot(d, d).sqrt())
        };
        hit(w, &boxes, from, along).is_none_or(|h| h.0 > far - 0.05 - far * 0.002)
    };
    for (one, other) in [(0, 2), (2, 0)] {
        for i in -HALF..=HALF {
            let mut old = None;
            for j in -HALF * 2..=HALF * 2 {
                let mut p = mid;
                p[one] += i as f64 * step;
                p[other] += j as f64 * step / 2.0;
                let place = if free(p) { eye.place(p) } else { None };
                if let (Some(a), Some(b)) = (old, place) {
                    let main = (p[one] / step).round() as i64 % 10 == 0;
                    mixed(frame, a, b, [255; 3], 1, if main { 0.45 } else { 0.18 });
                }
                old = place;
            }
        }
    }
}

const AXIS: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const PAINT: [[u8; 3]; 3] = [[240, 80, 80], [110, 210, 90], [90, 140, 255]];

// ---- the editor ----

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Tool {
    #[default]
    Select,
    Move,
    Turn,
    Size,
}

#[derive(Clone, Debug)]
pub enum Edit {
    Select(String),
    Also(String),   // one more thing, or one less
    Mark(f64, f64), // the same with the mouse
    Set(String, String), // of what is selected
    Scrub(String, String), // the same while the mouse still pulls at the value: shown, not kept
    Tool(Tool),
    Snap(bool),
    Grid(bool),
    Marks(bool), // of what the game doesn't show
    CameraHere,  // the game's camera goes where the person looks from
    Focus,
    GameCamera,
    Add(String), // box, ball, floor, or a prefab's name
    Use(String), // an asset, as `KIND NAME`, by what is selected
    Parent(String, String), // what follows the second from now on; the second is empty for nothing
    Drop(String, f64, f64), // an asset, or a prefab as `p:NAME`, let go over the picture
    Copy,
    Paste(String), // things as text, as `Scene::text` has them
    All,
    Ground, // puts what is chosen down on what is under it
    Remove,
    Undo,
    Redo,
    Goto(usize), // after so many of the changes
    Down(f64, f64), // the mouse, at a place in the picture
    Drag(f64, f64),
    Up,
    Turn(f64, f64), // the view from where it is, by parts of the picture
    Orbit(f64, f64), // the same around what is in the middle
    Fly([f64; 3]), // right, up, forward
    Slide(f64, f64),
    Zoom(f64),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub key: String, // `e12`, `world`, `global`, `var`, `p:NAME`
    pub label: String,
    pub depth: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PropRow {
    pub group: &'static str,
    pub name: String,
    pub value: String,
    pub own: bool, // written in this thing's own command
}

// What the windows show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub rows: Vec<Row>,
    pub selected: String,
    pub marked: Vec<String>, // all that are chosen, with it
    pub title: String,
    pub props: Vec<PropRow>,
    pub prefabs: Vec<String>,
    pub assets: Vec<Row>,
    pub playing: bool,
    pub undo: bool,
    pub redo: bool,
    pub tool: Tool,
    pub snap: bool,
    pub grid: bool,
    pub marks: bool,
    pub free: bool, // the view isn't the game's camera
    pub note: String, // the last thing that went wrong, or was done
    pub past: Vec<Row>, // the changes to this file; the key is what `Goto` takes
    pub done: usize,    // where the file is among them
    pub news: String,   // what the last of them changed, line by line
    pub text: String,   // the commands that make what is chosen, for the clipboard
}

struct Change {
    what: String,
    after: Vec<u8>,
    news: String,
}

// All that has happened to a file since it was first opened here, whoever did it.
#[derive(Default)]
struct Past {
    first: Vec<u8>,
    changes: Vec<Change>,
    done: usize, // how many of them are in the file
}

const PAST: usize = 200;

impl Past {
    fn text(&self, at: usize) -> &[u8] {
        if at == 0 { &self.first } else { &self.changes[at - 1].after }
    }

    fn add(&mut self, what: String, after: Vec<u8>) {
        self.changes.truncate(self.done);
        let news = news(self.text(self.done), &after);
        self.changes.push(Change { what, after, news });
        if self.changes.len() > PAST {
            self.first = self.changes.remove(0).after;
        }
        self.done = self.changes.len();
    }
}

// The lines that went and those that came.
fn news(old: &[u8], new: &[u8]) -> String {
    let (old, new) = (show(old), show(new));
    let (mut a, mut b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    (a, b) = (a.split_off(same), b.split_off(same));
    while a.last().is_some_and(|l| b.last() == Some(l)) {
        a.pop();
        b.pop();
    }
    // The longest that both have in common stays unsaid. Too much of it isn't compared, but told as it is.
    let (n, m) = (a.len(), b.len());
    let small = n * m <= 1_000_000;
    let mut common = vec![vec![0u32; if small { m + 1 } else { 0 }]; if small { n + 1 } else { 0 }];
    if small {
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                common[i][j] = if a[i] == b[j] { common[i + 1][j + 1] + 1 } else { common[i + 1][j].max(common[i][j + 1]) };
            }
        }
    }
    let (mut i, mut j, mut out) = (0, 0, String::new());
    while i < n || j < m {
        if small && i < n && j < m && a[i] == b[j] {
            (i, j) = (i + 1, j + 1);
        } else if i < n && (j == m || !small || common[i + 1][j] >= common[i][j + 1]) {
            out += &format!("- {}\n", a[i]);
            i += 1;
        } else {
            out += &format!("+ {}\n", b[j]);
            j += 1;
        }
    }
    if out.is_empty() { "빈 줄이나 줄 끝만 바뀌었습니다.".into() } else { out }
}

struct Pull {
    axis: usize,
    start: f64,       // along the axis, or across the picture
    was: Vec<(usize, Vec<i64>)>, // where the entities are and their properties before, the one with the handles first
    moved: bool,
}

// The mouse draws a box around things to choose them.
struct Band {
    from: (f64, f64),
    to: (f64, f64),
    drawn: bool,    // the mouse went far enough to mean it
    kept: Vec<i64>, // what was chosen before and stays
}

// All that a picture shows of the editor.
pub type Looks = (Option<View>, String, Vec<i64>, Tool, bool, bool, bool, (f64, f64));

#[derive(Default)]
pub struct Editor {
    pub playing: bool,
    pub selected: String,
    also: Vec<i64>, // more things, if `selected` is one
    pub tool: Tool,
    pub snap: bool,
    pub no_grid: bool,
    no_marks: bool,   // while editing
    marks_play: bool, // while the game runs
    pub view: Option<View>,
    pub note: String,
    pub stale: bool, // someone else has changed the file
    text: Vec<u8>, // of the file, as `spawns` was made from
    path: String,
    custom: String,
    spawns: Vec<Spawn>,
    past: Past,
    shelf: Vec<(String, Past)>, // of the games that were open before
    doing: String,              // what the change that comes is called
    pull: Option<Pull>,
    band: Option<Band>,
    scrub: Option<(String, String)>, // the name and the old value of what `Scrub` changes
}

const GROUPS: [(&str, &[&str]); 4] = [
    ("변환", &["pos", "yaw", "pitch", "roll", "size", "scale"]),
    ("모양", &["shape", "color", "tex", "tile", "bump", "rough", "metal", "light", "model", "mesh", "anim", "pace", "once", "fx", "burst", "glow", "visible"]),
    ("물리", &["body", "mass", "vel", "bounce", "friction", "grav", "drag", "sensor", "layer", "mask"]),
    ("연결", &["parent", "off", "player", "ttl"]),
];
const LIVE: &str = "실행 중인 게임에만 바꿨습니다. 편집으로 돌아가면 사라집니다.";
const HIDDEN: [&str; 10] = ["fxage", "fxshown", "phase", "shown", "back", "back_phase", "mix", "ground", "id", "age"];

// `pos.x=1 pos.y=2 pos.z=3 yaw=0` as pos=1,2,3 and yaw=0.
fn pairs(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (name, value) in text.split_whitespace().filter_map(|w| w.split_once('=')) {
        match name.split_once('.') {
            Some((base, _)) if out.last().is_some_and(|l| l.0 == base) => {
                let last = out.last_mut().unwrap();
                last.1 += ",";
                last.1 += value;
            }
            _ => out.push((name.split('.').next().unwrap_or(name).to_string(), value.to_string())),
        }
    }
    out
}

fn number(v: f64) -> String {
    let text = format!("{v:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".into() } else { text.into() }
}

fn triple(v: [f64; 3]) -> String {
    v.map(number).join(",")
}

// A value after the mouse has pulled one of its numbers `steps` further. None if that isn't a number.
pub fn scrubbed(name: &str, value: &str, part: usize, steps: f64) -> Option<String> {
    const FINE: [&str; 15] = ["bounce", "friction", "rough", "metal", "bump", "mass", "scale", "tile", "pace", "drag", "grav", "ambient", "light", "indirect", "sun"];
    let mut parts: Vec<String> = value.split(',').map(|v| v.trim().to_string()).collect();
    let old: f64 = parts.get(part)?.parse().ok()?;
    let step = if ["yaw", "pitch", "roll", "fov"].contains(&name) {
        1.0
    } else if FINE.contains(&name) {
        0.01
    } else if parts.len() == 3 {
        0.05
    } else if value.contains('.') {
        0.01
    } else {
        1.0
    };
    // Whole steps, but the first keeps what the person wrote behind the point.
    parts[part] = number(old + steps.round() * step);
    Some(parts.join(","))
}

impl Editor {
    pub fn looks(&self) -> Looks {
        let band = self.band.as_ref().filter(|b| b.drawn).map_or((-1.0, -1.0), |b| b.to);
        (self.view.filter(|_| !self.playing), self.selected.clone(), self.also.clone(), self.tool, self.pull.is_some(), self.no_grid || self.playing, self.marks(), band)
    }

    fn marks(&self) -> bool {
        if self.playing { self.marks_play } else { !self.no_marks }
    }

    fn id(&self) -> i64 {
        self.selected.strip_prefix('e').and_then(|n| n.parse().ok()).unwrap_or(0)
    }

    fn choose(&mut self, key: String) {
        self.selected = key;
        self.also.clear();
    }

    // Adds a thing to those that are chosen, or takes it out.
    fn toggle(&mut self, id: i64) {
        if id == self.id() {
            self.selected = self.also.pop().map_or(String::new(), |i| format!("e{i}"));
        } else if let Some(at) = self.also.iter().position(|a| *a == id) {
            self.also.remove(at);
        } else {
            if self.id() > 0 {
                self.also.push(self.id());
            }
            self.selected = format!("e{id}");
        }
    }

    // All that are chosen, the one with the handles first.
    fn ids(&self) -> Vec<i64> {
        if self.id() > 0 { [&[self.id()], &self.also[..]].concat() } else { Vec::new() }
    }

    // Their commands in the file, the last first, so that a change leaves the places of the rest as they are.
    fn spans(&mut self) -> Option<Vec<Spawn>> {
        let ids = self.ids();
        let mut out: Vec<Spawn> = self.spawns.iter().filter(|s| ids.contains(&s.0)).copied().collect();
        out.reverse();
        if out.is_empty() || out.len() < ids.len() {
            self.note = if ids.is_empty() { "먼저 물체를 고르세요." } else { "게임 파일에 없는 물체가 있습니다. Custom 폴더나 규칙이 만든 것입니다." }.into();
            return None;
        }
        Some(out)
    }

    // Writes values for each of those that are chosen.
    fn write_all(&mut self, values: impl Fn(i64) -> Vec<(String, String)>) -> bool {
        let Some(spans) = self.spans() else { return false };
        let mut new = self.text.clone();
        for (id, a, mut b) in spans {
            for (name, value) in values(id) {
                let next = put(&new, (a, b), &name, &value);
                b = b + next.len() - new.len();
                new = next;
            }
        }
        self.write(new)
    }

    fn index(&self, w: &World) -> Option<usize> {
        usize::try_from(w.index(self.id())).ok()
    }

    // Reads the file again if it isn't as it was.
    fn read(&mut self, app: &App) {
        let text = std::fs::read(&app.game).unwrap_or_default();
        if text != self.text || self.path != app.game || self.custom != app.custom {
            let new = spawns(&text, &app.custom);
            if self.path != app.game {
                if !self.path.is_empty() {
                    self.view = None;
                    self.choose(String::new());
                    self.shelf.push((self.path.clone(), std::mem::take(&mut self.past)));
                }
                self.past = match self.shelf.iter().position(|s| s.0 == app.game) {
                    Some(i) => self.shelf.remove(i).1,
                    None => Past { first: text.clone(), ..Past::default() },
                };
            } else if !self.text.is_empty() {
                // Someone else wrote it. An id may now be another thing.
                self.stale = true;
                let line = |list: &[Spawn], text: &[u8], id: i64| list.iter().find(|s| s.0 == id).map(|s| text[s.1..s.2].to_vec());
                let same = |id: &i64| line(&self.spawns, &self.text, *id) == line(&new, &text, *id);
                if !self.playing && !self.ids().iter().all(same) {
                    self.choose(String::new());
                }
            }
            // An empty file is one that is being written.
            if self.past.text(self.past.done) != text && !text.is_empty() {
                self.past.add("밖에서 고침 (AI나 다른 프로그램)".into(), text.clone());
            }
            self.spawns = new;
            (self.text, self.path, self.custom) = (text, app.game.clone(), app.custom.clone());
        }
    }

    fn span(&self) -> Option<(usize, usize)> {
        self.spawns.iter().find(|s| s.0 == self.id()).map(|s| (s.1, s.2))
    }

    // Writes a new text, if the engine takes it as well as the old one. True if the game has to be opened again.
    fn write(&mut self, new: Vec<u8>) -> bool {
        if new == self.text {
            return false;
        }
        let mut new = new;
        if let Err(why) = data::check(&self.path, &self.custom, &self.text, &new) {
            // Perhaps it only names an asset that the file makes further down.
            new = raised(&new);
            if data::check(&self.path, &self.custom, &self.text, &new).is_err() {
                self.note = why;
                return false;
            }
        }
        if std::fs::read(&self.path).unwrap_or_default() != self.text {
            self.note = "그사이 다른 쪽에서 파일을 바꿨습니다. 다시 해 주세요.".into();
            return false;
        }
        if let Err(e) = std::fs::write(&self.path, &new) {
            self.note = format!("파일에 쓰지 못했습니다: {e}");
            return false;
        }
        self.text.clear();
        self.past.add(self.doing.clone(), new);
        self.note = "저장했습니다.".into();
        true
    }

    // Whether the file has a change that the person can't have seen in the list yet.
    fn unseen(&mut self, app: &App) -> bool {
        let known = self.path == app.game && !self.path.is_empty();
        let was = self.past.text(self.past.done).to_vec();
        self.read(app);
        known && was != self.past.text(self.past.done)
    }

    // Puts the file as it was after so many changes.
    fn go(&mut self, to: usize) -> bool {
        let from = self.past.done;
        if to == from || to > self.past.changes.len() {
            return false;
        }
        if std::fs::read(&self.path).unwrap_or_default() != self.past.text(from) {
            self.note = "그사이 다른 쪽에서 파일을 바꿨습니다. 다시 해 주세요.".into();
            return false;
        }
        if std::fs::write(&self.path, self.past.text(to)).is_err() {
            self.note = "파일에 쓰지 못했습니다.".into();
            return false;
        }
        self.text.clear();
        self.past.done = to;
        let what = &self.past.changes[from.min(to)].what;
        self.note = match (to < from, from.abs_diff(to)) {
            (true, 1) => format!("되돌렸습니다: {what}"),
            (true, n) => format!("{n}단계를 되돌렸습니다."),
            (false, 1) => format!("다시 했습니다: {what}"),
            (false, n) => format!("{n}단계를 다시 했습니다."),
        };
        true
    }

    // What an edit is called in the list of changes.
    fn name_of(&self, w: &World, edit: &Edit) -> String {
        let one = |id: i64| usize::try_from(w.index(id)).map_or(String::new(), |i| label(w, &w.ents[i]));
        let of = |key: &str| one(key.strip_prefix('e').and_then(|n| n.parse().ok()).unwrap_or(0));
        let all = match self.selected.as_str() {
            "world" => "세계 설정".into(),
            "global" => "게임 값".into(),
            "var" => "물체마다 갖는 값".into(),
            key if self.also.is_empty() => key.strip_prefix("p:").map_or_else(|| of(key), |p| format!("원형 {p}")),
            key => format!("{} 외 {}개", of(key), self.also.len()),
        };
        match edit {
            Edit::Set(name, value) => format!("{all}: {name} = {}", value.trim()),
            Edit::Use(key) => format!("{all}: {key} 입히기"),
            Edit::Add(what) => format!("추가: {what}"),
            Edit::Drop(key, ..) => format!("끌어 놓기: {}", key.strip_prefix("p:").unwrap_or(key)),
            Edit::Parent(child, parent) if parent.is_empty() => format!("{}: 부모에서 떼기", of(child)),
            Edit::Parent(child, parent) => format!("{}: 부모 = {}", of(child), of(parent)),
            Edit::CameraHere => "게임 카메라 옮기기".into(),
            Edit::Copy => format!("{all}: 복제"),
            Edit::Paste(_) => "붙여넣기".into(),
            Edit::Ground => format!("{all}: 바닥에 붙이기"),
            Edit::Remove => format!("{all}: 지우기"),
            Edit::Up => format!("{all}: {}", match self.tool {
                Tool::Move => "이동",
                Tool::Size => "크기",
                _ => "회전",
            }),
            _ => String::new(),
        }
    }

    // Sets a property of what is selected. True if the game has to be opened again.
    fn set(&mut self, app: &mut App, name: &str, value: &str) -> bool {
        self.note.clear();
        if self.id() > 0 && matches!(name, "name" | "tags") {
            return self.call(app, name, value.trim());
        }
        // It has to stay one value: `1 mass=2` would say more.
        let alone = matches!(&data::fields(format!("spawn x v={value}").as_bytes())[..], [f] if f.value == value.trim());
        if !alone || value.contains(['\n', '\r', '{', '}', ';']) || value.contains("//") {
            self.note = "값을 한 줄로 적어 주세요.".into();
            return false;
        }
        let each = self.id() > 0;
        let values = if each { self.each(app, name, value) } else { Vec::new() };
        if self.playing && each {
            let ok = values.iter().all(|(id, v)| {
                let r = app.run(format!("do @{id}.{name} = {v};").as_bytes());
                if !r.ok {
                    self.note = show(&r.text);
                }
                r.ok
            });
            if ok {
                self.note = LIVE.into();
            }
            return false;
        }
        if self.playing {
            let what = match self.selected.as_str() {
                "world" => format!("world {name}={value}"),
                "global" => format!("do ${name} = {value};"),
                _ => {
                    self.note = "실행 중에는 바꿀 수 없습니다. 편집으로 돌아가서 바꿔 주세요.".into();
                    return false;
                }
            };
            let r = app.run(what.as_bytes());
            self.note = if r.ok { LIVE.into() } else { show(&r.text) };
            return false;
        }
        self.read(app);
        if each {
            let of = |id| values.iter().filter(|v| v.0 == id).map(|v| (name.to_string(), v.1.clone())).collect();
            return self.write_all(of);
        }
        self.write(placed(&self.text, &self.selected, name, value))
    }

    // What each of the chosen things gets. If they are several, only the parts of `x,y,z` that the person changed are for the others.
    fn each(&self, app: &mut App, name: &str, value: &str) -> Vec<(i64, String)> {
        let value = value.trim();
        let mut now = |id: i64| -> Vec<String> {
            let all = pairs(&show(&app.engine.peek(format!("get @{id}").as_bytes()).text));
            all.iter().find(|a| a.0 == name).map(|a| a.1.split(',').map(String::from).collect()).unwrap_or_default()
        };
        let parts: Vec<&str> = value.split(',').map(str::trim).collect();
        let old = match &self.scrub {
            _ if self.also.is_empty() || parts.len() != 3 => Vec::new(),
            Some((n, was)) if n == name => was.split(',').map(String::from).collect(),
            _ => now(self.id()),
        };
        self.ids().into_iter().map(|id| {
            if id == self.id() || old.len() != 3 {
                return (id, value.to_string());
            }
            let own = now(id);
            let new: Vec<&str> = (0..3).map(|k| if parts[k] == old[k] { &own[k][..] } else { parts[k] }).collect();
            (id, new.join(","))
        }).collect()
    }

    // Shows a value in the game as it stands, without keeping it.
    fn preview(&mut self, app: &mut App, name: &str, value: &str) -> bool {
        let what = match self.selected.as_str() {
            "world" => format!("world {name}={value}"),
            _ if self.id() > 0 => format!("do @{}.{name} = {value};", self.id()),
            _ => return true,
        };
        let r = app.run(what.as_bytes());
        if r.ok {
            rattle_engine::physics::follow(&mut app.engine.world);
        } else {
            self.note = show(&r.text);
        }
        r.ok
    }

    // The commands of what is chosen, each with the place where the thing stands.
    fn text_of(&self, w: &World) -> String {
        let ids = self.ids();
        let mut out = String::new();
        for (id, a, b) in self.spawns.iter().filter(|s| ids.contains(&s.0)) {
            let Ok(i) = usize::try_from(w.index(*id)) else { continue };
            let line = self.text[*a..tail(&self.text, (*a, *b))].to_vec();
            let line = if w.ents[i].p[PARENT] != 0 { line } else { put(&line, (0, line.len()), "pos", &triple(three(&w.ents[i].p[POS..]))) };
            out += &format!("{}\n", show(&line));
        }
        out
    }

    // Adds the things that a text spawns. Whatever else it says is left out.
    fn paste(&mut self, app: &App, text: &str) -> bool {
        self.read(app);
        let text = text.replace("\r\n", "\n").into_bytes();
        let w = &app.engine.world;
        let mut lines: Vec<Vec<u8>> = commands(&text).into_iter().map(|(a, b)| text[a..tail(&text, (a, b))].trim_ascii().to_vec()).filter(|l| l.starts_with(b"spawn ")).collect();
        if lines.is_empty() || app.game.is_empty() {
            self.note = "클립보드에 물체가 없습니다. 물체를 고르고 Ctrl+C를 누르면 복사됩니다.".into();
            return false;
        }
        // Beside what already stands there.
        let place = |l: &Vec<u8>| -> Option<[f64; 3]> {
            let v = data::fields(l).into_iter().rfind(|f| f.name == "pos")?.value;
            let v: Vec<f64> = v.split(',').filter_map(|n| n.trim().parse().ok()).collect();
            v.try_into().ok()
        };
        let taken = |by: f64| lines.iter().filter_map(place).any(|p| {
            w.ents.iter().any(|e| !e.dead && (0..3).all(|k| (real(e.p[POS + k]) - p[k] - if k == 0 { by } else { 0.0 }).abs() < 0.001))
        });
        let by = (0..100).map(f64::from).find(|n| !taken(*n)).unwrap_or(0.0);
        let mut done = String::new();
        for l in &mut lines {
            if let Some((from, to)) = head(l, (0, l.len())).0 {
                let name = show(&l[from..to]);
                if w.named(name.as_bytes()) != 0 || done.contains(&format!("spawn {name} ")) {
                    l.splice(from..to, self.free_name(w, &name, &done).into_bytes());
                }
            }
            if let Some(p) = place(l).filter(|_| by > 0.0) {
                *l = put(l, (0, l.len()), "pos", &triple(add(p, AXIS[0], by)));
            }
            done += if done.is_empty() { "" } else { "\n" };
            done += &show(l);
        }
        let next = w.ents.last().map_or(0, |e| e.id) + 1;
        let ok = self.insert(&done, next);
        if ok {
            self.also = (next + 1..next + lines.len() as i64).collect();
        }
        ok
    }

    // Down, or up, to the highest thing that carries and starts below the middle.
    fn ground(&mut self, app: &mut App) -> bool {
        self.note.clear();
        let ids = self.ids();
        let w = &mut app.engine.world;
        let box_of = |p: &[i64]| {
            let size = three(&p[SIZE..]);
            (three(&p[POS..]), if p[SHAPE_P] >> 16 == 2 { [size[0] / 2.0; 3] } else { size.map(|s| s / 2.0) })
        };
        let mut was = Vec::new();
        let chosen: Vec<usize> = ids.iter().filter_map(|id| usize::try_from(w.index(*id)).ok()).filter(|i| w.ents[*i].p[PARENT] == 0).collect();
        for i in chosen {
            let (at, half) = box_of(&w.ents[i].p);
            let under = w.ents.iter().filter(|e| !e.dead && !ids.contains(&e.id) && e.p[BODY_P] != 0 && e.p[SENSOR] == 0).map(|e| box_of(&e.p));
            let tops = under.filter(|(p, h)| [0, 2].iter().all(|k| (p[*k] - at[*k]).abs() < h[*k] + half[*k] - 0.001)).map(|(p, h)| p[1] + h[1]);
            if let Some(top) = tops.filter(|t| *t <= at[1]).reduce(f64::max) {
                was.push((i, w.ents[i].p.clone()));
                w.ents[i].p[POS + 1] = fixed(top + half[1]);
            }
        }
        if was.is_empty() {
            self.note = "아래에 받쳐 줄 물체가 없습니다. 센서와 부딪히지 않는 물체는 빼고 찾습니다.".into();
            return false;
        }
        rattle_engine::physics::follow(w);
        let tool = std::mem::replace(&mut self.tool, Tool::Move);
        self.pull = Some(Pull { axis: 1, start: 0.0, was, moved: true });
        let ok = self.up(app);
        self.tool = tool;
        ok
    }

    // Another name for a thing, also where the file speaks of it, or other tags for all that are chosen.
    fn call(&mut self, app: &mut App, what: &str, value: &str) -> bool {
        if self.playing {
            self.note = "이름과 태그는 편집으로 돌아가서 바꿔 주세요.".into();
            return false;
        }
        self.read(app);
        let word = |t: &str| t.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') && t.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
        let tags: Vec<String> = value.split([' ', ',']).map(|t| t.trim_start_matches('#').to_string()).filter(|t| !t.is_empty()).collect();
        if if what == "name" { !word(value) } else { !tags.iter().all(|t| word(t)) } {
            self.note = "영문자, 숫자, 밑줄로 적고 숫자로 시작하지 않아야 합니다.".into();
            return false;
        }
        let Some(mut spans) = self.spans() else { return false };
        let mut new = self.text.clone();
        if what == "tags" {
            let w = &app.engine.world;
            let mut stays = false;
            for (id, a, b) in spans {
                // What the prefab gives isn't written again, and can't be taken away here.
                let given = usize::try_from(w.index(id)).ok().map_or(Vec::new(), |i| given(w, i));
                stays |= given.iter().any(|g| !tags.contains(g));
                let own: Vec<String> = tags.iter().filter(|t| !given.contains(t)).cloned().collect();
                new = tagged(&new, (a, b), &own);
            }
            let ok = self.write(new);
            if stays {
                self.note = "원형이 주는 태그는 원형에서만 뺄 수 있습니다.".into();
            }
            return ok;
        }
        spans.retain(|s| s.0 == self.id());
        let (_, a, b) = spans[0];
        if app.engine.world.named(value.as_bytes()) != 0 {
            self.note = format!("{value}라는 물체가 이미 있습니다.");
            return false;
        }
        match head(&new, (a, b)).0 {
            Some((from, to)) => {
                let old = new[from..to].to_vec();
                new.splice(from..to, value.bytes());
                new = renamed(&new, &old, value.as_bytes());
            }
            None => {
                let at = a + new[a..b].windows(5).position(|w| w == b"spawn").unwrap_or(0) + 5;
                new.splice(at..at, format!(" {value}").into_bytes());
            }
        }
        self.write(new)
    }

    fn free_name(&self, w: &World, base: &str, more: &str) -> String {
        let base = base.trim_end_matches(|c: char| c.is_ascii_digit());
        let base = if base.is_empty() { "thing" } else { base };
        (1..).map(|n| format!("{base}{n}")).find(|n| w.named(n.as_bytes()) == 0 && !show(&self.text).contains(&format!(" {n} ")) && !more.contains(&format!(" {n} "))).unwrap()
    }

    fn insert(&mut self, line: &str, id: i64) -> bool {
        // After the last thing, so that ids stay as they were and rules still come last.
        let at = self.spawns.last().map(|s| s.2);
        let new = match at {
            Some(at) => [&self.text[..at], b"\n", line.as_bytes(), &self.text[at..]].concat(),
            None => [&self.text[..], b"\n", line.as_bytes(), b"\n"].concat(),
        };
        let ok = self.write(new);
        if ok {
            self.choose(format!("e{id}"));
        }
        ok
    }

    // Does an edit. True if the file changed and the game has to be opened again.
    pub fn edit(&mut self, app: &mut App, edit: Edit, aspect: f64) -> bool {
        let next = app.engine.world.ents.last().map_or(0, |e| e.id) + 1;
        self.doing = self.name_of(&app.engine.world, &edit);
        match edit {
            Edit::Select(key) => {
                self.choose(key);
                self.note.clear();
            }
            Edit::Also(key) => match key.strip_prefix('e').and_then(|n| n.parse().ok()) {
                Some(id) => self.toggle(id),
                None => self.choose(key),
            },
            Edit::Mark(x, y) => {
                self.band = Some(Band { from: (x, y), to: (x, y), drawn: false, kept: self.ids() });
                let eye = self.eye(app, aspect);
                if let Some(id) = self.at_mouse(&app.engine.world, &eye, aspect, x, y) {
                    self.toggle(id);
                }
            }
            Edit::Grid(on) => self.no_grid = !on,
            Edit::Marks(on) if self.playing => self.marks_play = on,
            Edit::Marks(on) => self.no_marks = !on,
            Edit::Focus => {
                if let Some(i) = self.index(&app.engine.world) {
                    let (at, _, half) = frame_of(&app.engine.world, i);
                    let size = half.iter().fold(0.5f64, |a, b| a.max(*b));
                    let mut v = self.view.unwrap_or_else(|| View::of(&app.engine.world));
                    v.target = at;
                    v.far = size * 5.0;
                    if v.ortho > 0.0 {
                        v.ortho = size * 5.0;
                    }
                    self.view = Some(v);
                }
            }
            Edit::Turn(dx, dy) => self.look(app, |v| v.look_around(dx, dy)),
            Edit::Orbit(dx, dy) => self.look(app, |v| v.turn(dx, dy)),
            Edit::Fly(by) => self.look(app, |v| v.fly(by)),
            Edit::All => {
                let mut ids: Vec<i64> = app.engine.world.ents.iter().filter(|e| !e.dead).map(|e| e.id).collect();
                self.selected = if ids.is_empty() { String::new() } else { format!("e{}", ids.remove(0)) };
                self.also = ids;
            }
            Edit::Zoom(steps) => self.look(app, |v| v.zoom(steps)),
            Edit::Slide(dx, dy) => {
                let eye = self.eye(app, aspect);
                self.look(app, |v| {
                    let deep = if eye.ortho { 1.0 } else { v.far };
                    v.target = add(add(v.target, eye.right, -dx * 2.0 * eye.wide * deep), eye.up, dy * 2.0 * eye.high * deep);
                });
            }
            Edit::Down(x, y) => self.down(app, aspect, x, y),
            Edit::Drag(x, y) => self.drag(app, aspect, x, y),
            Edit::Up => return self.up(app),
            Edit::Undo | Edit::Redo | Edit::Goto(_) | Edit::CameraHere | Edit::Add(_) | Edit::Drop(..) | Edit::Parent(..) | Edit::Copy | Edit::Paste(_) | Edit::Ground | Edit::Remove if self.playing => {
                self.note = "실행 중에는 파일을 바꾸지 않습니다. 편집으로 돌아가서 해 주세요.".into();
            }
            Edit::Undo | Edit::Redo | Edit::Goto(_) if self.unseen(app) => {
                self.note = "그사이 다른 쪽에서 파일을 바꿨습니다. 확인하고 다시 해 주세요.".into();
            }
            Edit::Undo | Edit::Redo => {
                let back = matches!(edit, Edit::Undo);
                let to = if back { self.past.done.checked_sub(1) } else { Some(self.past.done + 1).filter(|n| *n <= self.past.changes.len()) };
                let Some(to) = to else {
                    self.note = if back { "되돌릴 것이 없습니다." } else { "다시 할 것이 없습니다." }.into();
                    return false;
                };
                return self.go(to);
            }
            Edit::Goto(to) => return self.go(to),
            Edit::Add(what) => {
                self.read(app);
                if app.game.is_empty() {
                    return false;
                }
                // Before the camera, on the ground.
                let target = self.view.unwrap_or_else(|| View::of(&app.engine.world)).target.map(f64::round);
                let w = &app.engine.world;
                let line = match what.as_str() {
                    "box" => format!("spawn {} body=static pos={}", self.free_name(w, "box", ""), triple(add(target, AXIS[1], 0.5))),
                    "ball" => format!("spawn {} body=dynamic shape=sphere pos={}", self.free_name(w, "ball", ""), triple(add(target, AXIS[1], 0.5))),
                    "floor" => format!("spawn {} body=static pos={} size=10,1,10", self.free_name(w, "floor", ""), triple(add(target, AXIS[1], -0.5))),
                    prefab => format!("spawn {} from {prefab} pos={}", self.free_name(w, prefab, ""), triple(add(target, AXIS[1], 0.5))),
                };
                return self.insert(&line, next);
            }
            Edit::Use(key) => {
                let (kind, name) = key.split_once(' ').unwrap_or_default();
                let values: &[(&str, &str)] = match kind {
                    "texture" => &[("tex", name), ("color", "0xffffff")],
                    "model" => &[("shape", "model"), ("model", name)],
                    "anim" => &[("anim", name)],
                    "effect" => &[("fx", name)],
                    _ => &[],
                };
                if self.id() == 0 || values.is_empty() {
                    self.note = "먼저 물체를 고르세요. 텍스처, 모델, 애니메이션, 효과를 입힐 수 있습니다.".into();
                    return false;
                }
                if self.playing {
                    for (n, v) in values {
                        self.set(app, n, v);
                    }
                    return false;
                }
                self.read(app);
                let values: Vec<(String, String)> = values.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect();
                return self.write_all(|_| values.clone());
            }
            Edit::Drop(key, x, y) => {
                self.read(app);
                let eye = self.eye(app, aspect);
                let (from, along) = eye.ray(x, y);
                let under = pick(&app.engine.world, &eye, x, y);
                let name = key.strip_prefix("p:").or(key.strip_prefix("model ")).or(key.strip_prefix("effect ").filter(|_| under.is_none()));
                let Some(name) = name else {
                    let Some((_, id)) = under else {
                        self.note = "물체 위에 놓아 주세요.".into();
                        return false;
                    };
                    self.choose(format!("e{id}"));
                    return self.edit(app, Edit::Use(key), aspect);
                };
                // On what is there, or on the ground, or before the eye.
                let ground = Some(-from[1] / along[1]).filter(|t| *t > 0.0 && *t < 500.0);
                let mut at = add(from, along, under.map(|u| u.0).or(ground).unwrap_or(10.0));
                if self.snap {
                    at = [(at[0] * 4.0).round() / 4.0, at[1], (at[2] * 4.0).round() / 4.0];
                }
                let e = &mut app.engine;
                let line = if key.starts_with("p:") {
                    let high = e.world.prefabs.iter().find(|p| p.name == name.as_bytes()).map_or(1.0, |p| real(p.p[SIZE + 1]));
                    format!("spawn {} from {name} pos={}", self.free_name(&e.world, name, ""), triple(add(at, AXIS[1], high / 2.0)))
                } else if key.starts_with("effect ") {
                    format!("spawn {} shape=none fx={name} pos={}", self.free_name(&e.world, name, ""), triple(at))
                } else {
                    let Some(slot) = e.world.assets.iter().find(|a| a.name == name.as_bytes()).map(|a| a.slot) else { return false };
                    let m = &e.bank.models[slot];
                    let Ok(all) = rig::stand(&mut e.world, m, None, 0) else { return false };
                    let (lo, hi) = rig::bounds(m, &all);
                    let size = [0, 1, 2].map(|k| real(hi[k] - lo[k]).max(0.05));
                    let pos = triple(add(at, AXIS[1], -real(lo[1])));
                    format!("spawn {} shape=model model={name} body=static pos={pos} size={} color=0xffffff", self.free_name(&e.world, name, ""), triple(size))
                };
                return self.insert(&line, next);
            }
            Edit::Parent(child, parent) => return self.parent(app, &child, &parent),
            Edit::CameraHere => {
                self.read(app);
                let Some(v) = self.view.filter(|_| !app.game.is_empty()) else { return false };
                let w = &mut app.engine.world;
                let old = v.enter(w);
                let new = std::mem::replace(&mut w.settings, old);
                let mut text = self.text.clone();
                for (name, at) in [("cam", CAM), ("look", LOOK)] {
                    text = placed(&text, "world", name, &triple(three(&new[at..])));
                }
                if new[ORTHO] != w.settings[ORTHO] {
                    text = placed(&text, "world", "ortho", &number(real(new[ORTHO])));
                }
                if self.write(text) {
                    self.view = None;
                    return true;
                }
            }
            Edit::Scrub(name, value) => {
                if self.scrub.as_ref().is_none_or(|s| s.0 != name) {
                    self.read(app);
                    let was = self.props(app).into_iter().find(|p| p.name == name).map(|p| p.value).unwrap_or_default();
                    self.scrub = Some((name.clone(), was));
                }
                self.note.clear();
                self.preview(app, &name, &value);
            }
            Edit::Set(name, value) => {
                let done = self.set(app, &name, &value);
                if let Some((n, was)) = self.scrub.take().filter(|_| !done && !self.playing) {
                    let why = std::mem::take(&mut self.note);
                    self.preview(app, &n, &was);
                    self.note = why;
                }
                return done;
            }
            Edit::Paste(text) => return self.paste(app, &text),
            Edit::Ground => return self.ground(app),
            Edit::Tool(t) => self.tool = t,
            Edit::Snap(on) => self.snap = on,
            Edit::GameCamera => self.view = None,
            Edit::Copy => {
                self.read(app);
                let Some(mut spans) = self.spans() else { return false };
                spans.reverse();
                let w = &app.engine.world;
                let mut lines = String::new();
                for (id, a, b) in &spans {
                    let Ok(i) = usize::try_from(w.index(*id)) else { return false };
                    let e = &w.ents[i];
                    let mut line = self.text[*a..tail(&self.text, (*a, *b))].to_vec();
                    if let Some((from, to)) = head(&line, (0, line.len())).0 {
                        line.splice(from..to, self.free_name(w, &show(&e.name), &lines).into_bytes());
                    }
                    let (what, at) = if e.p[PARENT] != 0 { ("off", OFF) } else { ("pos", POS) };
                    let whole = (0, line.len());
                    lines += if lines.is_empty() { "" } else { "\n" };
                    lines += &show(&put(&line, whole, what, &triple(add(three(&e.p[at..]), AXIS[0], 1.0))));
                }
                let ok = self.insert(&lines, next);
                if ok {
                    self.also = (next + 1..next + spans.len() as i64).collect();
                }
                return ok;
            }
            Edit::Remove => {
                self.read(app);
                let Some(spans) = self.spans() else { return false };
                let mut new = self.text.clone();
                for (_, a, b) in spans {
                    new.drain(a..(b + 1).min(new.len()));
                }
                if self.write(new) {
                    self.choose(String::new());
                    return true;
                }
                if !self.note.is_empty() {
                    self.note = format!("다른 곳에서 쓰는 물체라 지우지 않았습니다.\n{}", self.note);
                }
            }
        }
        false
    }

    // A running game looks through its own camera.
    fn look(&mut self, app: &App, change: impl FnOnce(&mut View)) {
        if self.playing {
            return;
        }
        let mut v = self.view.unwrap_or_else(|| View::of(&app.engine.world));
        change(&mut v);
        self.view = Some(v);
    }

    fn eye(&self, app: &mut App, aspect: f64) -> Eye {
        let w = &mut app.engine.world;
        match &self.view {
            Some(v) if !self.playing => {
                let old = v.enter(w);
                let eye = Eye::of(&w.settings, aspect);
                w.settings = old;
                eye
            }
            _ => Eye::of(&w.settings, aspect),
        }
    }

    // ---- the mouse ----

    fn down(&mut self, app: &mut App, aspect: f64, x: f64, y: f64) {
        self.note.clear();
        self.band = None;
        let eye = self.eye(app, aspect);
        let w = &app.engine.world;
        if let (Some(i), false, false) = (self.index(w), self.tool == Tool::Select, self.playing) {
            // The handle that is nearest to the mouse.
            let at = three(&w.ents[i].p[POS..]);
            let long = eye.tenth(at) * 1.6;
            let mut best = (0.025, None);
            for (k, axis) in AXIS.iter().enumerate() {
                if let (Some(a), Some(b)) = (eye.place(at), eye.place(add(at, *axis, long))) {
                    let (ax, ay, bx, by) = ((x - a.0) * aspect, y - a.1, (b.0 - a.0) * aspect, b.1 - a.1);
                    let n = bx * bx + by * by;
                    let t = if n > 0.0 { ((ax * bx + ay * by) / n).clamp(0.15, 1.1) } else { 0.15 };
                    let d = ((ax - bx * t).powi(2) + (ay - by * t).powi(2)).sqrt();
                    if n > 0.0004 && d < best.0 {
                        best = (d, Some(k));
                    }
                }
            }
            if let Some(axis) = best.1 {
                let start = if self.tool == Tool::Turn { x * aspect - y } else { along(&eye, at, axis, x, y) };
                let was = self.ids().into_iter().filter_map(|id| usize::try_from(w.index(id)).ok()).map(|i| (i, w.ents[i].p.clone())).collect();
                self.pull = Some(Pull { axis, start, was, moved: false });
                return;
            }
        }
        let key = match self.at_mouse(w, &eye, aspect, x, y) {
            Some(id) => format!("e{id}"),
            None => String::new(),
        };
        // The game's camera belongs to the world's settings.
        let game = (self.marks() && self.view.is_some() && !self.playing).then(|| eye.place(Eye::of(&w.settings, aspect).at)).flatten();
        let camera = game.is_some_and(|(a, b)| ((a - x) * aspect).hypot(b - y) < 0.03);
        self.choose(if camera { "world".into() } else { key });
        self.band = Some(Band { from: (x, y), to: (x, y), drawn: false, kept: Vec::new() }).filter(|_| !self.playing);
    }

    // The thing under the mouse. The mark of a hidden one comes before what is behind it.
    fn at_mouse(&self, w: &World, eye: &Eye, aspect: f64, x: f64, y: f64) -> Option<i64> {
        let mark = if self.marks() { marked(w, eye, aspect, x, y) } else { None };
        mark.or_else(|| pick(w, eye, x, y).map(|p| p.1))
    }

    // Chooses what is whole in the box, so that the floor under it isn't.
    fn surround(&mut self, app: &mut App, aspect: f64, x: f64, y: f64) {
        let eye = self.eye(app, aspect);
        let Some(band) = &mut self.band else { return };
        band.to = (x, y);
        band.drawn |= ((x - band.from.0) * aspect).hypot(y - band.from.1) > 0.015;
        if !band.drawn {
            return;
        }
        let w = &app.engine.world;
        let within = |a: f64, b: f64, v: f64| a.min(b) <= v && v <= a.max(b);
        let marks = !self.no_marks;
        let inside = |b: &Boxed| corners(&b.1).iter().all(|c| eye.place(*c).is_some_and(|p| within(band.from.0, x, p.0) && within(band.from.1, y, p.1)));
        let mut ids: Vec<i64> = (0..w.ents.len()).filter(|i| !w.ents[*i].dead && (marks || is_seen(&w.ents[*i].p))).map(|i| (i, frame_of(w, i))).filter(inside).map(|b| w.ents[b.0].id).collect();
        ids.retain(|id| !band.kept.contains(id));
        ids.splice(0..0, band.kept.iter().copied());
        self.selected = ids.first().map_or(String::new(), |id| format!("e{id}"));
        self.also = ids.drain(1.min(ids.len())..).collect();
    }

    // Makes a thing follow another one, or none, and leaves it where it is.
    fn parent(&mut self, app: &mut App, child: &str, parent: &str) -> bool {
        self.note.clear();
        self.read(app);
        let id_of = |key: &str| key.strip_prefix('e').and_then(|n| n.parse::<i64>().ok()).unwrap_or(0);
        let (child, parent) = (id_of(child), id_of(parent));
        let w = &app.engine.world;
        let (Ok(i), up) = (usize::try_from(w.index(child)), usize::try_from(w.index(parent)).ok()) else { return false };
        let now = w.ents[i].p[PARENT] >> 16;
        if child == parent || now == parent {
            return false;
        }
        let follows = |id: i64, whom: i64| {
            let mut at = id;
            while at != 0 && at != whom {
                at = usize::try_from(w.index(at)).map_or(0, |k| w.ents[k].p[PARENT] >> 16);
            }
            at == whom
        };
        if parent != 0 && follows(parent, child) {
            self.note = "자기 자식을 부모로 삼을 수는 없습니다.".into();
            return false;
        }
        let Some(span) = self.spawns.iter().find(|s| s.0 == child).copied() else {
            self.note = "게임 파일에 없는 물체입니다. Custom 폴더나 규칙이 만든 것입니다.".into();
            return false;
        };
        let mut line = self.text[span.1..span.2].to_vec();
        for name in ["parent", "off"] {
            line = without(&line, name);
        }
        let whole = |line: &Vec<u8>| (0, line.len());
        if let Some(j) = up {
            if w.ents[j].name.is_empty() {
                self.note = "부모가 될 물체에 먼저 이름을 지어 주세요. 속성 맨 위에 있습니다.".into();
                return false;
            }
            line = put(&line, whole(&line), "parent", &format!("@{}", show(&w.ents[j].name)));
            line = put(&line, whole(&line), "off", &triple(offset(&w.ents[i].p, &w.ents[j].p)));
        } else {
            line = without(&line, "pos");
            line = put(&line, whole(&line), "pos", &triple(three(&w.ents[i].p[POS..])));
        }
        // A parent has to come first in the file. If it doesn't, the child goes behind it, with those that follow the child.
        let order: Vec<i64> = self.spawns.iter().map(|s| s.0).collect();
        let place = |id: i64| order.iter().position(|o| *o == id);
        let late = place(parent).filter(|at| Some(*at) > place(child));
        let moved = |id: i64| late.is_some() && follows(id, child) && place(id) < late;
        let of = |s: &Spawn| if s.0 == child { line.clone() } else { self.text[s.1..s.2].to_vec() };
        let (mut new, mut at, mut after) = (Vec::new(), 0, Vec::new());
        for s in &self.spawns {
            new.extend_from_slice(&self.text[at..s.1]);
            if moved(s.0) {
                at = (s.2 + 1).min(self.text.len());
                continue;
            }
            new.extend(of(s));
            after.push(s.0);
            at = s.2;
            if s.0 == parent {
                for m in self.spawns.iter().filter(|m| moved(m.0)) {
                    new.push(b'\n');
                    new.extend(of(m));
                    after.push(m.0);
                }
            }
        }
        new.extend_from_slice(&self.text[at..]);
        // The ids go by the order in the file.
        let id = after.iter().position(|a| *a == child).map_or(child, |k| order[k]);
        let ok = self.write(new);
        if ok {
            self.choose(format!("e{id}"));
        }
        ok
    }

    fn drag(&mut self, app: &mut App, aspect: f64, x: f64, y: f64) {
        if self.band.is_some() {
            return self.surround(app, aspect, x, y);
        }
        let eye = self.eye(app, aspect);
        let w = &mut app.engine.world;
        let Some(pull) = &mut self.pull else { return };
        let Some((_, first)) = pull.was.first() else { return };
        let (axis, at) = (pull.axis, three(&first[POS..]));
        let round = |v: f64, step: f64| if self.snap { (v / step).round() * step } else { v };
        pull.moved = true;
        // The first one goes to its place, and the others as far as it went.
        let by = match self.tool {
            Tool::Move => round(at[axis] + along(&eye, at, axis, x, y) - pull.start, 0.25) - at[axis],
            Tool::Size => round(real(first[SIZE + axis]) + (along(&eye, at, axis, x, y) - pull.start) * 2.0, 0.25) - real(first[SIZE + axis]),
            _ => round(real(first[[PITCH, YAW, ROLL][axis]]) + (x * aspect - y - pull.start) * 180.0, 15.0) - real(first[[PITCH, YAW, ROLL][axis]]),
        };
        for (i, was) in &pull.was {
            let p = &mut w.ents[*i].p;
            match self.tool {
                Tool::Move => p[POS + axis] = fixed(real(was[POS + axis]) + by),
                Tool::Size if was[SHAPE_P] >> 16 == 2 => p[SIZE..SIZE + 3].fill(fixed((real(was[SIZE]) + by).max(0.05))),
                Tool::Size => p[SIZE + axis] = fixed((real(was[SIZE + axis]) + by).max(0.05)),
                _ => p[[PITCH, YAW, ROLL][axis]] = fixed(real(was[[PITCH, YAW, ROLL][axis]]) + by),
            }
        }
        // Children come along. One that is dragged itself has a new place next to its parent.
        for (i, _) in &pull.was {
            if let (Tool::Move, Ok(j)) = (self.tool, usize::try_from(w.index(w.ents[*i].p[PARENT] >> 16))) {
                let off = offset(&w.ents[*i].p, &w.ents[j].p).map(fixed);
                w.ents[*i].p[OFF..OFF + 3].copy_from_slice(&off);
            }
        }
        rattle_engine::physics::follow(w);
    }

    // Lets go: what was dragged goes into the file.
    fn up(&mut self, app: &mut App) -> bool {
        self.band = None;
        let Some(pull) = self.pull.take() else { return false };
        if !pull.moved {
            return false;
        }
        let ents = &mut app.engine.world.ents;
        let mut values: Vec<(i64, (String, String))> = Vec::new();
        for (i, _) in &pull.was {
            let p = &ents[*i].p;
            let turn = [PITCH, YAW, ROLL][pull.axis];
            let (name, value) = match self.tool {
                // A child keeps its place by its offset, not by its position.
                Tool::Move if p[PARENT] != 0 => ("off", triple(three(&p[OFF..]))),
                Tool::Move => ("pos", triple(three(&p[POS..]))),
                Tool::Size => ("size", triple(three(&p[SIZE..]))),
                _ => (["pitch", "yaw", "roll"][pull.axis], number(real(p[turn]))),
            };
            values.push((ents[*i].id, (name.into(), value)));
        }
        self.read(app);
        if self.write_all(|id| values.iter().filter(|v| v.0 == id).map(|v| v.1.clone()).collect()) {
            return true;
        }
        for (i, was) in pull.was {
            app.engine.world.ents[i].p = was;
        }
        rattle_engine::physics::follow(&mut app.engine.world);
        false
    }

    // ---- what the windows show ----

    // The box around what is selected, and the handles of the tool. The world is seen as the picture was drawn, and `game` are its own settings.
    pub fn paint(&self, w: &World, game: &[i64], frame: &mut Frame) {
        let aspect = frame.width as f64 / frame.height as f64;
        let eye = Eye::of(&w.settings, aspect);
        if !self.no_grid && !self.playing {
            grid(w, &eye, &View::of(w), frame);
        }
        if self.marks() {
            marks(w, &eye, &self.ids(), self.playing, frame);
            if self.view.is_some() && !self.playing {
                let (at, frames, top) = camera(&eye, &Eye::of(game, aspect));
                let rgb = if self.selected == "world" { [255, 170, 40] } else { [255; 3] };
                let edges = (0..4).flat_map(|k| [(at, frames[k]), (frames[k], frames[(k + 1) % 4])]).chain((0..3).map(|k| (top[k], top[(k + 1) % 3])));
                for (a, b) in edges {
                    if let (Some(a), Some(b)) = (eye.place(a), eye.place(b)) {
                        line(frame, a, b, rgb, 1);
                    }
                }
            }
        }
        if let Some(b) = self.band.as_ref().filter(|b| b.drawn) {
            let ((ax, ay), (bx, by)) = (b.from, b.to);
            for (p, q) in [((ax, ay), (bx, ay)), ((bx, ay), (bx, by)), ((bx, by), (ax, by)), ((ax, by), (ax, ay))] {
                line(frame, p, q, [255; 3], 1);
            }
        }
        let Some(i) = self.index(w) else { return };
        for id in self.ids().into_iter().rev() {
            let Ok(k) = usize::try_from(w.index(id)) else { continue };
            frame_lines(frame, &eye, &corners(&frame_of(w, k)), if k == i { [255, 170, 40] } else { [255, 225, 150] }, 1.0);
        }
        let at = three(&w.ents[i].p[POS..]);
        if self.tool == Tool::Select || self.playing {
            return;
        }
        let long = eye.tenth(at) * 1.6;
        for (k, axis) in AXIS.iter().enumerate() {
            let tip = add(at, *axis, long);
            let (Some(a), Some(b)) = (eye.place(at), eye.place(tip)) else { continue };
            let bright = self.pull.as_ref().is_some_and(|p| p.axis == k);
            let rgb = if bright { [255, 255, 120] } else { PAINT[k] };
            line(frame, a, b, rgb, 2);
            // An arrow for moving, a cross for turning, a block for size.
            let (side, other) = (AXIS[(k + 1) % 3], AXIS[(k + 2) % 3]);
            for s in [side, other] {
                for sign in [-0.08, 0.08] {
                    let ends = match self.tool {
                        Tool::Move => (add(add(tip, *axis, -0.2 * long), s, sign * long), tip),
                        Tool::Size => (add(tip, s, sign * long), add(add(tip, s, sign * long), *axis, -0.12 * long)),
                        _ => (add(tip, s, sign * 1.5 * long), tip),
                    };
                    if let (Some(a), Some(b)) = (eye.place(ends.0), eye.place(ends.1)) {
                        line(frame, a, b, rgb, 2);
                    }
                }
            }
        }
    }

    pub fn scene(&mut self, app: &mut App) -> Scene {
        self.read(app);
        let there = |id: i64| app.engine.world.index(id) >= 0;
        self.also.retain(|id| there(*id));
        if self.id() > 0 && !there(self.id()) {
            self.choose(String::new());
        }
        let w = &app.engine.world;
        let row = |key: &str, label: &str, depth| Row { key: key.into(), label: label.into(), depth };
        let mut rows = vec![row("world", "세계 설정", 0)];
        if !w.globals.is_empty() {
            rows.push(row("global", "게임 값", 0));
        }
        if !w.vars.is_empty() {
            rows.push(row("var", "물체마다 갖는 값", 0));
        }
        let prefabs: Vec<String> = w.prefabs.iter().map(|p| show(&p.name)).collect();
        if !prefabs.is_empty() {
            rows.push(row("", "원형", 0));
            rows.extend(prefabs.iter().map(|p| row(&format!("p:{p}"), p, 1)));
        }
        rows.push(row("", &format!("물체 ({})", w.ents.iter().filter(|e| !e.dead).count()), 0));
        // Children under their parents.
        let mut order: Vec<(i64, usize)> = w.ents.iter().enumerate().filter(|(_, e)| !e.dead).map(|(i, e)| (e.p[PARENT] >> 16, i)).collect();
        order.sort_unstable();
        fn below(w: &World, order: &[(i64, usize)], parent: i64, depth: i32, rows: &mut Vec<Row>) {
            let from = order.partition_point(|o| o.0 < parent);
            for e in order[from..].iter().take_while(|o| o.0 == parent).map(|o| &w.ents[o.1]) {
                rows.push(Row { key: format!("e{}", e.id), label: label(w, e), depth });
                if depth < 16 {
                    below(w, order, e.id, depth + 1, rows);
                }
            }
        }
        below(w, &order, 0, 1, &mut rows);
        let title = rows.iter().find(|r| r.key == self.selected && !r.key.is_empty()).map(|r| r.label.clone()).unwrap_or_default();
        let title = if self.also.is_empty() { title } else { format!("{title} 외 {}개", self.also.len()) };
        let marked = if self.id() > 0 { self.ids().iter().map(|i| format!("e{i}")).collect() } else { vec![self.selected.clone()] };
        let first = Row { key: "0".into(), label: "처음".into(), depth: 0 };
        let past = [first].into_iter().chain(self.past.changes.iter().enumerate().map(|(i, c)| Row { key: (i + 1).to_string(), label: c.what.clone(), depth: 0 })).collect();
        let text = self.text_of(w);
        let props = self.props(app);
        let news = self.past.done.checked_sub(1).map_or(String::new(), |i| self.past.changes[i].news.clone());
        Scene {
            rows, marked, grid: !self.no_grid, marks: self.marks(), title, props, prefabs, assets: crate::assets::rows(app), selected: self.selected.clone(), playing: self.playing, undo: self.past.done > 0, redo: self.past.done < self.past.changes.len(),
            past: if app.game.is_empty() { Vec::new() } else { past }, done: self.past.done, news, text,
            tool: self.tool, snap: self.snap, free: self.view.is_some() && !self.playing, note: self.note.clone(),
        }
    }

    fn props(&self, app: &mut App) -> Vec<PropRow> {
        let plain = |group, name: String, value: String, own| PropRow { group, name, value, own };
        if self.id() > 0 {
            let own: Vec<String> = self.span().map(|(a, b)| data::fields(&self.text[a..b])).unwrap_or_default().into_iter()
                .map(|f| f.name.split('.').next().unwrap_or_default().to_string()).collect();
            let all = pairs(&show(&app.engine.peek(format!("get @{}", self.id()).as_bytes()).text));
            let w = &app.engine.world;
            let mut out = Vec::new();
            if let Some(i) = self.index(w) {
                out.push(plain("이름", "name".into(), show(&w.ents[i].name), !w.ents[i].name.is_empty()));
                let tags = tags_of(w, w.ents[i].tags);
                out.push(plain("이름", "tags".into(), tags.join(" "), tags.len() > given(w, i).len()));
            }
            for (group, names) in GROUPS {
                for name in names {
                    if let Some((n, v)) = all.iter().find(|a| a.0 == *name) {
                        out.push(plain(group, n.clone(), v.clone(), own.contains(n)));
                    }
                }
            }
            for (n, v) in all {
                if !HIDDEN.contains(&n.as_str()) && !GROUPS.iter().any(|g| g.1.contains(&n.as_str())) {
                    out.push(plain("게임이 만든 값", n.clone(), v, own.contains(&n)));
                }
            }
            return out;
        }
        let fields = fields_of(&self.text, &self.selected);
        if self.selected == "world" {
            let own = |n: &str| fields.iter().any(|f| f.name.split('.').next() == Some(n));
            return pairs(&show(&app.engine.peek(b"world").text)).into_iter().map(|(n, v)| plain("세계 설정", n.clone(), v, own(&n))).collect();
        }
        if self.selected == "global" && self.playing {
            let w = &app.engine.world;
            return w.globals.iter().map(|g| plain("지금 값", show(&g.name), number(real(g.value)), true)).collect();
        }
        let group = if self.selected.starts_with("p:") { "원형에 적힌 값" } else { "파일에 적힌 값" };
        if self.selected.is_empty() { Vec::new() } else { fields.into_iter().map(|f| plain(group, f.name, f.value, true)).collect() }
    }
}

fn tags_of(w: &World, tags: u64) -> Vec<String> {
    (0..w.tags.len()).filter(|t| tags >> t & 1 == 1).map(|t| show(&w.tags[t])).collect()
}

// The tags that a thing has from its prefab.
fn given(w: &World, i: usize) -> Vec<String> {
    usize::try_from(w.ents[i].prefab).ok().and_then(|p| w.prefabs.get(p)).map(|p| tags_of(w, p.tags)).unwrap_or_default()
}

fn label(w: &World, e: &rattle_engine::world::Entity) -> String {
    let prefab = usize::try_from(e.prefab).ok().and_then(|i| w.prefabs.get(i)).map(|p| show(&p.name));
    let tag = (0..w.tags.len()).find(|t| e.tags >> t & 1 == 1).map(|t| format!("#{}", show(&w.tags[t])));
    match (e.name.is_empty(), prefab, tag) {
        (false, Some(p), _) => format!("{} ({p})", show(&e.name)),
        (false, None, _) => show(&e.name),
        (true, Some(p), _) => format!("{p} {}", e.id),
        (true, None, Some(t)) => format!("{t} {}", e.id),
        _ => format!("물체 {}", e.id),
    }
}

// How far along an axis through `at` the mouse is: where the axis comes nearest to the ray.
fn along(eye: &Eye, at: [f64; 3], axis: usize, x: f64, y: f64) -> f64 {
    let (from, ray) = eye.ray(x, y);
    let (a, d) = (AXIS[axis], add(from, at, -1.0));
    let b = dot(a, ray);
    let n = 1.0 - b * b;
    if n < 0.001 { 0.0 } else { (dot(d, a) - b * dot(d, ray)) / n }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bench {
        app: App,
        ed: Editor,
        path: String,
    }

    const TEXT: &str = "// a game\nvar hp=3\nglobal score=0\nprefab ball #ball shape=sphere size=1,1,1 color=0xff0000\n\
spawn floor body=static pos=0,-0.5,0 size=10,1,10 // the ground\nspawn b from ball pos=0,1,0\nspawn #x pos=3,1,0\nworld cam=0,1,10 look=0,1,0\n\
rule r on tick #ball { self.hp = @b.hp; }\n";

    impl Bench {
        fn new(name: &str) -> Bench {
            let path = std::env::temp_dir().join(format!("rattle-edit-{name}-{}.rw", std::process::id())).to_string_lossy().into_owned();
            std::fs::write(&path, TEXT).unwrap();
            let mut b = Bench { app: App::new(), ed: Editor::default(), path };
            b.open();
            b
        }

        fn open(&mut self) {
            assert!(self.app.run(format!("open {}", self.path).as_bytes()).ok);
        }

        fn go(&mut self, edit: Edit) -> bool {
            let changed = self.ed.edit(&mut self.app, edit, 1.0);
            if changed {
                self.open();
            }
            changed
        }

        fn text(&self) -> String {
            std::fs::read_to_string(&self.path).unwrap()
        }

        fn has(&mut self, name: &str) -> String {
            self.ed.scene(&mut self.app).props.iter().find(|p| p.name == name).map(|p| p.value.clone()).unwrap_or_default()
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    #[test]
    fn lists_and_sets() {
        let mut b = Bench::new("list");
        let s = b.ed.scene(&mut b.app);
        let labels: Vec<&str> = s.rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["세계 설정", "게임 값", "물체마다 갖는 값", "원형", "ball", "물체 (3)", "floor", "b (ball)", "#x 3"]);
        b.go(Edit::Select("e1".into()));
        assert_eq!((b.has("pos"), b.has("body"), b.has("hp")), ("0,-0.5,0".into(), "static".into(), "3".into()));
        // One that is there is replaced; one that isn't goes before the comment.
        assert!(b.go(Edit::Set("pos".into(), "0,-1,0".into())) && b.go(Edit::Set("bounce".into(), "0.5".into())));
        assert!(b.text().contains("spawn floor body=static pos=0,-1,0 size=10,1,10 bounce=0.5 // the ground"), "{}", b.text());
        for bad in ["9", "1 mass=2", "zz", "", "1;", "1 // x", "1\n2", "\"", "1 }", "1,2"] {
            assert!(!b.go(Edit::Set("bounce".into(), bad.into())), "{bad}");
            assert!(!b.ed.note.is_empty());
        }
        // Undo and redo, up to the ends.
        assert!(b.go(Edit::Undo) && b.go(Edit::Undo) && !b.go(Edit::Undo));
        assert_eq!(b.text(), TEXT);
        assert!(b.go(Edit::Redo) && b.go(Edit::Redo) && !b.go(Edit::Redo));
        assert!(b.text().contains("bounce=0.5"));
        // What isn't an entity.
        b.go(Edit::Select("world".into()));
        assert_eq!((b.has("cam"), b.has("fov")), ("0,1,10".into(), "60".into()));
        assert!(b.go(Edit::Set("fov".into(), "40".into())) && b.text().contains("look=0,1,0 fov=40\n"));
        b.go(Edit::Select("p:ball".into()));
        assert!(b.go(Edit::Set("color".into(), "0x00ff00".into())) && b.go(Edit::Set("mass".into(), "2".into())));
        assert!(b.text().contains("size=1,1,1 color=0x00ff00 mass=2\n"));
        b.go(Edit::Select("global".into()));
        assert!(b.go(Edit::Set("score".into(), "7".into())) && b.text().contains("global score=7\n"));
        // Someone else's change isn't lost.
        std::fs::write(&b.path, TEXT).unwrap();
        assert!(!b.go(Edit::Undo) && b.text() == TEXT);
    }

    #[test]
    fn adds_copies_and_removes() {
        let mut b = Bench::new("add");
        assert!(b.go(Edit::Add("box".into())) && b.ed.selected == "e4");
        assert!(b.text().contains("spawn #x pos=3,1,0\nspawn box1 body=static pos=0,1.5,0\nworld"), "{}", b.text());
        assert!(b.go(Edit::Add("ball".into())) && b.go(Edit::Copy) && b.ed.selected == "e6");
        assert!(b.text().contains("spawn ball2 body=dynamic shape=sphere pos=1,1.5,0\n"), "{}", b.text());
        assert!(b.go(Edit::Remove) && !b.text().contains("ball2") && b.ed.selected.is_empty());
        // The rule needs @b.
        b.go(Edit::Select("e2".into()));
        assert!(!b.go(Edit::Remove) || b.app.run(b"check").ok);
        // Things put on an asset, in one step each.
        std::fs::write(&b.path, "model m { body size=1,1,1; }\ntexture t 16 { color = 0xff0000; }\nspawn a shape=box // one\n").unwrap();
        b.open();
        b.ed.scene(&mut b.app);
        b.go(Edit::Select("e1".into()));
        assert!(b.go(Edit::Use("model m".into())) && b.go(Edit::Use("texture t".into())) && !b.go(Edit::Use("sound s".into())));
        assert!(b.text().ends_with("spawn a shape=model model=m tex=t color=0xffffff // one\n"), "{}", b.text());
        std::fs::write(&b.path, TEXT.to_owned() + "spawn box1 body=static pos=0,1.5,0\nspawn ball1\n").unwrap();
        b.open();
        // Someone else's change moves the ids. The next edit doesn't hit another thing.
        b.go(Edit::Select("e4".into()));
        b.ed.scene(&mut b.app);
        std::fs::write(&b.path, b.text().replace("spawn floor", "spawn wall\nspawn floor")).unwrap();
        b.go(Edit::Set("mass".into(), "9".into()));
        assert!(b.ed.stale && b.ed.selected.is_empty() && !b.text().contains("mass=9"), "{}", b.text());
        b.open();
        let theirs = b.text();
        assert!(b.go(Edit::Undo) && !b.text().contains("wall") && b.go(Edit::Redo) && b.text() == theirs);
        std::fs::write(&b.path, TEXT).unwrap();
        b.open();
        b.ed.scene(&mut b.app);
        b.go(Edit::Select("e1".into()));
        assert!(b.go(Edit::Copy) && b.text().contains("spawn floor1 body=static pos=1,-0.5,0 size=10,1,10\n"), "{}", b.text());
    }

    #[test]
    fn picks_and_drags() {
        let mut b = Bench::new("drag");
        b.go(Edit::Down(0.5, 0.5));
        assert_eq!(b.ed.selected, "e2");
        b.go(Edit::Up);
        b.go(Edit::Down(0.5, 0.02));
        assert_eq!(b.ed.selected, "", "the sky");
        b.go(Edit::Select("e2".into()));
        b.go(Edit::Tool(Tool::Move));
        b.go(Edit::Snap(true));
        // The x handle goes right from the middle.
        b.go(Edit::Down(0.56, 0.5));
        b.go(Edit::Drag(0.66, 0.5));
        assert!(b.text() == TEXT, "not before it is let go");
        assert!(b.go(Edit::Up));
        assert!(b.text().contains("spawn b from ball pos=1.25,1,0\n"), "{}", b.text());
        // A frame has the box around it, and the picture's camera is the one of `view`.
        b.go(Edit::Focus);
        b.go(Edit::Orbit(0.1, 0.1));
        b.go(Edit::Zoom(-1.0));
        let v = b.ed.view.unwrap();
        assert!((v.target[0] - 1.25).abs() < 0.001 && v.far > 2.5);
        let old = v.enter(&mut b.app.engine.world);
        let eye = Eye::of(&b.app.engine.world.settings, 1.0);
        let mid = eye.place([1.25, 1.0, 0.0]).unwrap();
        assert!((mid.0 - 0.5).abs() < 0.001 && (mid.1 - 0.5).abs() < 0.001, "{mid:?}");
        let mut f = Frame { width: 64, height: 64, bgr: vec![0; 64 * 64 * 3] };
        b.ed.paint(&b.app.engine.world, &b.app.engine.world.settings, &mut f);
        assert!(f.bgr.chunks(3).filter(|p| *p == [40, 170, 255]).count() > 60);
        b.app.engine.world.settings = old;
        // The ray through a place comes back to that place.
        let (from, d) = eye.ray(0.3, 0.8);
        let p = eye.place(add(from, d, 7.0)).unwrap();
        assert!((p.0 - 0.3).abs() < 1e-6 && (p.1 - 0.8).abs() < 1e-6);
        b.go(Edit::Tool(Tool::Turn));
        b.go(Edit::GameCamera);
        b.go(Edit::Down(0.625, 0.44));
        assert!(b.ed.pull.is_some());
        b.go(Edit::Drag(0.725, 0.44));
        assert!(b.go(Edit::Up) && b.text().contains("yaw=15"), "{}", b.text());
    }

    #[test]
    fn several_at_once() {
        let mut b = Bench::new("several");
        b.go(Edit::Select("e3".into()));
        b.go(Edit::Also("e2".into()));
        assert_eq!(b.ed.scene(&mut b.app).marked, ["e2", "e3"]);
        // Only the part that was changed is for both.
        assert!(b.go(Edit::Set("pos".into(), "0,2,0".into())) && b.go(Edit::Set("mass".into(), "4".into())));
        assert!(b.text().contains("spawn b from ball pos=0,2,0 mass=4\nspawn #x pos=3,2,0 mass=4\n"), "{}", b.text());
        assert!(b.go(Edit::Undo) && b.go(Edit::Undo) && b.text() == TEXT);
        // Dragged as one.
        b.go(Edit::Tool(Tool::Move));
        b.go(Edit::Snap(true));
        b.go(Edit::Down(0.56, 0.5));
        b.go(Edit::Drag(0.66, 0.5));
        assert!(b.go(Edit::Up) && b.text().contains("ball pos=1.25,1,0\nspawn #x pos=4.25,1,0\n"), "{}", b.text());
        assert!(b.go(Edit::Copy) && b.text().contains("spawn b1 from ball pos=2.25,1,0\nspawn #x pos=5.25,1,0\n"), "{}", b.text());
        assert_eq!(b.ed.scene(&mut b.app).marked.len(), 2);
        assert!(b.go(Edit::Remove) && !b.text().contains("b1") && b.ed.scene(&mut b.app).rows.last().unwrap().key == "e3");
        // Out again, by the mouse.
        b.go(Edit::Undo);
        b.go(Edit::Select("e3".into()));
        b.go(Edit::Also("e1".into()));
        b.go(Edit::Also("e1".into()));
        assert_eq!(b.ed.ids(), [3]);
        b.go(Edit::Also("e3".into()));
        assert!(b.ed.selected.is_empty());
        b.go(Edit::Mark(0.62, 0.5));
        assert_eq!(b.ed.ids(), [2]);
    }

    #[test]
    fn chooses_by_a_box() {
        let mut b = Bench::new("band");
        // Both things, but not the floor that is only partly in it.
        b.go(Edit::Down(0.35, 0.2));
        b.go(Edit::Drag(0.352, 0.2));
        assert!(b.ed.looks().7.0 < 0.0, "too short to be meant");
        b.go(Edit::Drag(0.95, 0.75));
        assert_eq!(b.ed.scene(&mut b.app).marked, ["e2", "e3"]);
        let mut f = Frame { width: 64, height: 64, bgr: vec![0; 64 * 64 * 3] };
        b.ed.paint(&b.app.engine.world, &b.app.engine.world.settings, &mut f);
        assert!(f.bgr.chunks(3).filter(|p| *p == [255; 3]).count() > 100);
        // It may shrink again, also to the other side.
        b.go(Edit::Drag(0.6, 0.75));
        assert_eq!(b.ed.ids(), [2]);
        b.go(Edit::Drag(0.1, 0.1));
        assert!(b.ed.selected.is_empty());
        assert!(!b.go(Edit::Up) && b.text() == TEXT && b.ed.looks().7.0 < 0.0);
        // With Ctrl, what was chosen stays.
        b.go(Edit::Select("e1".into()));
        b.go(Edit::Mark(0.65, 0.1));
        b.go(Edit::Drag(0.95, 0.75));
        b.go(Edit::Up);
        assert_eq!(b.ed.ids(), [1, 3]);
    }

    #[test]
    fn parents_and_children() {
        let mut b = Bench::new("parent");
        let place = |b: &Bench, id: i64| three(&b.app.engine.world.ents[b.app.engine.world.index(id) as usize].p[POS..]);
        let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 0.01);
        assert!(!b.go(Edit::Parent("e2".into(), "e3".into())) && b.ed.note.contains("이름"), "{}", b.ed.note);
        b.go(Edit::Select("e2".into()));
        assert!(b.go(Edit::Set("yaw".into(), "90".into())));
        assert!(b.go(Edit::Parent("e3".into(), "e2".into())));
        assert!(b.text().contains("spawn #x pos=3,1,0 parent=@b off=0,0,3\n"), "{}", b.text());
        assert!(near(place(&b, 3), [3.0, 1.0, 0.0]));
        assert!(!b.go(Edit::Parent("e2".into(), "e3".into())) && b.ed.note.contains("자식"));
        // The child comes along, also before the mouse lets go, and can be dragged by itself.
        b.go(Edit::Select("e2".into()));
        b.go(Edit::Tool(Tool::Move));
        b.go(Edit::Snap(true));
        b.go(Edit::Down(0.56, 0.5));
        b.go(Edit::Drag(0.66, 0.5));
        assert!(near(place(&b, 3), [4.25, 1.0, 0.0]));
        assert!(b.go(Edit::Up) && near(place(&b, 3), [4.25, 1.0, 0.0]), "{}", b.text());
        assert!(b.go(Edit::Undo));
        b.go(Edit::Select("e3".into()));
        let eye = b.ed.eye(&mut b.app, 1.0);
        let (x, y) = eye.place([3.6, 1.0, 0.0]).unwrap();
        b.go(Edit::Down(x, y));
        b.go(Edit::Drag(x + 0.05, y));
        assert!(b.go(Edit::Up) && b.text().contains("parent=@b off=0,0,3.5"), "{}", b.text());
        assert!(near(place(&b, 3), [3.5, 1.0, 0.0]));
        // Free again, where it is.
        assert!(b.go(Edit::Parent("e3".into(), String::new())));
        assert!(b.text().contains("spawn #x pos=3.5,1,0\n"), "{}", b.text());
        // One that comes earlier in the file goes behind its new parent, with its own children.
        assert!(b.go(Edit::Set("name".into(), "post".into())));
        assert!(b.go(Edit::Parent("e2".into(), "e1".into())) && b.go(Edit::Parent("e1".into(), "e3".into())), "{}", b.ed.note);
        let t = b.text();
        let at = |s: &str| t.find(s).unwrap();
        assert!(at("spawn post") < at("spawn floor") && at("spawn floor") < at("spawn b from"), "{t}");
        assert!(t.contains("// the ground") && t.contains("parent=@post"));
        assert_eq!(b.ed.selected, "e2");
        assert!(near(place(&b, 2), [0.0, -0.5, 0.0]) && near(place(&b, 3), [0.0, 1.0, 0.0]) && near(place(&b, 1), [3.5, 1.0, 0.0]));
        while b.go(Edit::Undo) {}
        assert!(b.text() == TEXT);
        assert_eq!(show(&without(b"spawn a pos.x=1 off.x=2 pos.y=3 // off=1", "pos")), "spawn a off.x=2 // off=1");
    }

    #[test]
    fn goes_back_several_steps() {
        let mut b = Bench::new("past");
        b.go(Edit::Select("e2".into()));
        assert!(b.go(Edit::Set("mass".into(), "4".into())) && b.go(Edit::Copy) && b.go(Edit::Parent("e4".into(), "e2".into())));
        let last = b.text();
        // An AI writes it too, and that is one of the steps.
        std::fs::write(&b.path, last.replace("hp=3", "hp=5").replace("score=0", "score=9")).unwrap();
        let s = b.ed.scene(&mut b.app);
        let names: Vec<&str> = s.past.iter().map(|r| &r.label[..]).collect();
        assert_eq!(names, ["처음", "b (ball): mass = 4", "b (ball): 복제", "b1 (ball): 부모 = b (ball)", "밖에서 고침 (AI나 다른 프로그램)"]);
        assert_eq!((s.done, &s.news[..]), (4, "- var hp=3\n- global score=0\n+ var hp=5\n+ global score=9\n"));
        assert!(b.go(Edit::Undo) && b.text() == last);
        assert!(b.go(Edit::Goto(0)) && b.text() == TEXT && !b.go(Edit::Goto(0)) && !b.go(Edit::Goto(9)) && !b.go(Edit::Undo));
        assert!(b.go(Edit::Goto(4)) && b.text().contains("hp=5"));
        assert!(b.go(Edit::Goto(1)) && b.text().contains("mass=4") && !b.text().contains("b1"));
        // Another game has its own past, and this one keeps its.
        let other = Bench::new("other");
        assert!(b.app.run(format!("open {}", other.path).as_bytes()).ok);
        let s = b.ed.scene(&mut b.app);
        assert!(s.past.len() == 1 && !s.undo && !s.redo);
        b.open();
        assert_eq!((b.ed.scene(&mut b.app).past.len(), b.ed.past.done), (5, 1));
        // Something new takes the place of what was undone.
        b.go(Edit::Select("e3".into()));
        assert!(b.go(Edit::Remove));
        assert_eq!(b.ed.scene(&mut b.app).past.len(), 3);
        for i in 0..PAST + 5 {
            b.go(Edit::Select("e2".into()));
            assert!(b.go(Edit::Set("mass".into(), (i + 5).to_string())));
        }
        assert_eq!((b.ed.past.changes.len(), b.ed.past.done), (PAST, PAST));
        assert!(b.go(Edit::Goto(0)) && b.text().contains("mass=9\n"), "{}", b.text());
        assert_eq!(news(b"a\nb\nc\nd\n", b"a\nx\nc\nd\ne\n"), "- b\n+ x\n+ e\n");
    }

    #[test]
    fn shows_what_is_hidden() {
        let mut b = Bench::new("marks");
        let more = "spawn gate body=static sensor=1 shape=none pos=-3,1,0 size=1,2,1\nspawn goal shape=none pos=-3,4,0\nspawn slab body=static pos=3,4,0 yaw=45\n";
        std::fs::write(&b.path, TEXT.replace("world cam", &format!("{more}world cam"))).unwrap();
        b.open();
        b.ed.scene(&mut b.app);
        let count = |b: &Bench, game: &[i64], rgb: [u8; 3]| {
            let mut f = Frame { width: 200, height: 200, bgr: vec![0; 200 * 200 * 3] };
            b.ed.paint(&b.app.engine.world, game, &mut f);
            let near = |p: &[u8]| (0..3).all(|k| p[2 - k].abs_diff(rgb[k]) < 2);
            f.bgr.chunks(3).filter(|p| near(p)).count()
        };
        let own = b.app.engine.world.settings.clone();
        let half = SENSES.map(|c| c / 2);
        b.go(Edit::Grid(false));
        assert!(count(&b, &own, SENSES) > 10 && count(&b, &own, HIDES) > 10 && count(&b, &own, half) == 0);
        // Its mark is what one clicks on, though nothing is there to see. A collider that isn't as it looks shows when chosen.
        let eye = b.ed.eye(&mut b.app, 1.0);
        for (at, key) in [([-3.0, 1.0, 0.0], "e4"), ([-3.0, 4.0, 0.0], "e5"), ([3.0, 4.0, 0.0], "e6")] {
            let (x, y) = eye.place(at).unwrap();
            b.go(Edit::Down(x, y));
            b.go(Edit::Up);
            assert_eq!(b.ed.selected, key);
        }
        assert!(count(&b, &own, half) > 10);
        b.go(Edit::Down(0.02, 0.02));
        b.go(Edit::Drag(0.45, 0.75));
        b.go(Edit::Up);
        assert_eq!(b.ed.ids(), [4, 5]);
        b.go(Edit::Marks(false));
        b.go(Edit::Select(String::new()));
        assert!(count(&b, &own, SENSES) + count(&b, &own, HIDES) == 0);
        let (x, y) = eye.place([-3.0, 4.0, 0.0]).unwrap();
        b.go(Edit::Down(x, y));
        b.go(Edit::Up);
        assert!(b.ed.selected.is_empty());
        // The game's camera from elsewhere, and then put where the person looks from.
        b.go(Edit::Marks(true));
        assert!(!b.go(Edit::CameraHere), "it is there already");
        b.go(Edit::Zoom(-4.0));
        b.go(Edit::Turn(0.2, 0.2));
        let v = b.ed.view.unwrap();
        let old = v.enter(&mut b.app.engine.world);
        assert!(count(&b, &old, [255; 3]) > 20 && old == own);
        b.app.engine.world.settings = old;
        let (x, y) = b.ed.eye(&mut b.app, 1.0).place([0.0, 1.0, 10.0]).unwrap();
        b.go(Edit::Down(x, y));
        b.go(Edit::Up);
        assert_eq!(b.ed.selected, "world");
        assert!(b.go(Edit::CameraHere) && b.ed.view.is_none(), "{}", b.ed.note);
        let now = View::of(&b.app.engine.world);
        assert!((now.yaw - v.yaw).abs() < 0.01 && (now.pitch - v.pitch).abs() < 0.01 && (now.far - v.far).abs() < 0.01, "{}", b.text());
        assert!(!b.text().contains("ortho") && b.go(Edit::Undo) && b.text().contains("world cam=0,1,10 look=0,1,0\n"));
        // While the game runs there are none until one asks.
        b.ed.playing = true;
        assert!(!b.ed.marks());
        b.go(Edit::Marks(true));
        assert!(b.ed.marks() && !b.go(Edit::CameraHere));
    }

    #[test]
    fn names_and_tags() {
        let mut b = Bench::new("names");
        b.go(Edit::Select("e2".into()));
        assert_eq!((b.has("name"), b.has("tags")), ("b".into(), "ball".into()));
        assert!(b.go(Edit::Set("name".into(), "hero".into())));
        assert!(b.text().contains("spawn hero from ball pos") && b.text().contains("self.hp = @hero.hp;"), "{}", b.text());
        assert!(b.go(Edit::Set("tags".into(), "#ball #red, big".into())) && b.text().contains("spawn hero from ball #red #big pos=0,1,0\n"), "{}", b.text());
        assert!(b.go(Edit::Set("tags".into(), "big".into())) && b.text().contains("spawn hero from ball #big pos=0,1,0\n") && b.ed.note.contains("원형"));
        for bad in ["floor", "9a", "a b", "", "한글"] {
            assert!(!b.go(Edit::Set("name".into(), bad.into())), "{bad}");
        }
        b.go(Edit::Select("e3".into()));
        assert!(b.go(Edit::Set("name".into(), "post".into())) && b.go(Edit::Set("tags".into(), "".into())));
        assert!(b.text().contains("spawn post pos=3,1,0\n"), "{}", b.text());
    }

    #[test]
    fn drops_things_where_the_mouse_is() {
        let mut b = Bench::new("drop");
        std::fs::write(&b.path, format!("model m {{ body size=1,2,1; }}\ntexture t 16 {{ color = 0xff0000; }}\neffect f 1 9 {{ y = p; }}\n{TEXT}")).unwrap();
        b.open();
        assert!(b.go(Edit::Drop("p:ball".into(), 0.5, 0.6)));
        let at = |b: &mut Bench| three(&b.app.engine.world.ents.last().unwrap().p[POS..]);
        // The ground's top is at 0, and the ball's middle half its size above.
        let p = at(&mut b);
        assert!(p[0].abs() < 0.01 && (p[1] - 0.5).abs() < 0.01, "{p:?}");
        assert!(b.go(Edit::Drop("model m".into(), 0.4, 0.62)) && (at(&mut b)[1] - 1.0).abs() < 0.01, "{}", b.text());
        assert!(b.go(Edit::Drop("texture t".into(), 0.75, 0.5)) && b.text().contains("spawn #x pos=3,1,0 tex=t color=0xffffff\n"), "{}", b.text());
        assert!(!b.go(Edit::Drop("texture t".into(), 0.5, 0.01)));
        // The grid lies on the ground and not on what stands there.
        let mut f = Frame { width: 200, height: 200, bgr: vec![0; 200 * 200 * 3] };
        b.ed.choose(String::new());
        b.ed.paint(&b.app.engine.world, &b.app.engine.world.settings, &mut f);
        let lit = |x: usize, y: usize| f.bgr[(y * 200 + x) * 3] > 0;
        assert!((130..200).any(|y| lit(100, y)) && !(0..95).any(|y| lit(100, y)));
        b.go(Edit::Grid(false));
        let mut f = Frame { width: 200, height: 200, bgr: vec![0; 200 * 200 * 3] };
        b.ed.paint(&b.app.engine.world, &b.app.engine.world.settings, &mut f);
        assert!(f.bgr.iter().all(|c| *c == 0));
        // An effect goes onto a thing, or stands on the ground by itself.
        assert!(b.go(Edit::Drop("effect f".into(), 0.75, 0.5)) && b.text().contains("spawn #x pos=3,1,0 tex=t color=0xffffff fx=f\n"), "{}", b.text());
        assert!(b.go(Edit::Drop("effect f".into(), 0.05, 0.9)) && b.text().contains(" shape=none fx=f pos="), "{}", b.text());
    }

    #[test]
    fn an_asset_made_further_down_moves_up() {
        let mut b = Bench::new("raise");
        std::fs::write(&b.path, "world sky=1\nspawn a // one\nspawn b\n\n// warm\neffect f 1 9 {\n  y = p;\n}\nspawn c fx=f").unwrap();
        b.open();
        b.go(Edit::Select("e2".into()));
        assert!(b.go(Edit::Use("effect f".into())), "{}", b.ed.note);
        assert_eq!(b.text(), "world sky=1\nspawn a // one\n// warm\neffect f 1 9 {\n  y = p;\n}\nspawn b fx=f\n\nspawn c fx=f");
        // At the end of the file too, and only when it has to.
        std::fs::write(&b.path, "spawn a\nspawn b\ntexture t 16 { color = u; }").unwrap();
        b.open();
        b.go(Edit::Select("e1".into()));
        assert!(b.go(Edit::Set("tex".into(), "t".into())), "{}", b.ed.note);
        assert_eq!(b.text(), "texture t 16 { color = u; }\nspawn a tex=t\nspawn b\n");
        assert!(!b.go(Edit::Set("tex".into(), "nothing".into())));
    }

    #[test]
    fn copies_as_text() {
        let mut b = Bench::new("clip");
        b.go(Edit::Select("e2".into()));
        b.go(Edit::Also("e3".into()));
        let text = b.ed.scene(&mut b.app).text;
        assert_eq!(text, "spawn b from ball pos=0,1,0\nspawn #x pos=3,1,0\n");
        // Beside the old ones, under other names, and all chosen.
        assert!(b.go(Edit::Paste(text.clone())) && b.text().contains("\nspawn b1 from ball pos=1,1,0\nspawn #x pos=4,1,0\n"), "{}", b.text());
        assert!(b.ed.scene(&mut b.app).marked == ["e4", "e5"] && b.go(Edit::Paste(text.replace('\n', "\r\n"))));
        assert!(b.text().contains("spawn b2 from ball pos=2,1,0\n"), "{}", b.text());
        // Only things come in, whatever the text says.
        assert!(b.go(Edit::Undo) && b.go(Edit::Undo) && b.text() == TEXT);
        assert!(b.go(Edit::Paste("hello\nrule bad on tick { end(\"x\"); }\nspawn new pos=0,9,0 // mine\n".into())));
        assert!(b.text().contains("spawn new pos=0,9,0\n") && !b.text().contains("bad"), "{}", b.text());
        let now = b.text();
        for bad in ["", "rule r on tick { }", "spawn from nothing", "spawn a pos=1,1,1,1", "spawn {"] {
            assert!(!b.go(Edit::Paste(bad.into())) && b.text() == now && !b.ed.note.is_empty(), "{bad}: {}", b.ed.note);
        }
        b.go(Edit::All);
        assert_eq!(b.ed.scene(&mut b.app).marked.len(), 4);
    }

    #[test]
    fn stands_on_what_is_under_it() {
        let mut b = Bench::new("ground");
        b.go(Edit::Select("e2".into()));
        b.go(Edit::Also("e3".into()));
        assert!(b.go(Edit::Ground) && b.text().contains("b from ball pos=0,0.5,0\nspawn #x pos=3,0.5,0\n"), "{}", b.text());
        assert!(!b.go(Edit::Ground), "they stand");
        b.go(Edit::Select("e1".into()));
        assert!(!b.go(Edit::Ground) && b.ed.note.contains("없습니다"));
    }

    #[test]
    fn pulls_at_a_value() {
        for (name, value, part, steps, want) in [
            ("pos", "0,1.5,0", 1, 10.0, "0,2,0"), ("yaw", "0", 0, -45.0, "-45"), ("bounce", "0", 0, 50.0, "0.5"), ("hp", "3", 0, 2.4, "5"), ("speed", "1.25", 0, 1.0, "1.26"),
        ] {
            assert_eq!(scrubbed(name, value, part, steps).as_deref(), Some(want), "{name}");
        }
        assert!(scrubbed("name", "hero", 0, 1.0).is_none() && scrubbed("pos", "1,2,3", 3, 1.0).is_none());
        let mut b = Bench::new("scrub");
        b.go(Edit::Select("e3".into()));
        b.go(Edit::Also("e2".into()));
        // Seen at once, written only at the end, and one step back.
        for y in ["1.5,0", "2,0", "3,0"] {
            assert!(!b.go(Edit::Scrub("pos".into(), format!("0,{y}"))) && b.text() == TEXT);
        }
        assert_eq!(b.has("pos"), "0,3,0");
        assert!(b.go(Edit::Set("pos".into(), "0,3,0".into())) && b.text().contains("ball pos=0,3,0\nspawn #x pos=3,3,0\n"), "{}", b.text());
        assert!(b.go(Edit::Undo) && b.text() == TEXT);
        // What the engine refuses goes back to what it was.
        b.go(Edit::Select("e2".into()));
        b.go(Edit::Scrub("bounce".into(), "0.5".into()));
        assert!(!b.go(Edit::Set("bounce".into(), "x x".into())) && b.has("bounce") == "0" && !b.ed.note.is_empty());
        b.go(Edit::Select("world".into()));
        b.go(Edit::Scrub("fov".into(), "50".into()));
        assert!(b.has("fov") == "50" && b.go(Edit::Set("fov".into(), "51".into())) && b.text().contains("fov=51"));
    }

    #[test]
    fn flies_through_the_world() {
        let mut b = Bench::new("fly");
        let at = |b: &Bench| b.ed.view.unwrap().at();
        b.go(Edit::Fly([1.0, 2.0, 3.0]));
        assert!(near(at(&b), [1.0, 3.0, 7.0]), "{:?}", at(&b));
        // The eye stays when it looks around, and goes when it goes around.
        b.go(Edit::Turn(0.2, 0.1));
        assert!(near(at(&b), [1.0, 3.0, 7.0]) && b.ed.view.unwrap().target[0] > 1.0);
        b.go(Edit::Orbit(0.2, 0.1));
        assert!(!near(at(&b), [1.0, 3.0, 7.0]) && b.text() == TEXT);
    }

    fn near(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 0.01)
    }

    #[test]
    fn a_running_game_changes_alone() {
        let mut b = Bench::new("play");
        b.ed.playing = true;
        b.go(Edit::Select("e2".into()));
        assert!(!b.go(Edit::Set("pos".into(), "5,5,5".into())));
        assert_eq!(b.has("pos"), "5,5,5");
        b.go(Edit::Add("box".into()));
        b.go(Edit::Select("global".into()));
        b.go(Edit::Set("score".into(), "4".into()));
        assert_eq!(b.has("score"), "4");
        assert_eq!(b.text(), TEXT);
    }
}
