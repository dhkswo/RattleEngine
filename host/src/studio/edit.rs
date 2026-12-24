// What the editor knows of a game: things in a list, their properties, picking and dragging in the picture, undo.
// While the game stands at its start, every change goes into the .rw file, which stays the only source. While it plays,
// changes go into the running game and are gone when it stops.
use rattle_engine::fixed::ONE;
use rattle_engine::lexer::{T_END, T_TEXT, depth, lex};
use rattle_engine::rig;
use rattle_engine::schema::{CAM, FOV, LOOK, ORTHO, PARENT, PITCH, POS, ROLL, SHAPE_P, SIZE, VISIBLE, YAW};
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
    fn of(w: &World, aspect: f64) -> Eye {
        let at = three(&w.settings[CAM..]);
        let forward = unit(add(three(&w.settings[LOOK..]), at, -1.0));
        let sky = if forward[0].abs() + forward[2].abs() < 0.001 { [0.0, 0.0, -1.0] } else { [0.0, 1.0, 0.0] };
        let right = unit(cross(forward, sky));
        let ortho = w.settings[ORTHO] != 0;
        let high = if ortho { real(w.settings[ORTHO]) / 2.0 } else { (real(w.settings[FOV]).to_radians() / 2.0).tan() };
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

// The nearest thing under a place in the picture.
fn pick(w: &World, eye: &Eye, x: f64, y: f64) -> Option<i64> {
    let (from, along) = eye.ray(x, y);
    let mut best: Option<(f64, i64)> = None;
    for (i, e) in w.ents.iter().enumerate() {
        if e.dead || e.p[VISIBLE] == 0 || e.p[SHAPE_P] == 0 {
            continue;
        }
        let (at, axes, half) = frame_of(w, i);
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
    best.map(|b| b.1)
}

// ---- drawing over the picture ----

fn line(f: &mut Frame, a: (f64, f64), b: (f64, f64), rgb: [u8; 3], thick: i64) {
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
                f.bgr[at..at + 3].copy_from_slice(&[rgb[2], rgb[1], rgb[0]]);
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
    Set(String, String), // of what is selected
    Tool(Tool),
    Snap(bool),
    Focus,
    GameCamera,
    Add(String), // box, ball, floor, or a prefab's name
    Use(String), // an asset, as `KIND NAME`, by what is selected
    Copy,
    Remove,
    Undo,
    Redo,
    Down(f64, f64), // the mouse, at a place in the picture
    Drag(f64, f64),
    Up,
    Turn(f64, f64), // the view, by parts of the picture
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
    pub title: String,
    pub props: Vec<PropRow>,
    pub prefabs: Vec<String>,
    pub assets: Vec<Row>,
    pub playing: bool,
    pub undo: bool,
    pub redo: bool,
    pub tool: Tool,
    pub snap: bool,
    pub free: bool, // the view isn't the game's camera
    pub note: String, // the last thing that went wrong, or was done
}

struct Change {
    path: String,
    before: Vec<u8>,
    after: Vec<u8>,
}

struct Pull {
    axis: usize,
    start: f64,       // along the axis, or across the picture
    was: Vec<i64>,    // the entity's properties before
    moved: bool,
}

// All that a picture shows of the editor.
pub type Looks = (Option<View>, String, Tool, bool);

#[derive(Default)]
pub struct Editor {
    pub playing: bool,
    pub selected: String,
    pub tool: Tool,
    pub snap: bool,
    pub view: Option<View>,
    pub note: String,
    pub stale: bool, // someone else has changed the file
    text: Vec<u8>, // of the file, as `spawns` was made from
    path: String,
    custom: String,
    spawns: Vec<Spawn>,
    changes: Vec<Change>,
    done: usize, // how many of them are in the file
    pull: Option<Pull>,
}

const GROUPS: [(&str, &[&str]); 4] = [
    ("변환", &["pos", "yaw", "pitch", "roll", "size", "scale"]),
    ("모양", &["shape", "color", "tex", "tile", "model", "mesh", "anim", "pace", "once", "glow", "visible"]),
    ("물리", &["body", "mass", "vel", "bounce", "friction", "grav", "drag", "sensor", "layer", "mask"]),
    ("연결", &["parent", "off", "player", "ttl"]),
];
const HIDDEN: [&str; 8] = ["phase", "shown", "back", "back_phase", "mix", "ground", "id", "age"];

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

impl Editor {
    pub fn looks(&self) -> Looks {
        (self.view.filter(|_| !self.playing), self.selected.clone(), self.tool, self.pull.is_some())
    }

    fn id(&self) -> i64 {
        self.selected.strip_prefix('e').and_then(|n| n.parse().ok()).unwrap_or(0)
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
                    self.selected.clear();
                }
            } else if !self.text.is_empty() {
                // Someone else wrote it. An id may now be another thing.
                self.stale = true;
                let line = |list: &[Spawn], text: &[u8]| list.iter().find(|s| s.0 == self.id()).map(|s| text[s.1..s.2].to_vec());
                if self.id() > 0 && !self.playing && line(&self.spawns, &self.text) != line(&new, &text) {
                    self.selected.clear();
                }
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
        if let Err(why) = data::check(&self.path, &self.custom, &self.text, &new) {
            self.note = why;
            return false;
        }
        if std::fs::read(&self.path).unwrap_or_default() != self.text {
            self.note = "그사이 다른 쪽에서 파일을 바꿨습니다. 다시 해 주세요.".into();
            return false;
        }
        if let Err(e) = std::fs::write(&self.path, &new) {
            self.note = format!("파일에 쓰지 못했습니다: {e}");
            return false;
        }
        self.changes.truncate(self.done);
        self.changes.push(Change { path: self.path.clone(), before: std::mem::take(&mut self.text), after: new });
        self.done = self.changes.len();
        self.note = "저장했습니다.".into();
        true
    }

    // Goes one change back or forth.
    fn go(&mut self, back: bool) -> bool {
        let Some(c) = (if back { self.done.checked_sub(1) } else { Some(self.done) }).and_then(|i| self.changes.get(i)) else {
            self.note = if back { "되돌릴 것이 없습니다." } else { "다시 할 것이 없습니다." }.into();
            return false;
        };
        let (from, to) = if back { (&c.after, &c.before) } else { (&c.before, &c.after) };
        if c.path != self.path || std::fs::read(&c.path).ok().as_ref() != Some(from) {
            self.note = "그 뒤로 파일이 다른 쪽에서 바뀌어 되돌릴 수 없습니다.".into();
            return false;
        }
        if std::fs::write(&c.path, to).is_err() {
            self.note = "파일에 쓰지 못했습니다.".into();
            return false;
        }
        self.text.clear();
        if back { self.done -= 1 } else { self.done += 1 }
        self.note = if back { "되돌렸습니다." } else { "다시 했습니다." }.into();
        true
    }

    // Sets a property of what is selected. True if the game has to be opened again.
    fn set(&mut self, app: &mut App, name: &str, value: &str) -> bool {
        self.note.clear();
        // It has to stay one value: `1 mass=2` would say more.
        let alone = matches!(&data::fields(format!("spawn x v={value}").as_bytes())[..], [f] if f.value == value.trim());
        if !alone || value.contains(['\n', '\r', '{', '}', ';']) || value.contains("//") {
            self.note = "값을 한 줄로 적어 주세요.".into();
            return false;
        }
        if self.playing {
            let what = match self.selected.as_str() {
                "world" => format!("world {name}={value}"),
                "global" => format!("do ${name} = {value};"),
                _ if self.id() > 0 => format!("do @{}.{name} = {value};", self.id()),
                _ => {
                    self.note = "실행 중에는 바꿀 수 없습니다. 편집으로 돌아가서 바꿔 주세요.".into();
                    return false;
                }
            };
            let r = app.run(what.as_bytes());
            self.note = if r.ok { "실행 중인 게임에만 바꿨습니다. 편집으로 돌아가면 사라집니다.".into() } else { show(&r.text) };
            return false;
        }
        self.read(app);
        if self.id() > 0 {
            let Some(span) = self.span() else {
                self.note = "이 물체는 게임 파일에 없습니다. Custom 폴더나 규칙이 만든 것입니다.".into();
                return false;
            };
            return self.write(put(&self.text, span, name, value));
        }
        let field = self.fields().into_iter().rfind(|f| f.name == name);
        let new = match field {
            Some(f) => data::replaced(&self.text, &f, value),
            None => {
                // A setting that the file doesn't have yet, or a prefab's property.
                let first = match self.selected.as_str() {
                    s if s.starts_with("p:") => "prefab",
                    s => s,
                }.as_bytes().to_vec();
                let name_of = self.selected.strip_prefix("p:").unwrap_or("").to_string();
                let is_it = |a: usize, b: usize| {
                    let words: Vec<&[u8]> = self.text[a..b].split(|c| c.is_ascii_whitespace()).filter(|w| !w.is_empty()).collect();
                    words.first() == Some(&&first[..]) && (name_of.is_empty() || words.get(1) == Some(&name_of.as_bytes()))
                };
                match commands(&self.text).into_iter().rfind(|(a, b)| is_it(*a, *b)) {
                    Some(span) => put(&self.text, span, name, value),
                    None => [&self.text[..], format!("\n{} {name}={value}\n", self.selected).as_bytes()].concat(),
                }
            }
        };
        self.write(new)
    }

    // The values in the file that belong to what is selected, if that isn't an entity.
    fn fields(&self) -> Vec<Field> {
        let (kind, owner) = match self.selected.as_str() {
            "world" => ("세계 설정", ""),
            "global" => ("게임 값", ""),
            "var" => ("기본 값", ""),
            s => ("원형", s.strip_prefix("p:").unwrap_or("?")),
        };
        data::fields(&self.text).into_iter().filter(|f| f.kind == kind && f.owner == owner).collect()
    }

    fn free_name(&self, w: &World, base: &str) -> String {
        let base = base.trim_end_matches(|c: char| c.is_ascii_digit());
        let base = if base.is_empty() { "thing" } else { base };
        (1..).map(|n| format!("{base}{n}")).find(|n| w.named(n.as_bytes()) == 0 && !show(&self.text).contains(&format!(" {n} "))).unwrap()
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
            self.selected = format!("e{id}");
        }
        ok
    }

    // Does an edit. True if the file changed and the game has to be opened again.
    pub fn edit(&mut self, app: &mut App, edit: Edit, aspect: f64) -> bool {
        let next = app.engine.world.ents.last().map_or(0, |e| e.id) + 1;
        match edit {
            Edit::Select(key) => {
                self.selected = key;
                self.note.clear();
            }
            Edit::Set(name, value) => return self.set(app, &name, &value),
            Edit::Tool(t) => self.tool = t,
            Edit::Snap(on) => self.snap = on,
            Edit::GameCamera => self.view = None,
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
            Edit::Turn(dx, dy) => self.look(app, |v| v.turn(dx, dy)),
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
            Edit::Undo | Edit::Redo | Edit::Add(_) | Edit::Copy | Edit::Remove if self.playing => {
                self.note = "실행 중에는 파일을 바꾸지 않습니다. 편집으로 돌아가서 해 주세요.".into();
            }
            Edit::Undo | Edit::Redo => {
                self.read(app);
                return self.go(matches!(edit, Edit::Undo));
            }
            Edit::Add(what) => {
                self.read(app);
                if app.game.is_empty() {
                    return false;
                }
                // Before the camera, on the ground.
                let target = self.view.unwrap_or_else(|| View::of(&app.engine.world)).target.map(f64::round);
                let w = &app.engine.world;
                let line = match what.as_str() {
                    "box" => format!("spawn {} body=static pos={}", self.free_name(w, "box"), triple(add(target, AXIS[1], 0.5))),
                    "ball" => format!("spawn {} body=dynamic shape=sphere pos={}", self.free_name(w, "ball"), triple(add(target, AXIS[1], 0.5))),
                    "floor" => format!("spawn {} body=static pos={} size=10,1,10", self.free_name(w, "floor"), triple(add(target, AXIS[1], -0.5))),
                    prefab => format!("spawn {} from {prefab} pos={}", self.free_name(w, prefab), triple(add(target, AXIS[1], 0.5))),
                };
                return self.insert(&line, next);
            }
            Edit::Use(key) => {
                let (kind, name) = key.split_once(' ').unwrap_or_default();
                let values: &[(&str, &str)] = match kind {
                    "texture" => &[("tex", name), ("color", "0xffffff")],
                    "model" => &[("shape", "model"), ("model", name)],
                    "anim" => &[("anim", name)],
                    _ => &[],
                };
                if self.id() == 0 || values.is_empty() {
                    self.note = "먼저 물체를 고르세요. 텍스처, 모델, 애니메이션을 입힐 수 있습니다.".into();
                    return false;
                }
                if self.playing {
                    for (n, v) in values {
                        self.set(app, n, v);
                    }
                    return false;
                }
                self.read(app);
                let Some((a, mut b)) = self.span() else {
                    self.note = "이 물체는 게임 파일에 없습니다. Custom 폴더나 규칙이 만든 것입니다.".into();
                    return false;
                };
                let mut new = self.text.clone();
                for (n, v) in values {
                    let next = put(&new, (a, b), n, v);
                    b = b + next.len() - new.len();
                    new = next;
                }
                return self.write(new);
            }
            Edit::Copy => {
                self.read(app);
                let (Some(span), Some(i)) = (self.span(), self.index(&app.engine.world)) else {
                    self.note = "복제할 물체를 먼저 고르세요. 게임 파일에 있는 물체만 됩니다.".into();
                    return false;
                };
                let e = &app.engine.world.ents[i];
                let end = tail(&self.text, span);
                let mut line = self.text[span.0..end].to_vec();
                if !e.name.is_empty() {
                    // The name is the first word after `spawn`.
                    let from = line.windows(e.name.len()).position(|n| n == &e.name[..]).unwrap_or(0);
                    let name = self.free_name(&app.engine.world, &show(&e.name));
                    line.splice(from..from + e.name.len(), name.into_bytes());
                }
                let (what, at) = if e.p[PARENT] != 0 { ("off", rattle_engine::schema::OFF) } else { ("pos", POS) };
                let to = triple(add(three(&e.p[at..]), AXIS[0], 1.0));
                let whole = (0, line.len());
                return self.insert(&show(&put(&line, whole, what, &to)), next);
            }
            Edit::Remove => {
                self.read(app);
                let Some((a, b)) = self.span() else {
                    self.note = "지울 물체를 먼저 고르세요. 게임 파일에 있는 물체만 됩니다.".into();
                    return false;
                };
                let new = [&self.text[..a], &self.text[(b + 1).min(self.text.len())..]].concat();
                if self.write(new) {
                    self.selected.clear();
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
                let eye = Eye::of(w, aspect);
                w.settings = old;
                eye
            }
            _ => Eye::of(w, aspect),
        }
    }

    // ---- the mouse ----

    fn down(&mut self, app: &mut App, aspect: f64, x: f64, y: f64) {
        self.note.clear();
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
                self.pull = Some(Pull { axis, start, was: w.ents[i].p.clone(), moved: false });
                return;
            }
        }
        self.selected = pick(w, &eye, x, y).map_or(String::new(), |id| format!("e{id}"));
    }

    fn drag(&mut self, app: &mut App, aspect: f64, x: f64, y: f64) {
        let eye = self.eye(app, aspect);
        let w = &mut app.engine.world;
        let Some(i) = self.index(w) else { return };
        let Some(pull) = &mut self.pull else { return };
        let (axis, was) = (pull.axis, &pull.was);
        let at = three(&was[POS..]);
        let round = |v: f64, step: f64| if self.snap { (v / step).round() * step } else { v };
        pull.moved = true;
        let p = &mut w.ents[i].p;
        match self.tool {
            Tool::Move => p[POS + axis] = fixed(round(at[axis] + along(&eye, at, axis, x, y) - pull.start, 0.25)),
            Tool::Size => {
                let more = (along(&eye, at, axis, x, y) - pull.start) * 2.0;
                let new = |k: usize| fixed(round(real(was[SIZE + k]) + more, 0.25).max(0.05));
                if was[SHAPE_P] >> 16 == 2 {
                    let all = new(0);
                    p[SIZE..SIZE + 3].fill(all);
                } else {
                    p[SIZE + axis] = new(axis);
                }
            }
            _ => {
                let k = [PITCH, YAW, ROLL][axis];
                p[k] = fixed(round(real(was[k]) + (x * aspect - y - pull.start) * 180.0, 15.0));
            }
        }
    }

    // Lets go: what was dragged goes into the file.
    fn up(&mut self, app: &mut App) -> bool {
        let Some(pull) = self.pull.take() else { return false };
        let Some(i) = self.index(&app.engine.world) else { return false };
        if !pull.moved {
            return false;
        }
        let p = app.engine.world.ents[i].p.clone();
        let (name, value) = match self.tool {
            // A child keeps its place by its offset, not by its position.
            Tool::Move if p[PARENT] != 0 => {
                app.engine.world.ents[i].p = pull.was;
                self.note = "부모가 있는 물체는 속성 창의 off로 옮깁니다.".into();
                return false;
            }
            Tool::Move => ("pos", triple(three(&p[POS..]))),
            Tool::Size => ("size", triple(three(&p[SIZE..]))),
            _ => (["pitch", "yaw", "roll"][pull.axis], number(real(p[[PITCH, YAW, ROLL][pull.axis]]))),
        };
        let ok = self.set(app, name, &value);
        if !ok {
            app.engine.world.ents[i].p = pull.was;
        }
        ok
    }

    // ---- what the windows show ----

    // The box around what is selected, and the handles of the tool. The world is seen as the picture was drawn.
    pub fn paint(&self, w: &World, frame: &mut Frame) {
        let Some(i) = self.index(w) else { return };
        let eye = Eye::of(w, frame.width as f64 / frame.height as f64);
        let (at, axes, half) = frame_of(w, i);
        let corner = |n: usize| (0..3).fold(at, |p, k| add(p, axes[k], if n >> k & 1 == 1 { half[k] } else { -half[k] }));
        for (a, b) in (0..8).flat_map(|n| (0..3).map(move |k| (n, n | 1 << k))).filter(|(a, b)| a != b) {
            if let (Some(a), Some(b)) = (eye.place(corner(a)), eye.place(corner(b))) {
                line(frame, a, b, [255, 170, 40], 1);
            }
        }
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
        if self.id() > 0 && self.index(&app.engine.world).is_none() {
            self.selected.clear();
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
        let props = self.props(app);
        Scene {
            rows, title, props, prefabs, assets: crate::assets::rows(app), selected: self.selected.clone(), playing: self.playing, undo: self.done > 0, redo: self.done < self.changes.len(),
            tool: self.tool, snap: self.snap, free: self.view.is_some() && !self.playing, note: self.note.clone(),
        }
    }

    fn props(&self, app: &mut App) -> Vec<PropRow> {
        let plain = |group, name: String, value: String, own| PropRow { group, name, value, own };
        if self.id() > 0 {
            let own: Vec<String> = self.span().map(|(a, b)| data::fields(&self.text[a..b])).unwrap_or_default().into_iter()
                .map(|f| f.name.split('.').next().unwrap_or_default().to_string()).collect();
            let all = pairs(&show(&app.engine.peek(format!("get @{}", self.id()).as_bytes()).text));
            let mut out = Vec::new();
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
        let fields = self.fields();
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
        assert!(b.go(Edit::Undo) == false);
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
        b.go(Edit::Turn(0.1, 0.1));
        b.go(Edit::Zoom(-1.0));
        let v = b.ed.view.unwrap();
        assert!((v.target[0] - 1.25).abs() < 0.001 && v.far > 2.5);
        let old = v.enter(&mut b.app.engine.world);
        let eye = Eye::of(&b.app.engine.world, 1.0);
        let mid = eye.place([1.25, 1.0, 0.0]).unwrap();
        assert!((mid.0 - 0.5).abs() < 0.001 && (mid.1 - 0.5).abs() < 0.001, "{mid:?}");
        let mut f = Frame { width: 64, height: 64, bgr: vec![0; 64 * 64 * 3] };
        b.ed.paint(&b.app.engine.world, &mut f);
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
