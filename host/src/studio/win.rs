// The windows themselves, in plain Win32. All state is on the UI thread; the game runs on its own (play.rs).
use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Media::Audio::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::{SS_ENDELLIPSIS, SS_LEFTNOWORDWRAP};
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::{DragAcceptFiles, BIF_NEWDIALOGSTYLE, BROWSEINFOW, ShellExecuteW, SHBrowseForFolderW, SHGetPathFromIDListW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::chat::{self, Agent, Chat, Settings};
use crate::data;
use crate::pack;
use crate::play::{self, Input, Shared, lock};
use crate::session::App;

#[path = "panels.rs"]
mod panels;
use panels::*;
#[path = "desk.rs"]
mod desk;

const GAMES: &str = "게임 (*.rw)\0*.rw\0\0";

const OPEN: usize = 1;
const RUN: usize = 2;
const STEP: usize = 3;
const RESTART: usize = 4;
const SHIP: usize = 5;
const PLAY: usize = 6;
const CHAT: usize = 7;
const SETTINGS: usize = 8;
const EXPORT: usize = 9;
const SELECT: usize = 10;
const MOVE: usize = 11;
const TURN: usize = 12;
const SIZE: usize = 13;
const SNAP: usize = 14;
const GAME_VIEW: usize = 15;
const THINGS: usize = 16;
const UNDO: usize = 17;
const REDO: usize = 18;
const GRID: usize = 19;
const MARKS: usize = 25;
const CARD: usize = 26;
const QUALITY: usize = 27;
const LIST: usize = 20;
const PROPS: usize = 21;
const VALUE: usize = 22;
const FILES: usize = 23;
const ASSETS: usize = 24;
const TAB_LOG: usize = 50;
const TAB_FILES: usize = 51;
const TAB_ASSETS: usize = 52;
const TAB_PROPS: usize = 53;
const TROUBLE: usize = 54;
const CLEAR: usize = 55;
const OPEN_FILE: usize = 56;
const NEW: usize = 57;
const NOTEPAD: usize = 58;
const LISTEN: usize = 59;
const USE: usize = 60;
const TAB_PACE: usize = 61;
const TAB_PAST: usize = 62;
const PAST: usize = 63;
const SEND: usize = 30;
const STOP: usize = 31;
const FRESH: usize = 32;
const WHO: usize = 33;
const ADD: usize = 34;
const REMOVE: usize = 35;
const RENAME: usize = 36;
const SAVE: usize = 40;
const BROWSE: usize = 41;
const SIGN_IN: usize = 42;
const FRAME: u32 = WM_APP + 1;

struct Ui {
    shared: Arc<Shared>,
    chat: Option<Arc<Chat>>, // none in a packed game
    dpi: i32,
    fonts: [HFONT; 2], // for words and for code
    fly: Fly,
    busy: usize, // how many AIs were at work
    packed: bool,
    shipping: bool,
    old_place: RECT,
    main: HWND,
    view: HWND,
    buttons: Vec<HWND>,
    status: HWND,
    log: HWND,
    command: HWND,
    docks: Docks,
    mouse: (f64, f64), // where it was over the picture
    talk: HWND,
    told: HWND,
    ask: HWND,
    talk_buttons: Vec<HWND>,
    who: HWND, // the list: the board, then each AI
    name: HWND,
    role: HWND,
    talks: Vec<(usize, String)>, // what each AI's conversation shows so far, by member
    listed: Vec<String>,
    shown: usize, // member whose conversation is on screen, or 0 for the board
    board: (i64, Vec<(usize, bool)>), // what the board was made from
    settings: HWND,
    instructions: HWND,
    custom: HWND,
    claude: HWND,
    fps: HWND,
    settings_rest: Vec<HWND>, // labels and buttons, in order
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

// Windows calls back into window procedures while a call is running, so nothing here may hold the state over a call
// that sends messages. `with` is for reading and writing fields only.
fn with<T>(f: impl FnOnce(&mut Ui) -> T) -> Option<T> {
    UI.with(|u| u.try_borrow_mut().ok().and_then(|mut u| u.as_mut().map(f)))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn narrow(text: &[u16]) -> String {
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

fn text_of(window: HWND) -> String {
    unsafe {
        let mut buffer = vec![0u16; GetWindowTextLengthW(window) as usize + 1];
        GetWindowTextW(window, buffer.as_mut_ptr(), buffer.len() as i32);
        narrow(&buffer)
    }
}

fn set_text(window: HWND, text: &str) {
    if text_of(window) != text {
        unsafe { SetWindowTextW(window, wide(text).as_ptr()) };
    }
}

fn lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

// Adds to the end of a text box, and forgets the oldest once it is long.
fn append(window: HWND, text: &str) {
    if text.is_empty() {
        return;
    }
    unsafe {
        let length = GetWindowTextLengthW(window);
        if length > 200_000 {
            SendMessageW(window, EM_SETSEL, 0, 100_000);
            SendMessageW(window, EM_REPLACESEL, 0, wide("").as_ptr() as LPARAM);
        }
        let end = GetWindowTextLengthW(window);
        SendMessageW(window, EM_SETSEL, end as usize, end as isize);
        SendMessageW(window, EM_REPLACESEL, 0, wide(&lines(text)).as_ptr() as LPARAM);
    }
}

fn message(owner: HWND, text: &str) {
    unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide("RattleStudio").as_ptr(), MB_OK | MB_ICONINFORMATION) };
}

struct Maker {
    instance: HINSTANCE,
    font: HFONT,
}

impl Maker {
    fn control(&self, parent: HWND, class: &str, text: &str, style: u32, id: usize) -> HWND {
        unsafe {
            let style = WS_CHILD | WS_VISIBLE | style;
            let w = CreateWindowExW(0, wide(class).as_ptr(), wide(text).as_ptr(), style, 0, 0, 10, 10, parent, id as HMENU, self.instance, null());
            SendMessageW(w, WM_SETFONT, self.font as usize, 1);
            w
        }
    }

    fn button(&self, parent: HWND, text: &str, id: usize) -> HWND {
        self.control(parent, "BUTTON", text, WS_TABSTOP | BS_OWNERDRAW as u32, id)
    }

    fn many_lines(&self, parent: HWND, read_only: bool) -> HWND {
        let only = if read_only { ES_READONLY as u32 } else { WS_TABSTOP };
        let w = self.control(parent, "EDIT", "", WS_VSCROLL | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32 | only, 0);
        dark(w);
        unsafe { SendMessageW(w, EM_SETLIMITTEXT, 1_000_000, 0) };
        w
    }

    fn one_line(&self, parent: HWND) -> HWND {
        self.control(parent, "EDIT", "", WS_TABSTOP | ES_AUTOHSCROLL as u32, 0)
    }

    fn window(&self, class: &str, title: &str, width: i32, height: i32) -> HWND {
        unsafe {
            let w = CreateWindowExW(
                0, wide(class).as_ptr(), wide(title).as_ptr(), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, CW_USEDEFAULT, CW_USEDEFAULT, width, height,
                null_mut(), null_mut(), self.instance, null(),
            );
            dark(w);
            w
        }
    }
}

fn place(window: HWND, x: i32, y: i32, width: i32, height: i32) {
    unsafe { MoveWindow(window, x, y, width.max(1), height.max(1), 1) };
}

pub fn main(game: Option<String>) {
    let exe = std::env::current_exe().unwrap_or_default();
    let packed = std::fs::read(&exe).ok().and_then(|bytes| pack::unpack(&bytes));
    let settings = Settings::new();
    desk::tell_of_crashes(settings.folder.clone());
    let mut app = App::new();
    let game = if packed.is_none() { prepare(&exe, &settings, &mut app, game) } else { String::new() };
    let shared = Shared::new(app);
    unsafe {
        let instance = GetModuleHandleW(null());
        let controls = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_LISTVIEW_CLASSES };
        InitCommonControlsEx(&controls);
        for (name, procedure) in [
            ("RattleMain", main_window as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT),
            ("RattleView", view_window), ("RattlePicture", picture_window), ("RattleChat", chat_window), ("RattleSettings", settings_window),
        ] {
            let name = wide(name);
            let mut class: WNDCLASSW = zeroed();
            class.style = CS_HREDRAW | CS_VREDRAW;
            class.lpfnWndProc = Some(procedure);
            class.hInstance = instance;
            class.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            class.hbrBackground = CreateSolidBrush(rgb(BACK));
            class.lpszClassName = name.as_ptr();
            RegisterClassW(&class);
        }
        let main = Maker { instance, font: null_mut() }.window("RattleMain", "RattleStudio", 1360, 840);
        let dpi = GetDpiForWindow(main).max(96) as i32;
        let fonts = desk::fonts(dpi);
        let (ui_font, mono) = (fonts[0], fonts[1]);
        let make = Maker { instance, font: ui_font };
        let s = |n: i32| n * dpi / 96;
        SetWindowPos(main, null_mut(), 0, 0, s(1360), s(840), SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        let view = make.control(main, "RattleView", "", 0, 0);
        let names = [
            ("열기", OPEN), ("▶ 실행", PLAY), ("일시정지", RUN), ("한 틱", STEP), ("선택", SELECT), ("이동", MOVE), ("회전", TURN), ("크기", SIZE),
            ("맞춤", SNAP), ("격자", GRID), ("표시", MARKS), ("게임 카메라", GAME_VIEW), ("+ 추가", THINGS), ("되돌리기", UNDO), ("다시", REDO), ("쉬핑으로 보기", SHIP),
            ("exe로 내보내기", EXPORT), ("설정", SETTINGS),
        ];
        let buttons = names.iter().map(|(t, id)| make.button(main, t, *id)).collect();
        let status = make.control(main, "STATIC", "", SS_LEFTNOWORDWRAP | SS_ENDELLIPSIS, 0);
        let log = make.many_lines(main, true);
        let command = make.one_line(main);
        SendMessageW(log, WM_SETFONT, mono as usize, 1);
        SendMessageW(command, WM_SETFONT, mono as usize, 1);
        SendMessageW(command, EM_SETCUEBANNER, 1, wide("엔진 명령을 적고 Enter (예: help)").as_ptr() as LPARAM);

        let docks = make_docks(&make, main, dpi, &settings.read("layout.txt"));
        SendMessageW(docks.editor, WM_SETFONT, mono as usize, 1);

        let talk = make.control(main, "RattleChat", "", WS_CLIPCHILDREN, 0);
        let told = make.many_lines(talk, true);
        let ask = make.many_lines(talk, false);
        let talk_buttons = vec![make.button(talk, "보내기", SEND), make.button(talk, "멈추기", STOP), make.button(talk, "새 대화", FRESH),
            make.button(talk, "AI 추가", ADD), make.button(talk, "AI 빼기", REMOVE), make.button(talk, "바꾸기", RENAME),
            make.control(talk, "STATIC", "이름", 0, 0), make.control(talk, "STATIC", "역할", 0, 0)];
        let who = make.control(talk, "LISTBOX", "", WS_TABSTOP | WS_VSCROLL | WS_BORDER | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32, WHO);
        let name = make.one_line(talk);
        let role = make.one_line(talk);
        SendMessageW(role, EM_SETCUEBANNER, 1, wide("예: 맵을 만든다. 비워 두어도 됩니다").as_ptr() as LPARAM);
        SendMessageW(ask, EM_SETCUEBANNER, 1, wide("게임에 대해 부탁해 보세요").as_ptr() as LPARAM);

        let options = make.window("RattleSettings", "설정", s(700), s(620));
        let label = |t: &str| make.control(options, "STATIC", t, 0, 0);
        let settings_rest = vec![
            label("개인 지침 (AI가 대화할 때마다 따릅니다. 예: 존댓말로 짧게 답해 줘)"),
            label("Custom 폴더 (직접 만든 함수, 에셋, 규칙을 모든 게임에 붙입니다)"),
            make.button(options, "찾기", BROWSE),
            label("Claude Code 파일의 위치 (비워 두면 자동으로 찾습니다)"),
            make.button(options, "저장", SAVE),
            label("최대 FPS (10에서 500, 0은 무제한. 높이면 움직임이 부드러워지고, 느린 PC에서는 그만큼 그림이 흐려집니다)"),
            make.button(options, "Claude 로그인", SIGN_IN),
            make.button(options, "", CARD),
            make.button(options, "", QUALITY),
        ];
        let instructions = make.many_lines(options, false);
        let custom = make.one_line(options);
        let claude = make.one_line(options);
        let fps = make.one_line(options);
        let most = play::read_fps(&settings.read("max-fps.txt")).unwrap_or(60);
        shared.max_fps.store(packed.as_ref().map_or(most, |p| p.fps), Ordering::Relaxed);
        set_text(fps, &most.to_string());
        shared.use_gpu.store(settings.read("gpu.txt").trim() != "off", Ordering::Relaxed);
        set_text(settings_rest[7], card_words(&shared));
        shared.quality.store(QUALITIES.iter().position(|q| q.0 == settings.read("quality.txt").trim()).unwrap_or(0) as i64, Ordering::Relaxed);
        set_text(settings_rest[8], quality_words(&shared));
        set_text(instructions, &lines(&settings.read("instructions.md")));
        set_text(custom, settings.read("custom.txt").trim());
        set_text(claude, settings.read("claude-path.txt").trim());

        let is_packed = packed.is_some();
        let window = if is_packed { String::new() } else { settings.read("window.txt") };
        DragAcceptFiles(main, !is_packed as i32);
        let chat = if is_packed { None } else { Chat::new(shared.clone(), settings).ok() };
        UI.set(Some(Ui {
            shared: shared.clone(), chat, dpi, fonts, fly: Fly::default(), busy: 0, packed: is_packed, shipping: is_packed, old_place: zeroed(), main, view, buttons,
            status, log, command, docks, mouse: (0.0, 0.0), talk, told, ask,
            talk_buttons, who, name, role, talks: Vec::new(), listed: Vec::new(), shown: usize::MAX, board: (-1, Vec::new()), settings: options, instructions, custom, claude, fps, settings_rest,
        }));
        choose_ai(1);
        if let Some(p) = packed {
            set_text(main, &p.name);
            shared.send(Input::Packed(p));
        } else if !game.is_empty() {
            shared.send(Input::Open(game));
        }
        let (copy, target) = (shared.clone(), main as isize);
        let player = std::thread::Builder::new().name(desk::GAME.into()).spawn(move || play::run(copy, || {
            PostMessageW(target as HWND, FRAME, 0, 0);
        })).expect("a thread");
        let copy = shared.clone();
        std::thread::spawn(move || sound(&copy));
        arrange_main();
        desk::show_in_place(main, &window);
        SetFocus(view);
        SetTimer(main, 1, 100, None);
        let mut m: MSG = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            // The wheel is for what is under the mouse, whatever has the focus.
            if m.message == WM_MOUSEWHEEL {
                let under = WindowFromPoint(m.pt);
                if GetWindowThreadProcessId(under, null_mut()) == GetWindowThreadProcessId(main, null_mut()) {
                    m.hwnd = under;
                }
            }
            let form = with(|u| u.settings).unwrap_or(null_mut());
            if !typed(&m) && IsDialogMessageW(form, &m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        shared.send(Input::Quit);
        with(|u| u.chat.clone()).flatten().inspect(|c| c.stop());
        let _ = player.join();
    }
}

// Chooses the folder to work in, puts the example games there if it has none, and returns the game to open.
fn prepare(exe: &std::path::Path, settings: &Settings, app: &mut App, game: Option<String>) -> String {
    let game = game.map(|g| std::path::absolute(&g).unwrap_or(g.into()).to_string_lossy().into_owned());
    if let Some(folder) = exe.parent() {
        let _ = std::env::set_current_dir(folder);
    }
    if !std::path::Path::new("games").exists() && std::fs::create_dir("games").is_ok() {
        for name in crate::library::names().iter().filter(|n| n.starts_with("games/")) {
            let _ = std::fs::write(name, crate::library::file(name).unwrap_or_default());
        }
    }
    let custom = settings.read("custom.txt").trim().to_string();
    app.custom = if custom.is_empty() { "Custom".into() } else { custom };
    if app.custom == "Custom" {
        let _ = std::fs::create_dir_all("Custom");
    }
    game.unwrap_or_else(|| "games/tag.rw".into())
}

// Enter in the command line and in the chat's box.
fn typed(m: &MSG) -> bool {
    if m.message != WM_KEYDOWN {
        return false;
    }
    let Some((command, ask, value, shared, main)) = with(|u| (u.command, u.ask, u.docks.editor, u.shared.clone(), u.main)) else { return false };
    if m.hwnd == value && m.wParam == VK_ESCAPE as usize {
        close_editor(false);
        return true;
    }
    if seek_key(m.hwnd, m.wParam) {
        return true;
    }
    if m.wParam != VK_RETURN as usize {
        let mut class = [0u16; 16];
        unsafe { GetClassNameW(m.hwnd, class.as_mut_ptr(), 16) };
        let ours = unsafe { GetAncestor(m.hwnd, GA_ROOT) } == main;
        return ours && shortcut(m.wParam, narrow(&class).eq_ignore_ascii_case("edit"));
    }
    if m.hwnd == command {
        let text = text_of(command);
        if !text.trim().is_empty() {
            shared.send(Input::Command(text));
            set_text(command, "");
        }
        return true;
    }
    if m.hwnd == value {
        close_editor(true);
        return true;
    }
    if m.hwnd == ask && unsafe { GetKeyState(VK_SHIFT as i32) } >= 0 {
        send();
        return true;
    }
    false
}

fn physical(code: usize) -> Option<&'static str> {
    let code = code as u16;
    let name = match code {
        VK_LEFT => "left", VK_RIGHT => "right", VK_UP => "up", VK_DOWN => "down", VK_SPACE => "space", VK_SHIFT => "shift", VK_CONTROL => "ctrl",
        VK_RETURN => "enter",
        _ => {
            let c = (code as u8 as char).to_ascii_lowercase().to_string();
            return if code < 128 { play::KEYS.iter().find(|k| **k == c).copied() } else { None };
        }
    };
    play::KEYS.iter().find(|k| **k == name).copied()
}

// ---- the test window ----

fn arrange_main() {
    close_editor(true);
    let Some((main, view, dpi, bare, buttons)) = with(|u| (u.main, u.view, u.dpi, u.shipping, u.buttons.clone())) else {
        return;
    };
    unsafe {
        let mut r: RECT = zeroed();
        GetClientRect(main, &mut r);
        let s = |n: i32| n * dpi / 96;
        // Everything but the picture goes when the game is shown as it ships. `arrange_docks` hides what isn't on top.
        let mut child = GetWindow(main, GW_CHILD);
        let editor = with(|u| u.docks.editor).unwrap_or(null_mut());
        while !child.is_null() {
            if child != view && child != editor && (bare || GetWindowLongPtrW(child, GWLP_ID) < TAB_LOG as isize && GetWindowLongPtrW(child, GWLP_ID) > 0) {
                ShowWindow(child, if bare { SW_HIDE } else { SW_SHOWNA });
            }
            child = GetWindow(child, GW_HWNDNEXT);
        }
        if bare {
            place(view, 0, 0, r.right, r.bottom);
        } else {
            // Files and playing at the left, tools next to them, and what opens other windows at the right.
            let widths = [52, 92, 76, 56, 50, 50, 50, 50, 50, 50, 50, 88, 64, 72, 48, 100, 108, 52];
            let gaps = [14, 3, 3, 14, 3, 3, 3, 14, 3, 3, 3, 14, 3, 3, 0, 3, 3, 0];
            // A narrow window gets narrower buttons.
            let all: i32 = widths.iter().chain(&gaps).sum::<i32>() + 16;
            let s = |n: i32| s(n).min(n * r.right / all);
            let mut x = s(8);
            for (i, b) in buttons.iter().enumerate() {
                if i == 15 {
                    let rest: i32 = (15..18).map(|k| widths[k] + gaps[k]).sum();
                    x = (r.right - s(rest + 8)).max(x + s(14));
                }
                place(*b, x, 7 * dpi / 96, s(widths[i]), 28 * dpi / 96);
                x += s(widths[i] + gaps[i]);
            }
            arrange_docks(&r);
        }
        GetClientRect(view, &mut r);
        with(|u| *lock(&u.shared.size) = (r.right.max(0) as usize, r.bottom.max(0) as usize));
        InvalidateRect(view, null(), 0);
    }
}

fn ship(on: bool) {
    let Some((main, view, shared, packed, old)) = with(|u| (u.main, u.view, u.shared.clone(), u.packed, u.old_place)) else { return };
    if packed {
        return;
    }
    unsafe {
        if on {
            let mut r: RECT = zeroed();
            GetWindowRect(main, &mut r);
            let mut info: MONITORINFO = zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(MonitorFromWindow(main, MONITOR_DEFAULTTONEAREST), &mut info);
            with(|u| (u.old_place, u.shipping) = (r, true));
            SetWindowLongPtrW(main, GWL_STYLE, (WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN) as isize);
            let m = info.rcMonitor;
            SetWindowPos(main, null_mut(), m.left, m.top, m.right - m.left, m.bottom - m.top, SWP_FRAMECHANGED | SWP_NOZORDER);
        } else {
            with(|u| u.shipping = false);
            SetWindowLongPtrW(main, GWL_STYLE, (WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_CLIPCHILDREN) as isize);
            SetWindowPos(main, null_mut(), old.left, old.top, old.right - old.left, old.bottom - old.top, SWP_FRAMECHANGED | SWP_NOZORDER);
        }
        // Shipping is the game as a player gets it: from the start, without tools, and a fault doesn't stop it.
        shared.send(Input::Debug(!on));
        shared.send(Input::Restart);
        arrange_main();
        SetFocus(view);
    }
}

fn refresh_status() {
    let Some((shared, chat, status, run, main, packed)) = with(|u| {
        (u.shared.clone(), u.chat.clone(), u.status, u.buttons[2], u.main, u.packed)
    }) else {
        return;
    };
    let s = lock(&shared.status).clone();
    if packed {
        return;
    }
    refresh_docks(&shared);
    let (playing, note) = with(|u| (u.docks.scene.playing, u.docks.scene.note.lines().next().unwrap_or("").to_string())).unwrap_or_default();
    let state = if s.over { "끝남" } else if s.ai { "AI가 작업 중이라 잠시 멈춤" } else if s.running { "실행 중" } else if playing { "일시정지" } else { "편집 중" };
    let mut text = format!("{state}   틱 {}   물체 {}개", s.tick, s.entities);
    if playing {
        text += &format!("   {}프레임/초   그리기 {}ms", s.fps, s.draw_ms);
    }
    if !note.is_empty() {
        text += &format!("   |   {note}");
    }
    if playing && !s.keys.is_empty() {
        text += &format!("   |   키 {}", s.keys);
    }
    set_text(status, &text);
    set_text(run, if playing && !s.running && !s.over { "계속" } else { "일시정지" });
    set_text(main, &if s.game.is_empty() { "RattleStudio".to_string() } else { format!("RattleStudio - {}", s.game) });
    let news = std::mem::take(&mut *lock(&shared.log));
    add_log(&news);
    if let Some(chat) = chat {
        refresh_talk(&chat);
    }
}

unsafe extern "system" fn main_window(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    if let Some(done) = painted(m, a, b) {
        return done;
    }
    unsafe {
        match m {
            WM_SIZE => arrange_main(),
            FRAME => {
                if let Some(view) = with(|u| u.view) {
                    InvalidateRect(view, null(), 0);
                }
            }
            WM_TIMER => refresh_status(),
            WM_NOTIFY => return notified(b),
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE if pull(w, m, b) => {}
            WM_SETCURSOR if a as HWND == w && pull(w, m, b) => return 1,
            WM_COMMAND if a >> 16 == EN_CHANGE as usize && with(|u| u.docks.filter == b as HWND) == Some(true) => filter_log(),
            WM_COMMAND if a >> 16 == EN_CHANGE as usize && with(|u| u.docks.seek.contains(&(b as HWND))) == Some(true) => {
                if let Some(shared) = with(|u| u.shared.clone()) {
                    refresh_low(&shared);
                }
            }
            WM_COMMAND if a & 0xffff == VALUE && a >> 16 == EN_KILLFOCUS as usize => close_editor(true),
            WM_COMMAND if a >> 16 == 0 && b != 0 => press(a & 0xffff),
            WM_GETMINMAXINFO => {
                if let Some(dpi) = with(|u| u.dpi) {
                    (*(b as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 1000 * dpi / 96, y: 600 * dpi / 96 };
                }
            }
            WM_DROPFILES => {
                if let Some(shared) = with(|u| u.shared.clone()) {
                    desk::dropped(w, &shared, a);
                }
            }
            WM_DPICHANGED => desk::sharpness(w, (a & 0xffff).max(96) as i32, b as *const RECT),
            // Alt turns the view. By itself it would open the window's menu, which then waits for a key.
            WM_SYSCOMMAND if a & 0xfff0 == SC_KEYMENU as usize && b == 0 => {}
            WM_DESTROY => {
                desk::keep_place(w);
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(w, m, a, b),
        }
        0
    }
}

fn press(id: usize) {
    let Some((shared, main, view, settings)) = with(|u| (u.shared.clone(), u.main, u.view, u.settings)) else { return };
    if pressed(&shared, main, id) {
        return;
    }
    unsafe {
        match id {
            OPEN => {
                if let Some(path) = choose(main, "", GAMES, "") {
                    shared.send(Input::Open(path));
                }
            }
            RUN => {
                let s = lock(&shared.status).clone();
                shared.send(if s.over { Input::Restart } else { Input::Run(!s.running) });
            }
            STEP => shared.send(Input::Step),
            RESTART => shared.send(Input::Restart),
            SHIP => return ship(true),
            SETTINGS => return front(settings),
            EXPORT => export(main, &shared),
            _ => return,
        }
        SetFocus(view);
    }
}

fn front(w: HWND) {
    unsafe {
        ShowWindow(w, SW_SHOWNORMAL);
        SetForegroundWindow(w);
    }
}

// Asks for a file to open, or, if there is an `ending`, for one to save as. The dialog may change the working folder, so it is put back.
fn choose(owner: HWND, ending: &str, filter: &str, name: &str) -> Option<String> {
    unsafe {
        let save = !ending.is_empty();
        let folder = std::env::current_dir().ok();
        let mut buffer = vec![0u16; 1024];
        for (i, c) in name.encode_utf16().enumerate() {
            buffer[i] = c;
        }
        let (filter, extension) = (wide(filter), wide(if save { ending } else { "rw" }));
        let start = wide(&folder.as_ref().map(|f| f.join(if ending == "exe" { "" } else { "games" }).to_string_lossy().into_owned()).unwrap_or_default());
        let mut o: OPENFILENAMEW = zeroed();
        o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = owner;
        o.lpstrFilter = filter.as_ptr();
        o.lpstrFile = buffer.as_mut_ptr();
        o.nMaxFile = buffer.len() as u32;
        o.lpstrInitialDir = start.as_ptr();
        o.lpstrDefExt = extension.as_ptr();
        o.Flags = OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST };
        let ok = if save { GetSaveFileNameW(&mut o) } else { GetOpenFileNameW(&mut o) };
        if let Some(f) = folder {
            let _ = std::env::set_current_dir(f);
        }
        if ok != 0 { Some(narrow(&buffer)) } else { None }
    }
}

fn export(main: HWND, shared: &Shared) {
    let (game, custom) = {
        let server = lock(&shared.server);
        (server.games[0].app.game.clone(), server.games[0].app.custom.clone())
    };
    if game.is_empty() {
        return message(main, "먼저 게임을 열어 주세요.");
    }
    let made = pack::collect(&game, &custom, shared.max_fps.load(Ordering::Relaxed)).and_then(|p| {
        let exe = std::fs::read(std::env::current_exe()?)?;
        Ok((p.name.clone(), pack::pack(&exe, &p)))
    });
    match made {
        Ok((name, bytes)) => {
            if let Some(path) = choose(main, "exe", "프로그램 (*.exe)\0*.exe\0\0", &format!("{name}.exe")) {
                match std::fs::write(&path, bytes) {
                    Ok(()) => message(main, &format!("{path}\n\n이 파일 하나만 있으면 게임이 실행됩니다.")),
                    Err(e) => message(main, &format!("쓰지 못했습니다: {e}")),
                }
            }
        }
        Err(e) => message(main, &format!("만들지 못했습니다: {e}")),
    }
}

// Draws a picture into a place that is given as left, top, width, height.
fn stretch(dc: HDC, f: &play::Frame, to: RECT) {
    unsafe {
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = f.width as i32;
        info.bmiHeader.biHeight = -(f.height as i32);
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 24;
        SetStretchBltMode(dc, HALFTONE);
        let bits = f.bgr.as_ptr() as *const c_void;
        StretchDIBits(dc, to.left, to.top, to.right, to.bottom, 0, 0, f.width as i32, f.height as i32, bits, &info, DIB_RGB_COLORS, SRCCOPY);
    }
}

unsafe extern "system" fn picture_window(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    unsafe {
        if m != WM_PAINT {
            return DefWindowProcW(w, m, a, b);
        }
        let mut p: PAINTSTRUCT = zeroed();
        let dc = BeginPaint(w, &mut p);
        let mut r: RECT = zeroed();
        GetClientRect(w, &mut r);
        picture_window_paint(dc, &r);
        EndPaint(w, &p);
        0
    }
}

unsafe extern "system" fn view_window(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => {
                let mut p: PAINTSTRUCT = zeroed();
                let dc = BeginPaint(w, &mut p);
                let mut r: RECT = zeroed();
                GetClientRect(w, &mut r);
                if let Some(shared) = with(|u| u.shared.clone()) {
                    let f = lock(&shared.frame);
                    if f.bgr.is_empty() {
                        FillRect(dc, &r, GetStockObject(BLACK_BRUSH) as HBRUSH);
                    } else {
                        stretch(dc, &f, r);
                    }
                }
                edge(dc, &r);
                EndPaint(w, &p);
            }
            WM_ERASEBKGND => return 1,
            WM_TIMER => fly(w),
            WM_LBUTTONDOWN..=WM_MOUSEWHEEL | WM_MOUSEMOVE => {
                if with(|u| u.shipping) == Some(true) { SetFocus(w); } else { mouse(w, m, a, b) }
            }
            WM_KEYDOWN | WM_KEYUP => {
                if a == VK_ESCAPE as usize && m == WM_KEYDOWN {
                    let (packed, shipping, main) = with(|u| (u.packed, u.shipping, u.main)).unwrap_or((false, false, null_mut()));
                    if packed {
                        PostMessageW(main, WM_CLOSE, 0, 0);
                    } else if shipping {
                        ship(false);
                    } else if with(|u| u.docks.scene.playing) == Some(true) {
                        press(PLAY);
                    } else {
                        with(|u| u.shared.send(Input::Edit(crate::edit::Edit::Select(String::new()))));
                    }
                } else if let Some(key) = physical(a) {
                    with(|u| u.shared.send(Input::Key(key, m == WM_KEYDOWN)));
                }
            }
            // Keys let go elsewhere would stay down for ever.
            WM_KILLFOCUS => {
                with(|u| play::KEYS.iter().for_each(|k| u.shared.send(Input::Key(k, false))));
            }
            _ => return DefWindowProcW(w, m, a, b),
        }
        0
    }
}

// ---- the chat ----

const HELLO: &str = "게임에 대해 무엇이든 부탁해 보세요. 예: 꼬리잡기 게임에 점프대를 두 개 놓아 줘\n이 PC에 설치되어 있고 로그인된 Claude Code가 답합니다.\n\"AI 추가\"로 여러 AI를 동시에 쓸 수 있습니다. 서로 일을 나누고 결과를 알립니다. 사용량도 AI 수만큼 늘어납니다.\n";

fn agent_of(chat: &Chat, member: usize) -> Option<Arc<Agent>> {
    lock(&chat.agents).iter().find(|a| a.member == member).cloned()
}

// Shows the board (0) or the conversation with an AI.
fn choose_ai(member: usize) {
    let Some((Some(chat), told, name, role, buttons, text)) = with(|u| {
        u.shown = member;
        u.board.0 = -1;
        (u.chat.clone(), u.told, u.name, u.role, u.talk_buttons.clone(), u.talks.iter().find(|t| t.0 == member).map(|t| t.1.clone()))
    }) else {
        return;
    };
    let about = {
        let server = lock(&chat.shared.server);
        server.team.members.get(member).filter(|_| member > 0).map(|m| (String::from_utf8_lossy(&m.name).into_owned(), String::from_utf8_lossy(&m.role).into_owned()))
    };
    unsafe {
        for w in [name, role, buttons[5], buttons[1], buttons[2], buttons[4]] {
            EnableWindow(w, about.is_some() as i32);
        }
    }
    let (n, r) = about.unwrap_or_default();
    set_text(name, &n);
    set_text(role, &r);
    set_text(told, &lines(&text.unwrap_or_else(|| if member > 0 { HELLO.into() } else { String::new() })));
    unsafe {
        let end = GetWindowTextLengthW(told);
        SendMessageW(told, EM_SETSEL, end as usize, end as isize);
        SendMessageW(told, EM_SCROLLCARET, 0, 0);
    }
    refresh_talk(&chat);
}

fn refresh_talk(chat: &Chat) {
    let agents = lock(&chat.agents).clone();
    let busy: Vec<(usize, bool)> = agents.iter().map(|a| (a.member, a.busy.load(Ordering::Relaxed))).collect();
    let Some((told, who, shown, listed, board)) = with(|u| (u.told, u.who, u.shown, u.listed.clone(), u.board.clone())) else { return };
    let at_work = busy.iter().filter(|b| b.1).count();
    if let Some((had, main)) = with(|u| (std::mem::replace(&mut u.busy, at_work), u.main))
        && had > 0
        && at_work == 0
    {
        desk::call(main);
    }
    for a in &agents {
        let news = std::mem::take(&mut *lock(&a.log));
        if news.is_empty() {
            continue;
        }
        with(|u| {
            let at = u.talks.iter().position(|t| t.0 == a.member).unwrap_or_else(|| {
                u.talks.push((a.member, HELLO.into()));
                u.talks.len() - 1
            });
            let talk = &mut u.talks[at].1;
            talk.push_str(&news);
            if talk.len() > 400_000 {
                let cut = (200_000..).find(|i| talk.is_char_boundary(*i)).unwrap_or(0);
                talk.drain(..cut);
            }
        });
        if a.member == shown {
            append(told, &news);
        }
    }
    // The game thread lets go of the server between two pictures. Commands on screen may hold it for long, and then the names can wait.
    let until = std::time::Instant::now() + Duration::from_millis(40);
    let server = loop {
        match chat.shared.server.try_lock() {
            Ok(server) => break server,
            Err(_) if std::time::Instant::now() < until => std::thread::yield_now(),
            Err(_) => return,
        }
    };
    let names: Vec<String> = std::iter::once("전체 현황".to_string()).chain(busy.iter().map(|(m, b)| {
        format!("{}{}", if *b { "● " } else { "   " }, String::from_utf8_lossy(&server.team.members[*m].name))
    })).collect();
    let now = (server.team.changes, busy.clone());
    let text = if shown == 0 && now != board { Some(chat::board(&server.team, &busy)) } else { None };
    drop(server);
    if let Some(text) = text {
        with(|u| u.board = now);
        unsafe {
            let line = SendMessageW(told, EM_GETFIRSTVISIBLELINE, 0, 0);
            set_text(told, &lines(&text));
            SendMessageW(told, EM_LINESCROLL, 0, line);
        }
    }
    unsafe {
        if names != listed {
            SendMessageW(who, WM_SETREDRAW, 0, 0);
            SendMessageW(who, LB_RESETCONTENT, 0, 0);
            for n in &names {
                SendMessageW(who, LB_ADDSTRING, 0, wide(n).as_ptr() as LPARAM);
            }
            SendMessageW(who, WM_SETREDRAW, 1, 0);
            InvalidateRect(who, null(), 1);
            with(|u| u.listed = names);
        }
        let at = busy.iter().position(|b| b.0 == shown).map_or(0, |i| i + 1);
        if SendMessageW(who, LB_GETCURSEL, 0, 0) != at as isize {
            SendMessageW(who, LB_SETCURSEL, at, 0);
        }
    }
}

// To the AI on screen, or from the board to all of them.
fn send() {
    let Some((Some(chat), ask, shown)) = with(|u| (u.chat.clone(), u.ask, u.shown)) else { return };
    let text = text_of(ask).replace("\r\n", "\n");
    if text.trim().is_empty() {
        return;
    }
    let agent = agent_of(&chat, shown);
    if shown > 0 && agent.is_none() {
        return;
    }
    set_text(ask, "");
    chat.tell(agent.as_ref(), text.trim());
}

unsafe extern "system" fn chat_window(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    if let Some(done) = painted(m, a, b) {
        return done;
    }
    unsafe {
        match m {
            WM_SIZE => {
                if let Some((told, ask, buttons, who, name, role, dpi)) =
                    with(|u| (u.told, u.ask, u.talk_buttons.clone(), u.who, u.name, u.role, u.dpi))
                {
                    let (wide, high) = ((b & 0xffff) as i32, (b >> 16 & 0xffff) as i32);
                    let s = |n: i32| n * dpi / 96;
                    if wide < s(560) {
                        // Beside the picture: the AIs above, then their words, and the person's below.
                        place(who, s(4), s(4), wide - s(90), s(76));
                        place(buttons[3], wide - s(80), s(4), s(76), s(26));
                        place(buttons[4], wide - s(80), s(33), s(76), s(26));
                        place(buttons[6], s(4), s(90), s(30), s(20));
                        place(name, s(34), s(86), s(84), s(24));
                        place(buttons[7], s(124), s(90), s(30), s(20));
                        place(role, s(154), s(86), wide - s(240), s(24));
                        place(buttons[5], wide - s(80), s(85), s(76), s(26));
                        place(told, s(4), s(116), wide - s(8), high - s(226));
                        place(ask, s(4), high - s(104), wide - s(8), s(68));
                        for (i, button) in buttons.iter().take(3).enumerate() {
                            place(*button, s(4) + i as i32 * s(84), high - s(30), s(80), s(26));
                        }
                        // It was filled while it had no room, and stands past its text.
                        SendMessageW(told, EM_LINESCROLL, 0, -100_000);
                        SendMessageW(told, EM_SCROLLCARET, 0, 0);
                        return 0;
                    }
                    let left = s(168);
                    place(who, s(8), s(8), left - s(16), high - s(54));
                    place(buttons[3], s(8), high - s(38), s(74), s(30));
                    place(buttons[4], s(86), high - s(38), s(74), s(30));
                    place(buttons[6], left, s(13), s(32), s(20));
                    place(name, left + s(34), s(8), s(110), s(26));
                    place(buttons[7], left + s(154), s(13), s(32), s(20));
                    place(role, left + s(188), s(8), wide - left - s(276), s(26));
                    place(buttons[5], wide - s(80), s(7), s(72), s(28));
                    place(told, left, s(42), wide - left - s(8), high - s(154));
                    place(ask, left, high - s(104), wide - left - s(104), s(96));
                    for (i, button) in buttons.iter().take(3).enumerate() {
                        place(*button, wide - s(96), high - s(104) + i as i32 * s(33), s(88), s(29));
                    }
                }
            }
            WM_COMMAND if a & 0xffff == WHO && a >> 16 == LBN_SELCHANGE as usize => {
                let Some((Some(chat), who)) = with(|u| (u.chat.clone(), u.who)) else { return 0 };
                let at = SendMessageW(who, LB_GETCURSEL, 0, 0);
                let member = lock(&chat.agents).get((at - 1).max(-1) as usize).map_or(0, |a| a.member);
                choose_ai(if at > 0 { member } else { 0 });
            }
            WM_COMMAND if b != 0 && a >> 16 == 0 => {
                let Some((Some(chat), shown, name, role)) = with(|u| (u.chat.clone(), u.shown, u.name, u.role)) else { return 0 };
                let agent = agent_of(&chat, shown);
                match a & 0xffff {
                    SEND => send(),
                    STOP => {
                        agent.inspect(|a| a.stop());
                    }
                    FRESH => {
                        if let Some(a) = agent {
                            a.stop();
                            a.forget();
                            a.say("\n──── 새 대화 ────\n");
                        }
                    }
                    ADD => {
                        let n = lock(&chat.agents).len() + 1;
                        match chat.add(&format!("AI {n}"), "") {
                            Some(a) => {
                                chat.save_team();
                                choose_ai(a.member);
                                SetFocus(role);
                            }
                            None => message(w, &format!("AI는 {}개까지 둘 수 있습니다.", chat::MOST_AGENTS)),
                        }
                    }
                    REMOVE => {
                        if lock(&chat.agents).len() < 2 {
                            message(w, "마지막 AI는 뺄 수 없습니다.");
                        } else if let Some(a) = agent {
                            chat.remove(&a);
                            with(|u| u.talks.retain(|t| t.0 != shown));
                            chat.save_team();
                            choose_ai(0);
                        }
                    }
                    RENAME => {
                        if let Some(a) = agent {
                            chat.change(&a, &text_of(name), &text_of(role));
                            chat.save_team();
                            a.say("\n[이름과 역할을 바꿨습니다. 다음 말부터 적용됩니다.]\n");
                            choose_ai(shown);
                        }
                    }
                    _ => {}
                }
            }
            WM_CLOSE => {
                ShowWindow(w, SW_HIDE);
            }
            _ => return DefWindowProcW(w, m, a, b),
        }
        0
    }
}

// ---- settings ----

const QUALITIES: [(&str, &str); 4] = [("auto", "그림 품질: 자동"), ("low", "그림 품질: 낮음"), ("middle", "그림 품질: 보통"), ("high", "그림 품질: 높음")];

fn quality_words(shared: &Shared) -> &'static str {
    QUALITIES[shared.quality.load(Ordering::Relaxed) as usize & 3].1
}

