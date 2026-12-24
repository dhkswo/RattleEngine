// The editor's docks around the picture: tools, the list of things, the inspector, and the dark look they share.
use super::*;
use crate::edit::{Edit, PropRow, Row, Scene, Tool};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows_sys::Win32::System::SystemServices::{MK_LBUTTON, MK_MBUTTON, MK_RBUTTON, MK_SHIFT};

pub const fn rgb(c: u32) -> COLORREF {
    (c >> 16 & 0xff) | (c & 0xff00) | (c & 0xff) << 16
}

pub const BACK: u32 = 0x23262c; // the window
pub const PANEL: u32 = 0x1b1d22; // lists and text
const LIFTED: u32 = 0x31353d; // buttons, headings
const PICKED: u32 = 0x2f5f9e;
const TEXT: u32 = 0xdfe3ea;
const FAINT: u32 = 0x8a919e;
const LIVE: u32 = 0xe08a2c; // while the game runs

pub struct Docks {
    pub scene: Scene,
    pub rows: Vec<Row>, // of the list, without what is folded
    pub props: Vec<PropRow>, // of the inspector; a heading has only a group
    pub folded: Vec<String>,
    pub search: HWND,
    pub list: HWND,
    pub title: HWND,
    pub props_list: HWND,
    pub meaning: HWND,
    pub editor: HWND, // over the value that is being changed
    pub editing: String, // its name, or nothing
    pub was: String,
    pub brushes: [HBRUSH; 2],
}

// ---- the look ----

pub fn dark(w: HWND) {
    unsafe {
        let on = 1i32;
        DwmSetWindowAttribute(w, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &on as *const _ as *const c_void, 4);
        SetWindowTheme(w, wide("DarkMode_Explorer").as_ptr(), null());
    }
}

