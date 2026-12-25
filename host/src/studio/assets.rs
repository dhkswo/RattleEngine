// Assets and files for people to look through: a picture or a wave of an asset, and what lies in the game's folders.
use std::path::Path;

use crate::edit::Row;
use crate::play::{Frame, PACES, Pace};
use crate::session::App;

pub const KINDS: [(&str, &str); 6] = [("texture", "텍스처"), ("model", "모델"), ("anim", "애니메이션"), ("effect", "효과"), ("sound", "소리"), ("tune", "음악")];

#[derive(Clone, Default)]
pub struct Preview {
    pub key: String, // `KIND NAME`
    pub frame: Frame,
    pub text: String,
    pub wav: Vec<u8>, // of a sound or tune
}

// The assets of a game by kind, each as `KIND NAME`.
pub fn rows(app: &App) -> Vec<Row> {
    let mut out = Vec::new();
    for (kind, label) in KINDS {
        let names: Vec<String> = app.engine.world.assets.iter().filter(|a| a.source.starts_with(format!("{kind} ").as_bytes()))
            .map(|a| String::from_utf8_lossy(&a.name).into_owned()).collect();
        if !names.is_empty() {
            out.push(Row { key: String::new(), label: format!("{label} ({})", names.len()), depth: 0 });
            out.extend(names.into_iter().map(|n| Row { key: format!("{kind} {n}"), label: n, depth: 1 }));
        }
    }
    out
}

// The right half below the left one.
fn stacked(f: &Frame) -> Frame {
    let (wide, line) = (f.width / 2, (f.width * 3 + 3) & !3);
    let next = (wide * 3 + 3) & !3;
    let mut bgr = vec![0; next * f.height * 2];
    for y in 0..f.height * 2 {
        let from = y % f.height * line + y / f.height * wide * 3;
        bgr[y * next..][..wide * 3].copy_from_slice(&f.bgr[from..][..wide * 3]);
    }
    Frame { width: wide, height: f.height * 2, bgr }
}

pub fn look(app: &mut App, key: &str) -> Preview {
    let name = key.split(' ').nth(1).unwrap_or_default();
    let text = app.engine.peek(format!("asset {name}").as_bytes()).text;
    let file = app.engine.peek(format!("asset {name} x").as_bytes()).file;
    let mut p = Preview { key: key.into(), text: String::from_utf8_lossy(&text).into_owned(), ..Preview::default() };
    if file.starts_with(b"RIFF") {
        p.frame = wave(&file);
        p.wav = file;
    } else {
        p.frame = picture(&file).unwrap_or_default();
        // Eight moments beside each other are small in a narrow panel.
        if key.starts_with("effect ") {
            p.frame = stacked(&p.frame);
        }
    }
    p
}

// Loudness over time.
fn wave(wav: &[u8]) -> Frame {
    const WIDTH: usize = 480;
    const HEIGHT: usize = 120;
    let samples: Vec<i32> = wav.get(44..).unwrap_or_default().chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as i32).collect();
    let mut f = Frame { width: WIDTH, height: HEIGHT, bgr: [0x22u8, 0x1d, 0x1b].repeat(WIDTH * HEIGHT) };
    for x in 0..WIDTH {
        let part = &samples[x * samples.len() / WIDTH..(x + 1) * samples.len() / WIDTH];
        let row = |v: i32| ((32768 - v) as usize * (HEIGHT - 1)) / 65536;
        let (hi, lo) = (part.iter().max().map_or(0, |v| *v), part.iter().min().map_or(0, |v| *v));
        for y in row(hi)..=row(lo) {
            f.bgr[(y * WIDTH + x) * 3..][..3].copy_from_slice(&[0xe8, 0xa0, 0x50]);
        }
    }
    f
}