fn card_words(shared: &Shared) -> &'static str {
    if shared.use_gpu.load(Ordering::Relaxed) { "그래픽 카드로 그리기: 켜짐" } else { "그래픽 카드로 그리기: 꺼짐" }
}

unsafe extern "system" fn settings_window(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    if let Some(done) = painted(m, a, b) {
        return done;
    }
    unsafe {
        match m {
            WM_SIZE => {
                if let Some((instructions, custom, claude, fps, rest, dpi)) =
                    with(|u| (u.instructions, u.custom, u.claude, u.fps, u.settings_rest.clone(), u.dpi))
                {
                    let (wide, high) = ((b & 0xffff) as i32, (b >> 16 & 0xffff) as i32);
                    let s = |n: i32| n * dpi / 96;
                    let full = wide - s(16);
                    place(rest[0], s(8), s(8), full, s(20));
                    place(instructions, s(8), s(30), full, high - s(266));
                    place(rest[5], s(8), high - s(226), full, s(20));
                    place(fps, s(8), high - s(204), s(80), s(26));
                    place(rest[7], s(98), high - s(205), s(240), s(28));
                    place(rest[8], s(346), high - s(205), s(160), s(28));
                    place(rest[1], s(8), high - s(166), full, s(20));
                    place(custom, s(8), high - s(144), full - s(78), s(26));
                    place(rest[2], wide - s(78), high - s(145), s(70), s(28));
                    place(rest[3], s(8), high - s(106), full, s(20));
                    place(claude, s(8), high - s(84), full - s(128), s(26));
                    place(rest[6], wide - s(128), high - s(85), s(120), s(28));
                    place(rest[4], wide - s(98), high - s(44), s(90), s(32));
                }
            }
            WM_COMMAND if a & 0xffff == BROWSE => {
                let mut info: BROWSEINFOW = zeroed();
                let title = wide("Custom으로 쓸 폴더를 고르세요");
                info.hwndOwner = w;
                info.lpszTitle = title.as_ptr();
                info.ulFlags = BIF_NEWDIALOGSTYLE;
                let found = SHBrowseForFolderW(&info);
                let mut path = [0u16; 1024];
                if !found.is_null() && SHGetPathFromIDListW(found, path.as_mut_ptr()) != 0 {
                    if let Some(custom) = with(|u| u.custom) {
                        set_text(custom, &narrow(&path));
                    }
                }
            }
            WM_COMMAND if a & 0xffff == SIGN_IN => {
                if let Some(Some(chat)) = with(|u| u.chat.clone()) {
                    if let Err(why) = chat::sign_in(&chat.settings) {
                        message(w, &why);
                    }
                }
            }
            WM_COMMAND if a & 0xffff == CARD => {
                let Some((chat, shared, button)) = with(|u| (u.chat.clone(), u.shared.clone(), u.settings_rest[7])) else { return 0 };
                let on = !shared.use_gpu.load(Ordering::Relaxed);
                if let Some(chat) = chat {
                    let _ = chat.settings.write("gpu.txt", if on { "on" } else { "off" });
                    if on {
                        let _ = std::fs::remove_file(chat.settings.folder.join(play::TRYING));
                    }
                }
                shared.use_gpu.store(on, Ordering::Relaxed);
                set_text(button, card_words(&shared));
            }
            WM_COMMAND if a & 0xffff == QUALITY => {
                let Some((chat, shared, button)) = with(|u| (u.chat.clone(), u.shared.clone(), u.settings_rest[8])) else { return 0 };
                let next = (shared.quality.load(Ordering::Relaxed) + 3) & 3; // auto, high, middle, low
                if let Some(chat) = chat {
                    let _ = chat.settings.write("quality.txt", QUALITIES[next as usize].0);
                }
                shared.quality.store(next, Ordering::Relaxed);
                set_text(button, quality_words(&shared));
            }
            WM_COMMAND if a & 0xffff == SAVE => {
                let Some((Some(chat), shared, instructions, custom, claude, fps)) =
                    with(|u| (u.chat.clone(), u.shared.clone(), u.instructions, u.custom, u.claude, u.fps))
                else {
                    return 0;
                };
                let folder = text_of(custom).trim().to_string();
                if !folder.is_empty() && !std::path::Path::new(&folder).is_dir() {
                    message(w, "Custom 폴더가 없습니다. 있는 폴더를 골라 주세요.");
                    return 0;
                }
                let Some(most) = play::read_fps(&text_of(fps)) else {
                    message(w, "최대 FPS는 10에서 500 사이의 숫자이거나, 무제한을 뜻하는 0이어야 합니다.");
                    return 0;
                };
                shared.max_fps.store(most, Ordering::Relaxed);
                let done = chat.settings.write("instructions.md", &text_of(instructions).replace("\r\n", "\n")).is_ok()
                    && chat.settings.write("max-fps.txt", &most.to_string()).is_ok()
                    && chat.settings.write("custom.txt", &folder).is_ok()
                    && chat.settings.write("claude-path.txt", text_of(claude).trim()).is_ok();
                let wanted = if folder.is_empty() { "Custom".to_string() } else { folder };
                let changed = std::mem::replace(&mut lock(&shared.server).games[0].app.custom, wanted.clone()) != wanted;
                lock(&shared.server).custom = wanted;
                if changed {
                    shared.send(Input::Restart);
                }
                message(w, if done { "저장했습니다. 최대 FPS는 바로, 개인 지침은 다음 말부터 적용됩니다." } else { "저장하지 못했습니다." });
            }
            WM_CLOSE => {
                ShowWindow(w, SW_HIDE);
            }
            _ => return DefWindowProcW(w, m, a, b),
        }
        0
    }
}

