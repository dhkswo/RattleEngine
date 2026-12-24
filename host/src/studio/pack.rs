// A game as one program: a copy of this exe with the game's file and Custom folder behind it. Started, it only plays.
use std::path::Path;

const MARK: &[u8; 16] = b"RattlePackedGame";

pub struct Packed {
    pub name: String,
    pub files: Vec<(String, Vec<u8>)>,
    pub fps: i64, // at most
}

fn word(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
    out.extend_from_slice(bytes);
}

// exe, then name, frames a second and files, then how long those are, then the mark.
pub fn pack(exe: &[u8], game: &Packed) -> Vec<u8> {
    let mut body = Vec::new();
    word(&mut body, game.name.as_bytes());
    word(&mut body, game.fps.to_string().as_bytes());
    for (name, bytes) in &game.files {
        word(&mut body, name.as_bytes());
        word(&mut body, bytes);
    }
    let mut out = exe[..exe.len() - tail(exe)].to_vec();
    out.extend_from_slice(&body);
    out.extend_from_slice(&(body.len() as u64).to_le_bytes());
    out.extend_from_slice(MARK);
    out
}

// Length of what is packed behind an exe, 0 if nothing.
fn tail(exe: &[u8]) -> usize {
    let n = exe.len();
    if n < 24 || &exe[n - 16..] != MARK {
        return 0;
    }
    let body = u64::from_le_bytes(exe[n - 24..n - 16].try_into().unwrap()) as usize;
    if body <= n - 24 { body + 24 } else { 0 }
}

pub fn unpack(exe: &[u8]) -> Option<Packed> {
    let n = tail(exe);
    if n == 0 {
        return None;
    }
    let mut rest = &exe[exe.len() - n..exe.len() - 24];
    let mut next = || -> Option<Vec<u8>> {
        let (size, after) = rest.split_at_checked(8)?;
        let (bytes, after) = after.split_at_checked(u64::from_le_bytes(size.try_into().ok()?) as usize)?;
        rest = after;
        Some(bytes.to_vec())
    };
    let text = |b: Vec<u8>| String::from_utf8(b).ok();
    let name = text(next()?)?;
    let fps = text(next()?)?.parse().ok()?;
    let mut files = Vec::new();
    while let Some(file) = next() {
        files.push((text(file)?, next()?));
    }
    Some(Packed { name, files, fps })
}

// The files that `open` would load, in its order.
pub fn collect(game: &str, custom: &str, fps: i64) -> std::io::Result<Packed> {
    let name = Path::new(game).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut paths = scripts(custom);
    paths.push(game.to_string());
    paths.extend(scripts(&format!("{custom}/{name}")));
    let mut files = Vec::new();
    for path in paths {
        files.push((path.clone(), std::fs::read(&path)?));
    }
    Ok(Packed { name, files, fps })
}

fn scripts(folder: &str) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(folder)
        .map(|all| all.flatten().map(|e| format!("{folder}/{}", e.file_name().to_string_lossy())).filter(|n| n.ends_with(".rw")).collect())
        .unwrap_or_default();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_and_unpacks() {
        let game = collect("../games/tag.rw", "../examples/Custom", 144).unwrap();
        assert_eq!(game.files.len(), 3);
        assert!(unpack(b"MZ a program without a game").is_none());
        let one = pack(b"MZ program", &game);
        let back = unpack(&one).unwrap();
        assert!(one.starts_with(b"MZ program") && back.name == "tag" && back.files == game.files && back.fps == 144);
        // Packing a packed game replaces what was there.
        assert_eq!(pack(&one, &game), one);
        let mut broken = one.clone();
        let n = broken.len();
        broken[n - 20] = 255;
        assert!(unpack(&broken).is_none());
    }
}
