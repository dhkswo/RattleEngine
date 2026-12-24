// The values of a game's file that a person may want to change: globals, vars, settings, prefabs and entities.
// A change replaces the value's own bytes, so comments and layout stay.
use rattle_engine::lexer::{T_END, T_NAME, T_SIGN, T_TAG, Token, depth, lex};

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub kind: &'static str, // as people read it
    pub owner: String,
    pub name: String,
    pub value: String,
    pub start: usize, // bytes of the value in the file
    pub end: usize,
}

const KINDS: [(&str, &str); 5] = [("global", "게임 값"), ("var", "기본 값"), ("world", "세계 설정"), ("prefab", "원형"), ("spawn", "물체")];

fn is_sign(t: &Token, c: u8) -> bool {
    t.kind == T_SIGN && t.n == c as i64
}

// How many tokens `NAME =` or `NAME.x =` takes at `i`; 0 if there is none.
fn assigns(t: &[Token], i: usize) -> usize {
    if t[i].kind != T_NAME {
        return 0;
    }
    let mut k = i + 1;
    while k + 1 < t.len() && is_sign(&t[k], b'.') && t[k + 1].kind == T_NAME {
        k += 2;
    }
    if k < t.len() && is_sign(&t[k], b'=') { k + 1 - i } else { 0 }
}

pub fn fields(file: &[u8]) -> Vec<Field> {
    let mut out = Vec::new();
    let (mut start, mut i) = (0, 0);
    while i <= file.len() {
        if i == file.len() || (file[i] == b'\n' && depth(&file[start..i]) <= 0) {
            command(&file[start..i], start, &mut out);
            start = i + 1;
        }
        i += 1;
    }
    out
}

fn command(text: &[u8], at: usize, out: &mut Vec<Field>) {
    let Ok(t) = lex(text) else { return };
    let word = |k: &Token| String::from_utf8_lossy(&text[k.a..k.b]).into_owned();
    let Some(&(first, kind)) = KINDS.iter().find(|k| t[0].kind == T_NAME && word(&t[0]) == k.0) else { return };
    let mut i = 1;
    let mut owner = String::new();
    if first == "prefab" || first == "spawn" {
        if t[i].kind == T_NAME && word(&t[i]) != "from" && assigns(&t, i) == 0 {
            owner = word(&t[i]);
        } else if let Some(k) = (1..t.len()).find(|&k| t[k].kind == T_TAG) {
            owner = format!("#{}", word(&t[k]));
        }
    }
    while i < t.len() && t[i].kind != T_END {
        let n = assigns(&t, i);
        if n == 0 {
            i += 1;
            continue;
        }
        let name = String::from_utf8_lossy(&text[t[i].a..t[i + n - 2].b]).into_owned();
        let from = i + n;
        let mut to = from;
        while t[to].kind != T_END && t[to].kind != T_TAG && assigns(&t, to) == 0 {
            to += 1;
        }
        if to > from {
            // Marks and quotes lie outside a token's a..b, so take what stands between the signs.
            let (a, b) = (t[from - 1].b, t[to - 1].b + (t[to - 1].kind == rattle_engine::lexer::T_TEXT) as usize);
            let lead = text[a..b].iter().take_while(|c| **c <= b' ').count();
            let value = String::from_utf8_lossy(&text[a + lead..b]).into_owned();
            out.push(Field { kind, owner: owner.clone(), name, value, start: at + a + lead, end: at + b });
        }
        i = to;
    }
}

pub fn replaced(file: &[u8], field: &Field, value: &str) -> Vec<u8> {
    [&file[..field.start], value.trim().as_bytes(), &file[field.end..]].concat()
}

// How many commands of a game's text fail, with what the engine says of them.
fn trouble(text: &[u8], path: &str, custom: &str) -> (i64, String) {
    let mut app = crate::session::App::new();
    app.custom = custom.to_string();
    let mut out = Vec::new();
    app.load_custom(&mut out);
    out.clear();
    let failed = app.load_text(text, path, &mut out);
    (failed, String::from_utf8_lossy(&out).into_owned())
}

// Puts a value into the file, unless the game would then have more errors than before.
pub fn save(path: &str, custom: &str, field: &Field, value: &str) -> Result<(), String> {
    let old = std::fs::read(path).map_err(|e| format!("파일을 읽지 못했습니다: {e}"))?;
    if !fields(&old).contains(field) {
        return Err("그사이 파일이 바뀌었습니다. 다시 골라 주세요.".into());
    }
    if value.trim().is_empty() || value.contains(['\n', '\r']) || value.contains("//") {
        return Err("값을 한 줄로 적어 주세요.".into());
    }
    let new = replaced(&old, field, value);
    // The value must stay one value: `1 b=2` or a comment would change what follows.
    let same = |a: &Field, b: &Field| a.name == b.name && a.owner == b.owner && a.kind == b.kind;
    let (before, after) = (fields(&old), fields(&new));
    if before.len() != after.len() || !before.iter().zip(&after).all(|(a, b)| same(a, b)) {
        return Err("값으로 쓸 수 없는 글자가 있습니다.".into());
    }
    let (was, is) = (trouble(&old, path, custom), trouble(&new, path, custom));
    if is.0 > was.0 {
        return Err(format!("엔진이 받아들이지 않는 값이라 저장하지 않았습니다.\r\n{}", is.1.trim().replace('\n', "\r\n")));
    }
    std::fs::write(path, new).map_err(|e| format!("파일에 쓰지 못했습니다: {e}"))
}

