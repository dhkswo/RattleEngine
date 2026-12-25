// What people expect of a program on Windows: files dropped on it, the clipboard, Explorer and the recycle bin, a window
// that comes back where it was, screens of different sharpness, and a word when it breaks.
use super::*;
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::UI::Shell::{DragFinish, DragQueryFileW, FO_DELETE, FOF_ALLOWUNDO, HDROP, SHFILEOPSTRUCTW, SHFileOperationW};

const TEXT: u32 = 13; // CF_UNICODETEXT

// ---- the clipboard ----

pub fn copy(owner: HWND, text: &str) -> bool {
    let text = wide(&lines(text));
    unsafe {
        if OpenClipboard(owner) == 0 {
            return false;
        }
        EmptyClipboard();
        let memory = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2);
        let to = GlobalLock(memory) as *mut u16;
        let mut done = false;
        if !to.is_null() {
            std::ptr::copy_nonoverlapping(text.as_ptr(), to, text.len());
            GlobalUnlock(memory);
            // From here on it belongs to Windows.
            done = !SetClipboardData(TEXT, memory as _).is_null();
        }
        CloseClipboard();
        done
    }
}

pub fn pasted(owner: HWND) -> String {
    unsafe {
        if OpenClipboard(owner) == 0 {
            return String::new();
        }
        let memory = GetClipboardData(TEXT);
        let from = if memory.is_null() { null() } else { GlobalLock(memory as _) as *const u16 };
        let text = if from.is_null() { String::new() } else { narrow(std::slice::from_raw_parts(from, GlobalSize(memory as _) / 2)) };
        if !from.is_null() {
            GlobalUnlock(memory as _);
        }
        CloseClipboard();
        text
    }
}

// ---- files ----

fn whole(path: &str) -> std::path::PathBuf {
    std::path::absolute(path).unwrap_or(path.into())
}

// Files from Explorer. A game from elsewhere is copied beside the others, since AIs only reach those.
pub fn dropped(main: HWND, shared: &Shared, drop: WPARAM) {
    let mut paths = Vec::new();
    unsafe {
        let drop = drop as HDROP;
        for i in 0..DragQueryFileW(drop, u32::MAX, null_mut(), 0) {
            let mut buffer = vec![0u16; DragQueryFileW(drop, i, null_mut(), 0) as usize + 1];
            DragQueryFileW(drop, i, buffer.as_mut_ptr(), buffer.len() as u32);
            paths.push(narrow(&buffer));
        }
        DragFinish(drop);
    }
    let games: Vec<&String> = paths.iter().filter(|p| p.to_lowercase().ends_with(".rw")).collect();
    if games.is_empty() {
        return message(main, "게임 파일(.rw)을 놓아 주세요.\n그림, 소리, 모델은 파일로 가져오지 않고 AI에게 부탁해서 만듭니다.");
    }
    let mut first = None;
    for path in games {
        match take_in(path) {
            Ok(p) => {
                first.get_or_insert(p);
            }
            Err(e) => return message(main, &format!("{path}\n\n가져오지 못했습니다: {e}")),
        }
    }
    if let Some(path) = first {
        with(|u| u.docks.file = path.clone());
        shared.send(Input::Open(path));
    }
}

fn take_in(path: &str) -> std::io::Result<String> {
    let here = std::env::current_dir()?;
    if let Ok(inside) = whole(path).strip_prefix(&here) {
        return Ok(inside.to_string_lossy().into_owned());
    }
    let name = std::path::Path::new(path).file_stem().unwrap_or_default().to_string_lossy().into_owned();
    std::fs::create_dir_all("games")?;
    let bytes = std::fs::read(path)?;
    // The same game once more needs no copy.
    let names = std::iter::once(format!("games\\{name}.rw")).chain((2..).map(|n| format!("games\\{name}{n}.rw")));
    for to in names {
        if !std::path::Path::new(&to).exists() {
            std::fs::write(&to, bytes)?;
            return Ok(to);
        }
        if std::fs::read(&to)? == bytes {
            return Ok(to);
        }
    }
    unreachable!()
}

// What Explorer offers for a file, for the list of files.
pub fn file_menu(list: HWND, main: HWND, shared: &Shared, path: &str) {
    let game = path.ends_with(".rw") && path.starts_with("games");
    let names = [("열기", true), ("메모장으로", true), ("탐색기에서 보기", true), ("경로 복사", true), ("다른 이름으로 복사", game), ("휴지통으로", true)];
    match menu(list, &names) {
        Some(0) => press(OPEN_FILE),
        Some(1) => press(NOTEPAD),
        Some(2) => {
            let what = format!("/select,\"{}\"", whole(path).display());
            unsafe { ShellExecuteW(main, null(), wide("explorer.exe").as_ptr(), wide(&what).as_ptr(), null(), SW_SHOWNORMAL) };
        }
        Some(3) => {
            copy(main, &whole(path).to_string_lossy());
        }
        Some(4) => {
            let name = std::path::Path::new(path).file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let Some(to) = choose(main, "rw", GAMES, &format!("{name} - 복사본.rw")) else { return };
            // Copying a file onto itself would empty it.
            if whole(&to) == whole(path) {
                return;
            }
            match std::fs::copy(path, &to) {
                Ok(_) => shared.send(Input::Open(take_in(&to).unwrap_or(to))),
                Err(e) => message(main, &format!("복사하지 못했습니다: {e}")),
            }
        }
        Some(5) => {
            if whole(&lock(&shared.status).game) == whole(path) {
                return message(main, "지금 열려 있는 게임입니다. 다른 게임을 연 다음 지워 주세요.");
            }
            unsafe {
                // Two zeros end the list of files.
                let from: Vec<u16> = whole(path).to_string_lossy().encode_utf16().chain([0, 0]).collect();
                let mut o: SHFILEOPSTRUCTW = zeroed();
                o.hwnd = main;
                o.wFunc = FO_DELETE;
                o.pFrom = from.as_ptr();
                o.fFlags = FOF_ALLOWUNDO as u16;
                SHFileOperationW(&mut o);
            }
        }
        _ => {}
    }
}

