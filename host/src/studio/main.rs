// RattleStudio: the windows for people. Test (debug or shipping), data, chat with the AI, settings.
//   rattle-studio [GAME.rw]       opens the windows
//   rattle-studio --mcp           for any MCP client: joins the AIs in the open studio
//   rattle-studio --bridge PORT   the same for the studio's own AIs
#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]

include!(concat!(env!("OUT_DIR"), "/modules.rs"));

mod assets;
mod chat;
mod data;
mod edit;
mod pack;
mod play;
#[cfg(windows)]
mod win;

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    if let [first, port] = &words[..]
        && first == "--bridge"
    {
        return chat::bridge(port);
    }
    if words == ["--mcp"] {
        return chat::visit();
    }
    #[cfg(windows)]
    win::main(words.first().cloned());
    #[cfg(not(windows))]
    println!("RattleStudio has windows for Windows only. Here, use rattle-engine.");
}