// What the last pictures cost: ticks at the bottom, drawing above them, and a line at the time that there is.
pub fn graph(paces: &[Pace], time: u32) -> Frame {
    const HEIGHT: usize = 120;
    const WIDTH: usize = PACES * 2;
    let mut f = Frame { width: WIDTH, height: HEIGHT, bgr: [0x22u8, 0x1d, 0x1b].repeat(WIDTH * HEIGHT) };
    let top = paces.iter().map(|p| p.ticks + p.draw).max().unwrap_or(0).max(time * 5 / 4).max(1) as usize;
    let high = |us: u32| us as usize * (HEIGHT - 1) / top;
    let mut dot = |x: usize, up: usize, bgr: [u8; 3]| f.bgr[((HEIGHT - 1 - up.min(HEIGHT - 1)) * WIDTH + x) * 3..][..3].copy_from_slice(&bgr);
    for (i, p) in paces.iter().rev().take(PACES).enumerate() {
        for up in 0..=high(p.ticks + p.draw) {
            let color = if up <= high(p.ticks) { [0x50, 0xb0, 0x60] } else { [0xe8, 0xa0, 0x50] };
            dot(WIDTH - 1 - i * 2, up, color);
            dot(WIDTH - 2 - i * 2, up, color);
        }
    }
    for x in (0..WIDTH).filter(|x| x % 6 < 4) {
        dot(x, high(time), [0x40, 0x60, 0xf0]);
    }
    f
}

pub fn figures(paces: &[Pace], time: u32) -> String {
    let ms = |us: u32| format!("{:.2}", us as f64 / 1000.0);
    let line = |name: &str, of: fn(&Pace) -> u32| {
        let sum: u64 = paces.iter().map(|p| of(p) as u64).sum();
        format!("{name}  평균 {}ms, 가장 길 때 {}ms\n", ms((sum / paces.len() as u64) as u32), ms(paces.iter().map(of).max().unwrap_or(0)))
    };
    let Some(last) = paces.last() else { return "게임을 실행하면 그림 한 장마다 걸린 시간이 나옵니다.\n".into() };
    let late = paces.iter().filter(|p| p.ticks + p.draw > time).count();
    line("게임 계산 (초록)", |p| p.ticks) + &line("그리기 (파랑)", |p| p.draw) + &line("  그중 그래픽 카드를 기다린 시간", |p| p.wait)
        + &format!("한 장에 쓸 수 있는 시간 (빨간 선)  {}ms\n늦은 그림  {}장 중 {late}장\n그림 높이  {}줄\n", ms(time), paces.len(), last.lines)
}

// Reads a PNG that the engine wrote: one block of the fixed code, rows without a filter, 8-bit RGB.
fn picture(png: &[u8]) -> Option<Frame> {
    let number = |at: usize| Some(u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?) as usize);
    let (width, height, long) = (number(16)?, number(20)?, number(33)?);
    let raw = inflate(png.get(43..41 + long)?)?;
    let stride = (width * 3 + 3) & !3;
    let mut bgr = vec![0; stride * height];
    for (from, to) in raw.chunks_exact(width * 3 + 1).zip(bgr.chunks_exact_mut(stride)) {
        for (a, b) in from[1..].chunks_exact(3).zip(to.chunks_exact_mut(3)) {
            b.copy_from_slice(&[a[2], a[1], a[0]]);
        }
    }
    (raw.len() == (width * 3 + 1) * height).then_some(Frame { width, height, bgr })
}

fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    let mut at = 0;
    let mut bit = || {
        let b = *data.get(at / 8)? >> (at % 8) & 1;
        at += 1;
        Some(b as usize)
    };
    if [bit()?, bit()?, bit()?] != [1, 1, 0] {
        return None;
    }
    let mut out: Vec<u8> = Vec::new();
    loop {
        let mut code = 0;
        for _ in 0..7 {
            code = code << 1 | bit()?;
        }
        let symbol = if code < 24 {
            256 + code
        } else {
            code = code << 1 | bit()?;
            match code {
                48..192 => code - 48,
                192..200 => 280 + code - 192,
                _ => 144 + (code << 1 | bit()?) - 400,
            }
        };
        let mut rest = |n: usize| (0..n).try_fold(0, |v, i| Some(v | bit()? << i));
        match symbol {
            256 => return Some(out),
            0..256 => out.push(symbol as u8),
            _ => {
                let class = |k: usize, per: usize| if k < per * 2 { (k, 0) } else { ((per + k % per) << (k / per - 1), k / per - 1) };
                let len = if symbol == 285 { 258 } else {
                    let (base, extra) = class(symbol - 257, 4);
                    base + rest(extra)? + 3
                };
                let k = (0..5).try_fold(0, |v, _| Some(v << 1 | rest(1)?))?;
                let (base, extra) = class(k, 2);
                let back = base + rest(extra)? + 1;
                for _ in 0..len {
                    out.push(*out.get(out.len().checked_sub(back)?)?);
                }
            }
        }
    }
}