// ---- the window ----

const PLACE: &str = "window.txt";

pub fn keep_place(main: HWND) {
    let Some((Some(chat), false)) = with(|u| (u.chat.clone(), u.shipping)) else { return };
    unsafe {
        let mut p: WINDOWPLACEMENT = zeroed();
        p.length = size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowPlacement(main, &mut p) != 0 {
            let r = p.rcNormalPosition;
            let big = p.showCmd == SW_SHOWMAXIMIZED as u32 || p.showCmd == SW_SHOWMINIMIZED as u32 && p.flags & WPF_RESTORETOMAXIMIZED != 0;
            let _ = chat.settings.write(PLACE, &format!("{} {} {} {} {}", big as i32, r.left, r.top, r.right, r.bottom));
        }
    }
}

// Shows the window where it was last time. Windows moves it back if that screen is gone.
pub fn show_in_place(main: HWND, saved: &str) {
    let n: Vec<i32> = saved.split_whitespace().filter_map(|n| n.parse().ok()).collect();
    unsafe {
        if let [big, left, top, right, bottom] = n[..]
            && right - left >= 400
            && bottom - top >= 300
        {
            let mut p: WINDOWPLACEMENT = zeroed();
            p.length = size_of::<WINDOWPLACEMENT>() as u32;
            p.rcNormalPosition = RECT { left, top, right, bottom };
            p.showCmd = SW_HIDE as u32;
            // Going to another screen may change its size for that screen's sharpness, so once more when it is there.
            SetWindowPlacement(main, &p);
            p.showCmd = if big != 0 { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL } as u32;
            SetWindowPlacement(main, &p);
        } else {
            ShowWindow(main, SW_SHOW);
        }
    }
}

pub fn fonts(dpi: i32) -> [HFONT; 2] {
    ["Malgun Gothic", "Consolas"].map(|name| unsafe { CreateFontW(-dpi / 8, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, wide(name).as_ptr()) })
}

unsafe extern "system" fn set_font(w: HWND, font: LPARAM) -> i32 {
    unsafe { SendMessageW(w, WM_SETFONT, font as usize, 0) };
    1
}

// The window has come to a screen of another sharpness. `to` is where Windows wants it, or null.
pub fn sharpness(main: HWND, dpi: i32, to: *const RECT) {
    let Some((old, settings, mono, lists)) = with(|u| {
        let d = &u.docks;
        (std::mem::replace(&mut u.dpi, dpi), u.settings, [u.log, u.command, d.editor], [d.list, d.props_list, d.files_list, d.assets_list, d.past_list])
    }) else {
        return;
    };
    let new = fonts(dpi);
    let gone = with(|u| std::mem::replace(&mut u.fonts, new)).unwrap_or([null_mut(); 2]);
    unsafe {
        for w in [main, settings] {
            EnumChildWindows(w, Some(set_font), new[0] as LPARAM);
        }
        for w in mono {
            set_font(w, new[1] as LPARAM);
        }
        for w in lists {
            row_height(w, dpi);
        }
        for f in gone {
            DeleteObject(f as _);
        }
        if let Some(r) = to.as_ref() {
            SetWindowPos(main, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        let mut r: RECT = zeroed();
        GetWindowRect(settings, &mut r);
        let scaled = |n: i32| n * dpi / old;
        SetWindowPos(settings, null_mut(), 0, 0, scaled(r.right - r.left), scaled(r.bottom - r.top), SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE);
        arrange_main();
        RedrawWindow(main, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
    }
}

// The button on the taskbar blinks until the person looks, if another program is in front.
pub fn call(main: HWND) {
    unsafe {
        let front = GetForegroundWindow();
        if GetWindowThreadProcessId(front, null_mut()) != GetWindowThreadProcessId(main, null_mut()) {
            let f = FLASHWINFO { cbSize: size_of::<FLASHWINFO>() as u32, hwnd: main, dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG, uCount: 5, dwTimeout: 0 };
            FlashWindowEx(&f);
        }
    }
}

// ---- when it breaks ----

pub const GAME: &str = "game"; // the name of the thread that plays

// This program has no console, so without this it would vanish or stand still without a word.
pub fn tell_of_crashes(folder: std::path::PathBuf) {
    std::panic::set_hook(Box::new(move |what| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("?").to_string();
        let path = folder.join("crash.txt");
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        // The last few are enough.
        let old = old.char_indices().rev().nth(20_000).map_or(&old[..], |(i, _)| &old[i..]);
        let _ = std::fs::write(&path, format!("{old}{} {name}: {what}\n", env!("CARGO_PKG_VERSION")));
        // Other threads get over it by themselves.
        if name == "main" || name == GAME {
            message(null_mut(), &format!("프로그램에 오류가 나서 닫습니다. 편집한 내용은 게임 파일에 저장되어 있습니다.\n\n무슨 일이었는지는 이 파일에 있습니다. AI에게 보여 주면 고치는 데 도움이 됩니다.\n{}", path.display()));
            std::process::exit(1);
        }
    }));
}