// What every window of ours does alike. None if the message is something else.
pub fn painted(m: u32, a: WPARAM, b: LPARAM) -> Option<LRESULT> {
    unsafe {
        match m {
            WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => {
                let (brushes, meaning) = with(|u| (u.docks.brushes, u.docks.meaning))?;
                let mut class = [0u16; 16];
                GetClassNameW(b as HWND, class.as_mut_ptr(), 16);
                let label = narrow(&class).eq_ignore_ascii_case("static");
                let dc = a as HDC;
                SetTextColor(dc, rgb(if b as HWND == meaning { FAINT } else { TEXT }));
                SetBkColor(dc, rgb(if label { BACK } else { PANEL }));
                Some(brushes[!label as usize] as LRESULT)
            }
            WM_DRAWITEM => {
                let d = &*(b as *const DRAWITEMSTRUCT);
                if d.CtlType != ODT_BUTTON {
                    return None;
                }
                let id = d.CtlID as usize;
                let (on, live) = with(|u| (is_on(u, id), id == PLAY && u.docks.scene.playing))?;
                let (down, off, focus) = (d.itemState & ODS_SELECTED != 0, d.itemState & ODS_DISABLED != 0, d.itemState & ODS_FOCUS != 0);
                let back = if live { LIVE } else if on || down { PICKED } else { LIFTED };
                fill_rect(d.hDC, &d.rcItem, BACK);
                let (brush, pen) = (CreateSolidBrush(rgb(back)), CreatePen(PS_SOLID, 1, rgb(if focus { FAINT } else { back })));
                let (old, old_pen) = (SelectObject(d.hDC, brush as _), SelectObject(d.hDC, pen as _));
                let mut r = d.rcItem;
                RoundRect(d.hDC, r.left, r.top, r.right, r.bottom, 8, 8);
                SelectObject(d.hDC, old);
                SelectObject(d.hDC, old_pen);
                DeleteObject(brush as _);
                DeleteObject(pen as _);
                SetBkMode(d.hDC, TRANSPARENT as _);
                SetTextColor(d.hDC, rgb(if off { 0x636975 } else { TEXT }));
                DrawTextW(d.hDC, wide(&text_of(d.hwndItem)).as_ptr(), -1, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                Some(1)
            }
            _ => None,
        }
    }
}

pub fn fill_rect(dc: HDC, r: &RECT, color: u32) {
    unsafe {
        let brush = CreateSolidBrush(rgb(color));
        FillRect(dc, r, brush);
        DeleteObject(brush as _);
    }
}

fn is_on(u: &Ui, id: usize) -> bool {
    let s = &u.docks.scene;
    match id {
        SELECT => s.tool == Tool::Select,
        MOVE => s.tool == Tool::Move,
        TURN => s.tool == Tool::Turn,
        SIZE => s.tool == Tool::Size,
        SNAP => s.snap,
        GAME_VIEW => !s.free,
        _ => false,
    }
}

// The picture's edge says whether this is the game or its start: what is changed while it runs is gone afterwards.
pub fn edge(dc: HDC, r: &RECT) {
    if with(|u| u.docks.scene.playing && !u.shipping).unwrap_or(false) {
        for r in [RECT { bottom: 3, ..*r }, RECT { top: r.bottom - 3, ..*r }, RECT { right: 3, ..*r }, RECT { left: r.right - 3, ..*r }] {
            fill_rect(dc, &r, LIVE);
        }
    }
}

// ---- making them ----

pub fn make_docks(make: &Maker, main: HWND, dpi: i32) -> Docks {
    unsafe {
        let s = |n: i32| n * dpi / 96;
        let list_of = |id: usize, columns: &[i32]| {
            let style = WS_TABSTOP | WS_CLIPSIBLINGS | LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | LVS_OWNERDATA | LVS_NOCOLUMNHEADER;
            let w = make.control(main, "SysListView32", "", style, id);
            dark(w);
            SendMessageW(w, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, (LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as isize);
            for message in [LVM_SETBKCOLOR, LVM_SETTEXTBKCOLOR] {
                SendMessageW(w, message, 0, rgb(PANEL) as isize);
            }
            SendMessageW(w, LVM_SETTEXTCOLOR, 0, rgb(TEXT) as isize);
            // An empty picture makes the rows as high as they are easy to hit.
            SendMessageW(w, LVM_SETIMAGELIST, LVSIL_SMALL as usize, ImageList_Create(1, s(21), ILC_COLOR, 1, 0));
            for (i, width) in columns.iter().enumerate() {
                let mut column: LVCOLUMNW = zeroed();
                column.mask = LVCF_WIDTH;
                column.cx = s(*width);
                SendMessageW(w, LVM_INSERTCOLUMNW, i, &column as *const _ as LPARAM);
            }
            w
        };
        let search = make.one_line(main);
        SendMessageW(search, EM_SETCUEBANNER, 1, wide("이름으로 찾기").as_ptr() as LPARAM);
        let list = list_of(LIST, &[200]);
        let title = make.control(main, "STATIC", "", 0, 0);
        let props_list = list_of(PROPS, &[110, 180]);
        let meaning = make.control(main, "STATIC", "", 0, 0);
        let editor = make.control(main, "EDIT", "", WS_BORDER | WS_CLIPSIBLINGS | ES_AUTOHSCROLL as u32, VALUE);
        ShowWindow(editor, SW_HIDE);
        Docks {
            // Not as any game is, so that the first look at one sets every button.
            scene: Scene { undo: true, redo: true, ..Scene::default() }, rows: Vec::new(), props: Vec::new(), folded: Vec::new(), search, list, title, props_list, meaning, editor,
            editing: String::new(), was: String::new(), brushes: [CreateSolidBrush(rgb(BACK)), CreateSolidBrush(rgb(PANEL))],
        }
    }
}

// ---- keeping up with the game ----

// Without what is under a folded heading, or doesn't have the words that are looked for.
fn visible(rows: &[Row], folded: &[String], search: &str) -> Vec<Row> {
    let search = search.trim().to_lowercase();
    let mut out = Vec::new();
    let mut under: Option<i32> = None; // how deep the folded one is
    for r in rows {
        if !search.is_empty() {
            if !r.key.is_empty() && r.label.to_lowercase().contains(&search) {
                out.push(r.clone());
            }
            continue;
        }
        if under.is_some_and(|d| r.depth > d) {
            continue;
        }
        under = folded.contains(&fold_name(r)).then_some(r.depth);
        out.push(r.clone());
    }
    out
}

fn fold_name(r: &Row) -> String {
    if r.key.is_empty() { r.label.split(' ').next().unwrap_or("").to_string() } else { r.key.clone() }
}

pub fn refresh_docks(shared: &Shared) {
    let scene = lock(&shared.scene).clone();
    let Some((old, search)) = with(|u| (u.docks.scene.clone(), u.docks.search)) else { return };
    let search = text_of(search);
    unsafe {
        let Some((list, props_list, title, changed, more)) = with(|u| {
            let d = &mut u.docks;
            let rows = visible(&scene.rows, &d.folded, &search);
            let changed = rows != d.rows || old.selected != scene.selected;
            let found = scene.selected != old.selected;
            d.rows = rows;
            let mut props: Vec<PropRow> = Vec::new();
            for p in &scene.props {
                if props.last().is_none_or(|l| l.group != p.group) {
                    props.push(PropRow { group: p.group, ..PropRow::default() });
                }
                props.push(p.clone());
            }
            let more = props != d.props || found;
            d.props = props;
            d.scene = scene.clone();
            (d.list, d.props_list, d.title, changed, more)
        }) else {
            return;
        };
        if changed {
            let n = with(|u| u.docks.rows.len()).unwrap_or(0);
            SendMessageW(list, LVM_SETITEMCOUNT, n, (LVSICF_NOINVALIDATEALL | LVSICF_NOSCROLL) as isize);
            InvalidateRect(list, null(), 0);
            if old.selected != scene.selected
                && let Some(at) = with(|u| u.docks.rows.iter().position(|r| !r.key.is_empty() && r.key == scene.selected)).flatten()
            {
                SendMessageW(list, LVM_ENSUREVISIBLE, at, 0);
            }
        }
        if more {
            if old.selected != scene.selected {
                close_editor(false);
            }
            let n = with(|u| u.docks.props.len()).unwrap_or(0);
            SendMessageW(props_list, LVM_SETITEMCOUNT, n, (LVSICF_NOINVALIDATEALL | LVSICF_NOSCROLL) as isize);
            InvalidateRect(props_list, null(), 0);
        }
        set_text(title, if scene.title.is_empty() { "목록이나 화면에서 고르세요" } else { &scene.title });
        if (old.tool, old.snap, old.free, old.playing, old.undo, old.redo) != (scene.tool, scene.snap, scene.free, scene.playing, scene.undo, scene.redo) {
            let Some((buttons, view)) = with(|u| (u.buttons.clone(), u.view)) else { return };
            for b in buttons {
                match GetDlgCtrlID(b) as usize {
                    UNDO => EnableWindow(b, (scene.undo && !scene.playing) as i32),
                    REDO => EnableWindow(b, (scene.redo && !scene.playing) as i32),
                    THINGS | GAME_VIEW => EnableWindow(b, !scene.playing as i32),
                    PLAY => {
                        set_text(b, if scene.playing { "■ 편집으로" } else { "▶ 실행" });
                        0
                    }
                    _ => 0,
                };
                InvalidateRect(b, null(), 0);
            }
            InvalidateRect(view, null(), 0);
        }
        // What went wrong is worth more than one line.
        if scene.note != old.note && scene.note.contains('\n') {
            shared.say(&scene.note.replace('\r', ""));
        }
    }
}

// ---- lists ----

pub fn notified(b: LPARAM) -> LRESULT {
    unsafe {
        let head = &*(b as *const NMHDR);
        let Some((list, props_list, shared)) = with(|u| (u.docks.list, u.docks.props_list, u.shared.clone())) else { return 0 };
        let is_list = head.hwndFrom == list;
        if !is_list && head.hwndFrom != props_list {
            return 0;
        }
        match head.code {
            LVN_GETDISPINFOW => {
                let d = &mut *(b as *mut NMLVDISPINFOW);
                if d.item.mask & LVIF_TEXT != 0 && d.item.cchTextMax > 0 {
                    let text = with(|u| cell(u, is_list, d.item.iItem as usize, d.item.iSubItem)).unwrap_or_default();
                    let text: Vec<u16> = text.encode_utf16().take(d.item.cchTextMax as usize - 1).chain([0]).collect();
                    std::ptr::copy_nonoverlapping(text.as_ptr(), d.item.pszText, text.len());
                }
            }
            NM_CUSTOMDRAW => {
                let d = &mut *(b as *mut NMLVCUSTOMDRAW);
                match d.nmcd.dwDrawStage {
                    CDDS_PREPAINT => return CDRF_NOTIFYITEMDRAW as LRESULT,
                    CDDS_ITEMPREPAINT => {
                        d.nmcd.uItemState &= !(CDIS_SELECTED | CDIS_FOCUS | CDIS_HOT);
                        let (text, back) = with(|u| paint_of(u, is_list, d.nmcd.dwItemSpec)).unwrap_or((TEXT, PANEL));
                        d.clrText = rgb(text);
                        d.clrTextBk = rgb(back);
                        return if is_list { CDRF_NEWFONT } else { CDRF_NOTIFYSUBITEMDRAW } as LRESULT;
                    }
                    _ => {
                        // The value is as bright as its name only if the file says it.
                        let (text, back) = with(|u| paint_of(u, is_list, d.nmcd.dwItemSpec)).unwrap_or((TEXT, PANEL));
                        d.clrText = rgb(text);
                        d.clrTextBk = rgb(back);
                        return CDRF_NEWFONT as LRESULT;
                    }
                }
            }
            LVN_ITEMCHANGED => {
                let d = &*(b as *const NMLISTVIEW);
                if d.iItem >= 0 && d.uNewState & LVIS_SELECTED != 0 && d.uOldState & LVIS_SELECTED == 0 {
                    if is_list {
                        select(&shared, d.iItem as usize);
                    } else if let Some((meaning, name)) = with(|u| (u.docks.meaning, u.docks.props.get(d.iItem as usize).map(|p| p.name.clone()))) {
                        set_text(meaning, data::meaning(&name.unwrap_or_default()));
                    }
                }
            }
            NM_CLICK | NM_RCLICK | NM_DBLCLK => {
                let d = &*(b as *const NMITEMACTIVATE);
                if d.iItem < 0 {
                    close_editor(true);
                    return 0;
                }
                if !is_list {
                    if head.code == NM_CLICK {
                        change(d.iItem as usize);
                    }
                    return 0;
                }
                let row = with(|u| u.docks.rows.get(d.iItem as usize).cloned()).flatten();
                let Some(row) = row else { return 0 };
                select(&shared, d.iItem as usize);
                if head.code == NM_RCLICK && row.key.starts_with('e') {
                    match menu(head.hwndFrom, &[("화면 가운데로 (F)", true), ("복제 (Ctrl+D)", true), ("지우기 (Delete)", true)]) {
                        Some(0) => shared.send(Input::Edit(Edit::Focus)),
                        Some(1) => shared.send(Input::Edit(Edit::Copy)),
                        Some(2) => shared.send(Input::Edit(Edit::Remove)),
                        _ => {}
                    }
                } else if head.code == NM_DBLCLK && row.key.starts_with('e') {
                    shared.send(Input::Edit(Edit::Focus));
                } else if head.code == NM_CLICK && row.key.is_empty() {
                    with(|u| {
                        let name = fold_name(&row);
                        match u.docks.folded.iter().position(|f| *f == name) {
                            Some(i) => {
                                u.docks.folded.remove(i);
                            }
                            None => u.docks.folded.push(name),
                        }
                    });
                    refresh_docks(&shared);
                }
            }
            _ => {}
        }
        0
    }
}

fn select(shared: &Shared, at: usize) {
    if let Some(Some(row)) = with(|u| u.docks.rows.get(at).cloned())
        && !row.key.is_empty()
    {
        close_editor(true);
        shared.send(Input::Edit(Edit::Select(row.key)));
    }
}

fn cell(u: &Ui, is_list: bool, at: usize, column: i32) -> String {
    if is_list {
        let Some(r) = u.docks.rows.get(at) else { return String::new() };
        let mark = if !r.key.is_empty() { "" } else if u.docks.folded.contains(&fold_name(r)) { "▶ " } else { "▼ " };
        return format!("{}{mark}{}", "     ".repeat(r.depth as usize), r.label);
    }
    let Some(p) = u.docks.props.get(at) else { return String::new() };
    match (p.name.is_empty(), column) {
        (true, 0) => p.group.to_string(),
        (true, _) => String::new(),
        (_, 0) => format!("   {}", p.name),
        _ => p.value.clone(),
    }
}

fn paint_of(u: &Ui, is_list: bool, at: usize) -> (u32, u32) {
    if is_list {
        return match u.docks.rows.get(at) {
            Some(r) if r.key.is_empty() => (FAINT, PANEL),
            Some(r) if r.key == u.docks.scene.selected => (0xffffff, PICKED),
            _ => (TEXT, PANEL),
        };
    }
    match u.docks.props.get(at) {
        Some(p) if p.name.is_empty() => (TEXT, LIFTED),
        Some(p) if p.own => (TEXT, PANEL),
        _ => (FAINT, PANEL),
    }
}

// Shows a menu at the mouse and returns the place of what was chosen. A name of "-" is a line.
pub fn menu(owner: HWND, names: &[(&str, bool)]) -> Option<usize> {
    unsafe {
        let m = CreatePopupMenu();
        for (i, (name, enabled)) in names.iter().enumerate() {
            let how = if *name == "-" { MF_SEPARATOR } else if *enabled { MF_STRING } else { MF_STRING | MF_GRAYED };
            AppendMenuW(m, how, i + 1, wide(name).as_ptr());
        }
        let mut at: POINT = zeroed();
        GetCursorPos(&mut at);
        let got = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY, at.x, at.y, 0, owner, null());
        DestroyMenu(m);
        usize::try_from(got - 1).ok()
    }
}

// ---- changing a value ----

const CHOICES: [(&str, &[&str]); 7] = [
    ("body", &["none", "static", "dynamic", "kinematic"]), ("shape", &["none", "box", "sphere", "mesh", "model"]),
    ("sensor", &["0", "1"]), ("visible", &["0", "1"]), ("glow", &["0", "1"]), ("once", &["0", "1"]), ("over", &["0", "1"]),
];

fn change(at: usize) {
    close_editor(true);
    let Some((list, main, shared, editor, prop)) = with(|u| (u.docks.props_list, u.main, u.shared.clone(), u.docks.editor, u.docks.props.get(at).cloned())) else {
        return;
    };
    let Some(prop) = prop.filter(|p| !p.name.is_empty()) else { return };
    if let Some((_, choices)) = CHOICES.iter().find(|c| c.0 == prop.name) {
        let names: Vec<(&str, bool)> = choices.iter().map(|c| (*c, true)).collect();
        if let Some(i) = menu(list, &names) {
            shared.send(Input::Edit(Edit::Set(prop.name, choices[i].into())));
        }
        return;
    }
    unsafe {
        if matches!(prop.name.as_str(), "color" | "sky") {
            let now = u32::from_str_radix(prop.value.trim_start_matches("0x"), 16).unwrap_or(0xffffff);
            let mut own = [rgb(0xffffff); 16];
            let mut c: CHOOSECOLORW = zeroed();
            c.lStructSize = size_of::<CHOOSECOLORW>() as u32;
            c.hwndOwner = main;
            c.rgbResult = rgb(now);
            c.lpCustColors = own.as_mut_ptr();
            c.Flags = CC_RGBINIT | CC_FULLOPEN;
            if ChooseColorW(&mut c) != 0 {
                shared.send(Input::Edit(Edit::Set(prop.name, format!("0x{:06x}", rgb(c.rgbResult)))));
            }
            return;
        }
        let mut r = RECT { left: LVIR_BOUNDS as i32, top: 1, right: 0, bottom: 0 };
        SendMessageW(list, LVM_GETSUBITEMRECT, at, &mut r as *mut _ as LPARAM);
        MapWindowPoints(list, main, &mut r as *mut _ as *mut POINT, 2);
        with(|u| (u.docks.editing, u.docks.was) = (prop.name.clone(), prop.value.clone()));
        set_text(editor, &prop.value);
        SetWindowPos(editor, HWND_TOP, r.left, r.top - 1, r.right - r.left, r.bottom - r.top + 3, SWP_SHOWWINDOW);
        SetFocus(editor);
        SendMessageW(editor, EM_SETSEL, 0, -1);
    }
}

// Closes the box over a value, and keeps what was typed or not.
pub fn close_editor(keep: bool) {
    // The name goes first: hiding the box takes the focus from it, which comes here again.
    let Some((editor, name, was, shared)) =
        with(|u| (u.docks.editor, std::mem::take(&mut u.docks.editing), u.docks.was.clone(), u.shared.clone()))
    else {
        return;
    };
    if name.is_empty() {
        return;
    }
    let text = text_of(editor);
    unsafe { ShowWindow(editor, SW_HIDE) };
    if keep && text != was {
        shared.send(Input::Edit(Edit::Set(name, text)));
    }
}

// ---- the mouse over the picture ----

pub fn mouse(w: HWND, m: u32, a: WPARAM, b: LPARAM) {
    let (x, y) = (b as i16 as f64, (b >> 16) as i16 as f64);
    unsafe {
        let mut r: RECT = zeroed();
        GetClientRect(w, &mut r);
        let (px, py) = (x / r.right.max(1) as f64, y / r.bottom.max(1) as f64);
        let Some((shared, old)) = with(|u| (u.shared.clone(), std::mem::replace(&mut u.mouse, (px, py)))) else { return };
        let edit = |e| shared.send(Input::Edit(e));
        match m {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                close_editor(true);
                SetFocus(w);
                SetCapture(w);
                if m == WM_LBUTTONDOWN {
                    edit(Edit::Down(px, py));
                }
            }
            WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
                if m == WM_LBUTTONUP {
                    edit(Edit::Up);
                }
                if a & (MK_LBUTTON | MK_RBUTTON | MK_MBUTTON) as usize == 0 {
                    ReleaseCapture();
                }
            }
            WM_MOUSEMOVE => {
                let (dx, dy) = (px - old.0, py - old.1);
                if a & MK_LBUTTON as usize != 0 {
                    edit(Edit::Drag(px, py));
                } else if a & MK_MBUTTON as usize != 0 || a & (MK_RBUTTON | MK_SHIFT) as usize == (MK_RBUTTON | MK_SHIFT) as usize {
                    edit(Edit::Slide(dx, dy));
                } else if a & MK_RBUTTON as usize != 0 {
                    edit(Edit::Turn(dx, dy));
                }
            }
            WM_MOUSEWHEEL => {
                with(|u| u.mouse = old);
                edit(Edit::Zoom((a >> 16) as i16 as f64 / 120.0));
            }
            _ => {}
        }
    }
}

