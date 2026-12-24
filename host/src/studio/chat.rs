// The chat window's other half: Claude Code on this computer answers, and works in the game on screen through MCP.
//   studio --starts--> claude -p --starts--> studio --bridge PORT --TCP on this computer only--> the studio's MCP server
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rattle_engine::json::{Json, parse, quote};
use rattle_engine::text::Out;

use crate::play::{Shared, lock};

const TOKEN: &str = "RATTLE_STUDIO_TOKEN";
// How long the game on screen waits after the AI's last command.
const AI_REST_MS: i64 = 1500;

const GUIDE: &str = "You are in the chat window of RattleStudio, working on a RattleEngine game together with a person who may not program. \
Answer in the person's language, briefly and without jargon. Work only through the `rattle` tools. \
The game `main` is the one on the person's screen: `open` a file there when you want them to see it. Try things out in another game, such as game=\"test\", so that theirs is not disturbed. \
Keep games in files with `write`, since what only runs is lost when it closes. The engine can't be changed; what you want to reuse goes into Custom. \
Before you say that something works, check it with `check`, `step`, `expect` and a `shot -`.\n";

pub struct Settings {
    pub folder: PathBuf, // of this program's own files
}

impl Settings {
    pub fn new() -> Settings {
        let base = std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".config")));
        let folder = base.unwrap_or_default().join("RattleStudio");
        let _ = std::fs::create_dir_all(&folder);
        Settings { folder }
    }

    pub fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.folder.join(name)).unwrap_or_default()
    }

    pub fn write(&self, name: &str, text: &str) -> std::io::Result<()> {
        std::fs::write(self.folder.join(name), text)
    }

    // The path that the person gave, or where Claude Code usually is.
    pub fn claude(&self) -> Option<PathBuf> {
        let given = self.read("claude-path.txt");
        if !given.trim().is_empty() {
            return Some(PathBuf::from(given.trim().trim_matches('"')));
        }
        let names: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd"] } else { &["claude"] };
        let mut folders: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            folders.push(Path::new(&home).join(".local").join("bin"));
        }
        if let Some(data) = std::env::var_os("APPDATA") {
            folders.push(Path::new(&data).join("npm"));
        }
        folders.iter().flat_map(|f| names.iter().map(move |n| f.join(n))).find(|p| p.is_file())
    }
}

pub struct Chat {
    pub settings: Settings,
    pub log: Mutex<String>, // new lines for the window to take
    pub busy: AtomicBool,
    session: Mutex<Option<String>>,
    child: Mutex<Option<Child>>,
    port: u16,
    token: String,
}

fn secret() -> String {
    // RandomState is seeded by the system's random numbers.
    (0..4).map(|i| {
        let mut h = RandomState::new().build_hasher();
        h.write_u32(i);
        format!("{:016x}", h.finish())
    }).collect()
}

