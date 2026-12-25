// RattleStudio: the windows for people. Test (debug or shipping), data, chat with the AI, settings.
//   rattle-studio [GAME.rw]       opens the windows
//   rattle-studio --mcp           for any MCP client: joins the AIs in the open studio
//   rattle-studio --picture GAME.rw OUT.png W H     draws one picture with the graphics card, and says how long it takes
//   rattle-studio --bridge PORT   the same for the studio's own AIs
#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]

include!(concat!(env!("OUT_DIR"), "/modules.rs"));

mod assets;
mod chat;
mod data;
mod edit;
#[cfg(windows)]
mod gpu;
#[cfg(not(windows))]
#[path = "no_gpu.rs"]
mod gpu;
mod pack;
mod play;
#[cfg(windows)]
mod pad;
#[cfg(windows)]
mod win;

// In a PC with two graphics cards, Windows gives OpenGL the slow one unless the program's file exports these.
// NVIDIA's and AMD's drivers read them from the file before the program starts, so they can't be a setting.
#[cfg(windows)]
#[used]
#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub static NvOptimusEnablement: u32 = 1;
#[cfg(windows)]
#[used]
#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub static AmdPowerXpressRequestHighPerformance: u32 = 1;
#[cfg(windows)]
std::arch::global_asm!(".section .drectve,\"yn\"", ".ascii \" -export:NvOptimusEnablement,data -export:AmdPowerXpressRequestHighPerformance,data\"", ".text");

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
    if let [first, game, out, w, h] = &words[..]
        && first == "--picture"
    {
        return play::one_picture(game, out, w, h);
    }
    #[cfg(windows)]
    win::main(words.first().cloned());
    #[cfg(not(windows))]
    println!("RattleStudio has windows for Windows only. Here, use rattle-engine.");
}