// The games beside the studio and what is in the Custom folder. A row's key is its path.
pub fn files(custom: &str) -> Vec<Row> {
    fn walk(folder: &Path, depth: i32, out: &mut Vec<Row>) {
        let mut all: Vec<_> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).collect();
        all.sort_by_key(|p| (p.is_dir(), p.clone()));
        for p in all {
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if p.is_dir() && depth < 4 {
                let at = out.len();
                walk(&p, depth + 1, out);
                if out.len() > at {
                    out.insert(at, Row { key: String::new(), label: name, depth });
                }
            } else if p.extension().is_some_and(|e| ["rw", "md", "rt"].iter().any(|k| e == *k)) {
                out.push(Row { key: p.to_string_lossy().into_owned(), label: name, depth });
            }
        }
    }
    let mut out = Vec::new();
    for (name, folder) in [("게임", "games"), ("Custom", custom)] {
        out.push(Row { key: String::new(), label: name.into(), depth: 0 });
        walk(Path::new(folder), 1, &mut out);
    }
    out
}

// The rows that have every word that is looked for, in the name, the path or the kind, under the headings that they stand under.
pub fn sift(rows: Vec<Row>, search: &str) -> Vec<Row> {
    let words: Vec<String> = search.to_lowercase().split_whitespace().map(String::from).collect();
    if words.is_empty() {
        return rows;
    }
    let mut out: Vec<Row> = Vec::new();
    let mut over: Vec<Row> = Vec::new(); // the headings of this row that aren't in `out` yet
    let mut names: Vec<(i32, String)> = Vec::new(); // of all headings of this row
    for r in rows {
        names.retain(|n| n.0 < r.depth);
        over.retain(|o| o.depth < r.depth);
        if r.key.is_empty() {
            names.push((r.depth, r.label.to_lowercase()));
            over.push(r);
            continue;
        }
        let all = names.iter().map(|n| n.1.as_str()).chain([r.key.to_lowercase().as_str(), &r.label.to_lowercase()]).collect::<Vec<_>>().join("\n");
        if words.iter().all(|w| all.contains(w)) {
            out.append(&mut over);
            out.push(r);
        }
    }
    // A heading that counts what is under it says how much of that is here.
    for i in 0..out.len() {
        let here = out[i + 1..].iter().take_while(|r| r.depth > out[i].depth).filter(|r| !r.key.is_empty()).count();
        if out[i].key.is_empty()
            && let Some((name, all)) = out[i].label.rsplit_once(" (")
            && all.strip_suffix(')').is_some_and(|n| n.parse::<usize>().is_ok())
        {
            out[i].label = format!("{name} ({here}/{all}");
        }
    }
    if out.is_empty() {
        out.push(Row { key: String::new(), label: "찾은 것이 없습니다".into(), depth: 0 });
    }
    out
}

pub const NEW_GAME: &str = "// 화살표로 움직이고 스페이스로 뜁니다.
world cam=0,8,12 look=0,0,0
spawn floor body=static pos=0,-0.5,0 size=20,1,20 color=0x5a8f5a
spawn player #player body=dynamic friction=0 pos=0,1,0 color=0xff8040
rule walk on tick #player { self.vel.x = (key(right) - key(left)) * 5; self.vel.z = (key(down) - key(up)) * 5; }
rule jump on press jump #player when self.ground != 0 { self.vel.y = 8; }
";

