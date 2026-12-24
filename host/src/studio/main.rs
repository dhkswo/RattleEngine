// RattleStudio: the windows for people. Test (debug or shipping), data, chat with the AI, settings.
//   rattle-studio [GAME.rw]       opens the windows
//   rattle-studio --bridge PORT   what Claude Code starts to reach them
#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]

include!(concat!(env!("OUT_DIR"), "/modules.rs"));

mod chat;
mod data;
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
    #[cfg(windows)]
    win::main(words.first().cloned());
    #[cfg(not(windows))]
    println!("RattleStudio has windows for Windows only. Here, use rattle-engine.");
}