impl Chat {
    pub fn new(shared: Arc<Shared>, settings: Settings) -> std::io::Result<Arc<Chat>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let token = secret();
        let expected = token.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (shared, expected) = (shared.clone(), expected.clone());
                std::thread::spawn(move || serve(stream, &shared, &expected));
            }
        });
        Ok(Arc::new(Chat { settings, log: Mutex::default(), busy: AtomicBool::new(false), session: Mutex::default(), child: Mutex::default(), port, token }))
    }

    pub fn say(&self, text: &str) {
        lock(&self.log).push_str(text);
    }

    pub fn forget(&self) {
        *lock(&self.session) = None;
    }

    pub fn stop(&self) {
        if let Some(child) = lock(&self.child).as_mut() {
            let _ = child.kill();
        }
    }

    // Asks in the background. The answer comes into `log`.
    pub fn ask(self: &Arc<Chat>, prompt: String) {
        if self.busy.swap(true, Ordering::Relaxed) {
            return;
        }
        self.say(&format!("\n나: {prompt}\n\n"));
        let me = self.clone();
        std::thread::spawn(move || {
            if let Err(why) = me.talk(&prompt) {
                me.say(&format!("[{why}]\n"));
            }
            *lock(&me.child) = None;
            me.busy.store(false, Ordering::Relaxed);
        });
    }

    fn talk(&self, prompt: &str) -> Result<(), String> {
        let claude = self.settings.claude().ok_or("Claude Code를 찾지 못했습니다. 설치한 뒤 로그인하거나, 설정 창에 claude 파일의 위치를 적어 주세요.")?;
        let bad = |e: std::io::Error| format!("실행하지 못했습니다: {e}");
        let instructions = self.settings.read("instructions.md");
        let mut guide = String::from(GUIDE);
        if !instructions.trim().is_empty() {
            guide += &format!("\nThe person's own standing instructions:\n{instructions}\n");
        }
        self.settings.write("prompt.md", &guide).map_err(bad)?;
        self.settings.write("mcp.json", &self.config()).map_err(bad)?;
        let mut c = Command::new(&claude);
        c.args(["-p", "--output-format", "stream-json", "--verbose", "--strict-mcp-config", "--tools", "", "--allowedTools", "mcp__rattle"]);
        c.arg("--mcp-config").arg(self.settings.folder.join("mcp.json"));
        c.arg("--append-system-prompt-file").arg(self.settings.folder.join("prompt.md"));
        if let Some(id) = lock(&self.session).as_ref() {
            c.args(["--resume", id]);
        }
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // no console window
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(bad)?;
        let (mut input, output, mut errors) = (child.stdin.take().unwrap(), child.stdout.take().unwrap(), child.stderr.take().unwrap());
        *lock(&self.child) = Some(child);
        let trouble = std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = errors.read_to_end(&mut text);
            String::from_utf8_lossy(&text).into_owned()
        });
        let _ = input.write_all(prompt.as_bytes());
        drop(input);
        let mut ended = false;
        for line in BufReader::new(output).split(b'\n').map_while(Result::ok) {
            if let Some(message) = parse(&line) {
                ended = self.hear(&message) || ended;
            }
        }
        let trouble = trouble.join().unwrap_or_default();
        if let Some(mut child) = lock(&self.child).take() {
            let _ = child.wait();
        }
        if ended { Ok(()) } else { Err(format!("답이 끝까지 오지 않았습니다. {}", trouble.trim())) }
    }

    fn config(&self) -> String {
        let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let mut out = Out::new();
        out.s(b"{\"mcpServers\":{\"rattle\":{\"command\":");
        quote(&mut out, exe.as_bytes());
        out.s(format!(",\"args\":[\"--bridge\",\"{}\"],\"env\":{{\"{TOKEN}\":\"{}\"}}}}}}}}", self.port, self.token).as_bytes());
        String::from_utf8_lossy(&out.b).into_owned()
    }

    // One line of Claude Code's output. True for the last.
    fn hear(&self, m: &Json) -> bool {
        let text = |j: &Json, key: &[u8]| j.text(key).map(|t| String::from_utf8_lossy(t).into_owned());
        if let Some(id) = text(m, b"session_id") {
            *lock(&self.session) = Some(id);
        }
        match text(m, b"type").as_deref() {
            Some("assistant") => {
                if let Some(Json::List(parts)) = m.get(b"message").and_then(|m| m.get(b"content")) {
                    for part in parts {
                        if let Some(said) = text(part, b"text") {
                            self.say(&format!("AI: {said}\n"));
                        }
                        if let Some(tool) = text(part, b"name") {
                            let input = part.get(b"input");
                            let what = input.and_then(|i| text(i, b"commands").or_else(|| text(i, b"path"))).unwrap_or_default();
                            let first = what.lines().next().unwrap_or_default();
                            let more = what.lines().count().saturating_sub(1);
                            let more = if more > 0 { format!(" 외 {more}줄") } else { String::new() };
                            self.say(&format!("  · {} {first}{more}\n", tool.trim_start_matches("mcp__rattle__")));
                        }
                    }
                }
                false
            }
            Some("result") => {
                if matches!(m.get(b"is_error"), Some(Json::Plain(t)) if t == b"true") {
                    self.say("[Claude Code가 오류로 끝났습니다. 위 내용을 확인해 주세요. 로그인이 필요하면 명령 창에서 claude 를 한 번 실행하세요.]\n");
                }
                true
            }
            _ => false,
        }
    }
}