// Lines of the log that hold the words, and only trouble if so asked.
pub fn passes(line: &str, search: &str, trouble: bool) -> bool {
    let bad = ["err", "warn", "at "].iter().any(|s| line.starts_with(s)) || line.contains("fault") || line.contains("않았습니다") || line.contains("못했습니다");
    (!trouble || bad) && line.to_lowercase().contains(&search.trim().to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_every_asset() {
        let mut app = App::new();
        assert!(app.run(b"open ../games/workshop.rw").ok);
        let rows = rows(&app);
        assert_eq!(rows.iter().filter(|r| r.key.is_empty()).count(), 5);
        for r in rows.iter().filter(|r| !r.key.is_empty()) {
            let p = look(&mut app, &r.key);
            assert!(p.frame.width > 16 && !p.text.is_empty(), "{}", r.key);
            assert!(p.frame.bgr.chunks(3).any(|c| c != &p.frame.bgr[..3]), "{} is empty", r.key);
            assert_eq!(p.wav.is_empty(), !r.key.starts_with("sound") && !r.key.starts_with("tune"));
        }
        // The decoder gives back the texture itself.
        let slot = app.engine.world.assets.iter().find(|a| a.name == b"brick").unwrap().slot;
        let rgb = app.engine.bank.textures[slot].rgb();
        let f = look(&mut app, "texture brick").frame;
        assert!(rgb.chunks(3).zip(f.bgr.chunks(3)).all(|(a, b)| [a[2], a[1], a[0]] == b));
        assert!(picture(b"nothing").is_none() && inflate(&[3, 0]).is_some_and(|o| o.is_empty()) && inflate(&[0xff; 9]).is_none());
    }

    #[test]
    fn finds_assets_and_files() {
        let row = |key: &str, label: &str, depth| Row { key: key.into(), label: label.into(), depth };
        let all = vec![
            row("", "텍스처 (2)", 0), row("texture brick", "brick", 1), row("texture Grass", "Grass", 1), row("", "소리 (1)", 0), row("sound brick_hit", "brick_hit", 1),
        ];
        let found = |search: &str| sift(all.clone(), search).iter().map(|r| r.label.clone()).collect::<Vec<_>>().join(" ");
        assert_eq!(sift(all.clone(), "  "), all);
        assert_eq!(found("BRICK"), "텍스처 (1/2) brick 소리 (1/1) brick_hit");
        assert_eq!(found("소리"), "소리 (1/1) brick_hit");
        assert_eq!(found("bri tex"), "텍스처 (1/2) brick");
        assert_eq!(found("grass 텍스처"), "텍스처 (1/2) Grass");
        assert_eq!(found("nothing"), "찾은 것이 없습니다");
        let files = vec![row("", "게임", 0), row("games/a.rw", "a.rw", 1), row("", "Custom", 0), row("", "deep", 1), row("Custom/deep/b.rw", "b.rw", 2), row("Custom/c.rw", "c.rw", 1)];
        let found = |search: &str| sift(files.clone(), search).iter().map(|r| r.label.clone()).collect::<Vec<_>>().join(" ");
        assert_eq!(found("b.rw"), "Custom deep b.rw");
        assert_eq!(found("custom c.rw"), "Custom c.rw");
        assert_eq!(found("게임"), "게임 a.rw");
    }

    #[test]
    fn draws_the_pace() {
        let p = |ticks, draw| Pace { ticks, draw, wait: 0, lines: 240 };
        let all = [p(1000, 3000), p(2000, 18000)];
        let f = graph(&all, 10000);
        let blue = |x: usize| (0..f.height).filter(|y| f.bgr[(y * f.width + x) * 3] == 0xe8).count();
        assert!(blue(f.width - 1) > 90 && blue(f.width - 3) < 30 && blue(0) == 0);
        let text = figures(&all, 10000);
        assert!(text.contains("평균 1.50ms, 가장 길 때 2.00ms") && text.contains("2장 중 1장"), "{text}");
        assert!(figures(&[], 1).contains("실행하면") && graph(&[], 0).width > 0);
    }

    #[test]
    fn a_new_game_works() {
        let mut app = App::new();
        for line in NEW_GAME.lines() {
            assert!(app.run(line.as_bytes()).ok, "{line}");
        }
        let check = app.run(b"check");
        assert!(check.ok && check.text == b"ok warnings=0\n", "{}", String::from_utf8_lossy(&check.text));
        for c in ["press right", "step 30", "expect @player.pos.x > 1", "expect @player.pos.y > 0.4"] {
            assert!(app.run(c.as_bytes()).ok, "{c}");
        }
        assert!(files("../examples/Custom").iter().any(|r| r.label.ends_with(".rw")));
        assert!(passes("err bad", "", true) && !passes("ok", "", true) && passes("ok Loaded", "loaded", false));
    }
}