// ---- sound ----

// Hands the ticks' samples to Windows. Each buffer is used again once it has been played.
fn sound(shared: &Shared) {
    const BUFFERS: usize = 32;
    unsafe {
        let mut format: WAVEFORMATEX = zeroed();
        format.wFormatTag = WAVE_FORMAT_PCM as u16;
        format.nChannels = 2;
        format.nSamplesPerSec = 22050;
        format.wBitsPerSample = 16;
        format.nBlockAlign = 4;
        format.nAvgBytesPerSec = 22050 * 4;
        let mut device: HWAVEOUT = null_mut();
        if waveOutOpen(&mut device, WAVE_MAPPER, &format, 0, 0, CALLBACK_NULL) != 0 {
            shared.say("소리 장치를 열지 못해 소리 없이 실행합니다.");
            return;
        }
        let mut data: Vec<Vec<i16>> = vec![Vec::new(); BUFFERS];
        let mut heads: Vec<WAVEHDR> = (0..BUFFERS).map(|_| zeroed()).collect();
        let size = size_of::<WAVEHDR>() as u32;
        let mut next = 0;
        while !shared.quit.load(Ordering::Relaxed) {
            let free = heads[next].dwFlags & WHDR_PREPARED == 0 || heads[next].dwFlags & WHDR_DONE != 0;
            // Ticks come in bursts, one burst for each picture.
            let chunk: Vec<i16> = if free { lock(&shared.audio).drain(..).flatten().collect() } else { Vec::new() };
            if chunk.is_empty() {
                std::thread::sleep(Duration::from_millis(3));
                continue;
            }
            if heads[next].dwFlags & WHDR_PREPARED != 0 {
                waveOutUnprepareHeader(device, &mut heads[next], size);
            }
            // A tenth of a second of silence first if nothing is playing, so that a late tick doesn't leave a gap.
            let idle = heads.iter().all(|h| h.dwFlags & WHDR_PREPARED == 0 || h.dwFlags & WHDR_DONE != 0);
            data[next] = if idle { [vec![0; 4410], chunk].concat() } else { chunk };
            heads[next] = zeroed();
            heads[next].lpData = data[next].as_mut_ptr() as *mut u8;
            heads[next].dwBufferLength = data[next].len() as u32 * 2;
            waveOutPrepareHeader(device, &mut heads[next], size);
            waveOutWrite(device, &mut heads[next], size);
            next = (next + 1) % BUFFERS;
        }
        waveOutReset(device);
        waveOutClose(device);
    }
}