// What a property means, for the line under the table.
pub fn meaning(name: &str) -> &'static str {
    let base = name.split('.').next().unwrap_or(name);
    match base {
        "pos" => "위치 x,y,z (y가 위쪽)",
        "vel" => "속도 x,y,z (1초에 움직이는 거리)",
        "size" => "크기 x,y,z",
        "yaw" => "좌우로 도는 각도",
        "pitch" => "앞뒤로 기우는 각도",
        "roll" => "옆으로 기우는 각도",
        "color" => "색 0xRRGGBB",
        "body" => "움직임: none, static(고정), dynamic(물리), kinematic(속도로만)",
        "shape" => "모양: box, sphere, mesh, model",
        "mass" => "무게",
        "bounce" => "튀는 정도 0~1",
        "friction" => "마찰",
        "grav" => "중력을 받는 정도 (1이 보통)",
        "drag" => "공기 저항",
        "sensor" => "1이면 부딪히지 않고 닿은 것만 알림",
        "glow" => "1이면 빛의 영향을 받지 않고 밝음",
        "visible" => "0이면 보이지 않음",
        "ttl" => "몇 틱 뒤에 사라지는지 (60틱이 1초, 0은 계속)",
        "tex" => "텍스처 이름",
        "tile" => "텍스처 한 장이 덮는 길이",
        "model" => "모델 이름",
        "scale" => "모델 배율",
        "anim" => "애니메이션 이름",
        "pace" => "애니메이션 빠르기",
        "player" => "몇 번 플레이어의 키를 받는지 (0은 모두)",
        "gravity" => "중력 x,y,z",
        "cam" => "카메라 위치 x,y,z",
        "look" => "카메라가 보는 곳 x,y,z",
        "fov" => "시야각",
        "sky" => "하늘색 0xRRGGBB",
        "rate" => "1초의 틱 수",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_and_replaces() {
        let file = b"// top = 1\nglobal score=0 lives = 3 // note=4\nvar hp=5\nprefab ball #ball body=dynamic size=0.4,0.4,0.4 color=0xff0000\nspawn #wall pos=0,-1.5,2 pos.y=(1 + 2) * 3\nspawn b from ball mesh=x\nrule r on tick {\n  $score = 1;\n}\nworld cam=0,1,2 sky=0x102030\n";
        let all = fields(file);
        let short: Vec<String> = all.iter().map(|f| format!("{} {} {}", f.owner, f.name, f.value)).collect();
        assert_eq!(
            short,
            [
                " score 0", " lives 3", " hp 5", "ball body dynamic", "ball size 0.4,0.4,0.4", "ball color 0xff0000", "#wall pos 0,-1.5,2",
                "#wall pos.y (1 + 2) * 3", "b mesh x", " cam 0,1,2", " sky 0x102030"
            ]
        );
        for f in &all {
            assert_eq!(&file[f.start..f.end], f.value.as_bytes());
        }
        let new = String::from_utf8(replaced(file, &all[1], " 9 ")).unwrap();
        assert!(new.contains("lives = 9 // note=4\nvar"));
        for game in ["courtyard", "platformer", "tag", "workshop"] {
            let text = std::fs::read(format!("../games/{game}.rw")).unwrap();
            assert!(fields(&text).len() > 10, "{game}");
        }
    }

    #[test]
    fn saves_only_what_the_engine_takes() {
        let path = std::env::temp_dir().join(format!("rattle-data-{}.rw", std::process::id()));
        let path = path.to_str().unwrap();
        std::fs::write(path, "global lives=3 // three\nspawn b size=1,1,1 bounce=0.5\n").unwrap();
        let all = || fields(&std::fs::read(path).unwrap());
        save(path, "", &all()[0], "5").unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), "global lives=5 // three\nspawn b size=1,1,1 bounce=0.5\n");
        for bad in ["9", "abc", "1 mass=2", "1 // x", "", "1\n2", "\"", "1 }"] {
            assert!(save(path, "", &all()[2], bad).is_err(), "{bad}");
        }
        assert!(save(path, "", &all()[1], "1,2").is_err());
        let old = all()[1].clone();
        save(path, "", &old, "2,2,2").unwrap();
        assert!(save(path, "", &old, "3,3,3").is_err(), "it has changed since");
        let _ = std::fs::remove_file(path);
    }
}