// The studio's end of the bridge. Whoever connects has to know the token first.
fn serve(stream: TcpStream, shared: &Shared, expected: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let Ok(copy) = stream.try_clone() else { return };
    let mut writer = stream;
    let mut reader = BufReader::new(copy);
    let mut first = Vec::new();
    if (&mut reader).take(200).read_until(b'\n', &mut first).is_err() || first.trim_ascii() != expected.as_bytes() {
        return;
    }
    let _ = writer.set_read_timeout(None);
    for line in reader.split(b'\n').map_while(Result::ok) {
        if line.is_empty() {
            continue;
        }
        let on_screen = touches_main(&line);
        if on_screen {
            shared.ai_until.store(shared.now() + 600_000, Ordering::Relaxed);
        }
        let answer = lock(&shared.server).answer(&line);
        if on_screen {
            shared.ai_until.store(shared.now() + AI_REST_MS, Ordering::Relaxed);
        }
        if let Some(mut out) = answer {
            out.push(b'\n');
            if writer.write_all(&out).is_err() {
                return;
            }
        }
    }
}

fn touches_main(line: &[u8]) -> bool {
    let Some(m) = parse(line) else { return false };
    let Some(params) = m.get(b"params") else { return false };
    let game = params.get(b"arguments").and_then(|a| a.text(b"game"));
    params.text(b"name").is_some_and(|n| n == b"run") && game.is_none_or(|g| g.is_empty() || g == b"main")
}

// `--bridge PORT`: carries lines between Claude Code and the studio.
pub fn bridge(port: &str) {
    let token = std::env::var(TOKEN).unwrap_or_default();
    let Some(mut to) = port.parse().ok().and_then(|p: u16| TcpStream::connect(("127.0.0.1", p)).ok()) else {
        eprintln!("RattleStudio is not open");
        return;
    };
    let Ok(mut from) = to.try_clone() else { return };
    if to.write_all(format!("{token}\n").as_bytes()).is_err() {
        return;
    }
    let _ = to.set_nodelay(true);
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin(), &mut to);
        let _ = to.shutdown(std::net::Shutdown::Write);
    });
    let mut out = std::io::stdout();
    let mut chunk = [0u8; 65536];
    while let Ok(n) = from.read(&mut chunk) {
        if n == 0 || out.write_all(&chunk[..n]).and_then(|_| out.flush()).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::App;

    #[test]
    fn only_with_the_token() {
        let shared = Shared::new(App::new());
        let settings = Settings { folder: std::env::temp_dir().join(format!("rattle-chat-{}", std::process::id())) };
        std::fs::create_dir_all(&settings.folder).unwrap();
        let chat = Chat::new(shared.clone(), settings).unwrap();
        let ask = |token: &str| {
            let mut s = TcpStream::connect(("127.0.0.1", chat.port)).unwrap();
            let call = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"run","arguments":{"commands":"global seen=1"}}}"#;
            let _ = s.write_all(format!("{token}\n{call}\n").as_bytes());
            let _ = s.shutdown(std::net::Shutdown::Write);
            let mut out = String::new();
            let _ = s.read_to_string(&mut out);
            out
        };
        assert_eq!(ask("wrong"), "");
        assert!(lock(&shared.server).games[0].app.engine.world.globals.is_empty());
        assert!(ask(&chat.token).contains("\"text\":\"ok\\n\""));
        assert_eq!(lock(&shared.server).games[0].app.engine.world.globals.len(), 1);
        assert!(shared.ai_until.load(Ordering::Relaxed) > 0);
        assert!(parse(chat.config().as_bytes()).is_some());
        let _ = std::fs::remove_dir_all(&chat.settings.folder);
    }

    #[test]
    fn reads_the_stream() {
        let shared = Shared::new(App::new());
        let settings = Settings { folder: std::env::temp_dir() };
        let chat = Chat::new(shared, settings).unwrap();
        let lines = [
            r#"{"type":"system","subtype":"init","session_id":"abc"}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__rattle__run","input":{"commands":"open games/tag.rw\ncheck"}}]},"session_id":"abc"}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"됐어요"}]},"session_id":"abc"}"#,
            r#"{"type":"result","is_error":false,"result":"됐어요","session_id":"abc"}"#,
        ];
        let ends: Vec<bool> = lines.iter().map(|l| chat.hear(&parse(l.as_bytes()).unwrap())).collect();
        assert_eq!(ends, [false, false, false, true]);
        assert_eq!(*lock(&chat.log), "  · run open games/tag.rw 외 1줄\nAI: 됐어요\n");
        assert_eq!(lock(&chat.session).as_deref(), Some("abc"));
    }
}