// Keys of the editor. True if it was one. `text` if they are being typed into a box.
pub fn shortcut(key: usize, text: bool) -> bool {
    let Some((shared, view, shipping, playing)) = with(|u| (u.shared.clone(), u.view, u.shipping, u.docks.scene.playing)) else { return false };
    if shipping {
        return false;
    }
    let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
    match key as u16 {
        VK_F5 => press(PLAY),
        VK_F6 => press(RUN),
        VK_F7 => press(STEP),
        _ if text || playing => return false,
        VK_Z if ctrl => press(UNDO),
        VK_Y if ctrl => press(REDO),
        VK_D if ctrl => shared.send(Input::Edit(Edit::Copy)),
        VK_DELETE => shared.send(Input::Edit(Edit::Remove)),
        _ if ctrl || unsafe { GetFocus() } != view => return false,
        VK_Q => press(SELECT),
        VK_W => press(MOVE),
        VK_E => press(TURN),
        VK_R => press(SIZE),
        VK_F => shared.send(Input::Edit(Edit::Focus)),
        _ => return false,
    }
    true
}

// Buttons of the editor. False if it isn't one.
pub fn pressed(shared: &Shared, main: HWND, id: usize) -> bool {
    let Some((scene, view)) = with(|u| (u.docks.scene.clone(), u.view)) else { return false };
    let edit = |e| shared.send(Input::Edit(e));
    match id {
        PLAY => shared.send(Input::Play(!scene.playing)),
        SELECT => edit(Edit::Tool(Tool::Select)),
        MOVE => edit(Edit::Tool(Tool::Move)),
        TURN => edit(Edit::Tool(Tool::Turn)),
        SIZE => edit(Edit::Tool(Tool::Size)),
        SNAP => edit(Edit::Snap(!scene.snap)),
        GAME_VIEW => edit(Edit::GameCamera),
        UNDO => edit(Edit::Undo),
        REDO => edit(Edit::Redo),
        THINGS => {
            let kinds = [("상자", "box"), ("공", "ball"), ("바닥", "floor")];
            let mut names: Vec<(&str, bool)> = kinds.iter().map(|k| (k.0, true)).collect();
            if !scene.prefabs.is_empty() {
                names.push(("-", true));
            }
            names.extend(scene.prefabs.iter().map(|p| (p.as_str(), true)));
            if let Some(i) = menu(main, &names) {
                let what = kinds.get(i).map(|k| k.1.to_string()).or_else(|| scene.prefabs.get(i.checked_sub(4)?).cloned());
                if let Some(what) = what {
                    edit(Edit::Add(what));
                }
            }
        }
        _ => return false,
    }
    unsafe { SetFocus(view) };
    true
}
