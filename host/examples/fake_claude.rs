// Stands in for Claude Code in tests of the chat window: starts the MCP server that the config names, asks it for the
// state of the game, gives a teammate a task if the prompt says `share NAME` and ends one that came to it, adds something to the game on screen, and reports in Claude Code's output format.
//   cargo build --example fake_claude
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};

use rattle_engine::json::{parse, quote};
use rattle_engine::text::Out;

fn quoted(text: &str) -> String {
    let mut out = Out::new();
    quote(&mut out, text.as_bytes());
    String::from_utf8(out.b).unwrap()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let after = |name: &str| args.iter().position(|a| a == name).map(|i| args[i + 1].clone());
    let mut prompt = String::new();
    std::io::stdin().read_to_string(&mut prompt).unwrap();
    let guide = std::fs::read_to_string(after("--append-system-prompt-file").unwrap()).unwrap();
    let own = guide.split("standing instructions:\n").nth(1).unwrap_or("none").trim().to_string();
    let config = parse(&std::fs::read(after("--mcp-config").unwrap()).unwrap()).unwrap();
    let server = config.get(b"mcpServers").and_then(|s| s.get(b"rattle")).unwrap();
    let text = |v: Option<&Vec<u8>>| String::from_utf8(v.unwrap().clone()).unwrap();
    let mut c = Command::new(text(server.text(b"command")));
    if let Some(rattle_engine::json::Json::List(list)) = server.get(b"args") {
        for a in list {
            if let rattle_engine::json::Json::Text(t) = a {
                c.arg(text(Some(t)));
            }
        }
    }
    c.env("RATTLE_STUDIO_TOKEN", text(server.get(b"env").unwrap().text(b"RATTLE_STUDIO_TOKEN")));
    let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut to = child.stdin.take().unwrap();
    let mut from = BufReader::new(child.stdout.take().unwrap());
    println!(r#"{{"type":"system","subtype":"init","session_id":"fake"}}"#);
    let mut last = String::new();
    let call = |tool: &str, arguments: String| format!(r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"{tool}","arguments":{arguments}}}}}"#);
    let mut calls = vec![
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"fake","version":"1"}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"run","arguments":{"commands":"spawn tower size=1,6,1 pos=0,3,0 color=0xff3030\nstate @tower"}}}"#.to_string(),
    ];
    if let Some(name) = prompt.split("share ").nth(1) {
        calls.push(call("team", format!(r#"{{"doing":"나눠 맡기는 중","task":"벽돌 텍스처를 만들어 줘","to":{}}}"#, quoted(name.trim()))));
    } else if let Some((_, rest)) = prompt.split_once("] task ")
        && prompt.contains("is for you")
    {
        let id = rest.split(' ').next().unwrap();
        calls.push(call("team", format!(r#"{{"take":{id},"doing":"벽돌 텍스처"}}"#)));
        calls.push(call("write", r#"{"path":"games/brick.rw","text":"texture brick 16 { color = 0xb05030; }\n"}"#.into()));
        calls.push(call("team", format!(r#"{{"done":{id},"result":"games/brick.rw 의 brick"}}"#)));
    }
    for call in calls {
        std::thread::sleep(std::time::Duration::from_millis(700));
        writeln!(to, "{call}").unwrap();
        last.clear();
        from.read_line(&mut last).unwrap();
    }
    println!(r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","name":"mcp__rattle__run","input":{{"commands":"spawn tower size=1,6,1\ncount"}}}}]}},"session_id":"fake"}}"#);
    let said = format!("받은 말: {} / 개인 지침: {own} / 이어서: {:?} / 엔진: {}", prompt.trim(), after("--resume"), last.trim());
    println!(r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":{}}}]}},"session_id":"fake"}}"#, quoted(&said));
    println!(r#"{{"type":"result","is_error":false,"session_id":"fake"}}"#);
    drop(to);
    let _ = child.wait();
}
