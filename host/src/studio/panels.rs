// The editor's docks around the picture: tools, the list of things, the inspector, and the dark look they share.
use super::*;
use crate::assets::{self, Preview};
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

#[derive(Clone, Copy, PartialEq)]
pub enum Low {
    Log,
    Files,
    Assets,
    Pace,
    Past,
}

#[derive(Clone, Copy, PartialEq)]
enum Which {
    Things,
    Props,
    Files,
    Assets,
    Past,
}

// A number of the inspector that the mouse pulls at.
#[derive(Clone)]
struct Scrub {
    name: String,
    was: String,
    now: String,
    part: usize, // of `x,y,z`
    from: i32,
}

// Going through the world while the right button is down.
pub struct Fly {
    last: Option<std::time::Instant>,
    pub speed: f64, // units a second
    orbit: bool, // the left button turns around the middle
}

impl Default for Fly {
    fn default() -> Fly {
        Fly { last: None, speed: 6.0, orbit: false }
    }
}

// What a dock's edge is being pulled.
#[derive(Clone, Copy, PartialEq)]
pub enum Edge {
    Left,
    Right,
    Low,
}

pub struct Docks {
    pub sizes: [i32; 4], // left, right, low, and right while it shows the chat; in units of 1/96 inch
    pub pulled: Option<Edge>,
    pub low: Low,
    pub chat: bool, // at the right, instead of the inspector
    pub low_buttons: Vec<HWND>,
    pub filter: HWND,
    pub trouble: bool, // only lines that tell of something wrong
    pub log: String,
    pub seek: [HWND; 2], // what to look for among the files and among the assets
    pub files_list: HWND,
    pub files: Vec<Row>,
    pub file: String, // the chosen one
    pub assets_list: HWND,
    pub assets: Vec<Row>,
    pub asset: String,
    pub past_list: HWND, // of the changes
    past_at: usize,      // the line that was last brought into sight
    pub picture: HWND,
    pub about: HWND,
    pub preview: Preview,
    pub graph: play::Frame,
    pub carried: Option<String>, // an asset or a prefab on its way to the picture, or a thing to its parent in the list
    over: Option<usize>, // the line of the list that would take it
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
    scrub: Option<Scrub>,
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
        GRID => s.grid,
        MARKS => s.marks,
        TAB_PACE => u.docks.low == Low::Pace,
        TAB_PAST => u.docks.low == Low::Past,
        TAB_LOG => u.docks.low == Low::Log,
        TAB_FILES => u.docks.low == Low::Files,
        TAB_ASSETS => u.docks.low == Low::Assets,
        TAB_PROPS => !u.docks.chat,
        CHAT => u.docks.chat,
        TROUBLE => u.docks.trouble,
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

// An empty picture makes the rows as high as they are easy to hit.
pub fn row_height(list: HWND, dpi: i32) {
    unsafe {
        let old = SendMessageW(list, LVM_SETIMAGELIST, LVSIL_SMALL as usize, ImageList_Create(1, 21 * dpi / 96, ILC_COLOR, 1, 0));
        if old != 0 {
            ImageList_Destroy(old as _);
        }
    }
}

pub fn make_docks(make: &Maker, main: HWND, dpi: i32, saved: &str) -> Docks {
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
            row_height(w, dpi);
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
        let names = [
            ("기록", TAB_LOG), ("파일", TAB_FILES), ("에셋", TAB_ASSETS), ("속성", TAB_PROPS), ("AI 대화", CHAT), ("문제만", TROUBLE), ("지우기", CLEAR),
            ("열기", OPEN_FILE), ("새 게임", NEW), ("메모장으로", NOTEPAD), ("듣기", LISTEN), ("고른 물체에 입히기", USE),
            ("성능", TAB_PACE), ("변경", TAB_PAST),
        ];
        let low_buttons = names.iter().map(|(t, id)| make.button(main, t, *id)).collect();
        let filter = make.one_line(main);
        SendMessageW(filter, EM_SETCUEBANNER, 1, wide("기록에서 찾기").as_ptr() as LPARAM);
        let (files_list, assets_list) = (list_of(FILES, &[300]), list_of(ASSETS, &[300]));
        let seek = ["이름이나 폴더로 찾기", "이름이나 종류로 찾기"].map(|hint| {
            let w = make.one_line(main);
            SendMessageW(w, EM_SETCUEBANNER, 1, wide(hint).as_ptr() as LPARAM);
            w
        });
        let past_list = list_of(PAST, &[300]);
        let picture = make.control(main, "RattlePicture", "", 0, 0);
        let about = make.many_lines(main, true);
        let numbers: Vec<i32> = saved.split_whitespace().filter_map(|n| n.parse().ok()).collect();
        Docks {
            sizes: numbers.try_into().unwrap_or([230, 310, 200, 400]), pulled: None, low: Low::Log, chat: false, low_buttons, filter, trouble: false,
            log: String::new(), seek, files_list, files: Vec::new(), file: String::new(), assets_list, assets: Vec::new(), asset: String::new(), past_list, past_at: 0, picture, about,
            preview: Preview::default(), graph: play::Frame::default(), carried: None, over: None,
            // Not as any game is, so that the first look at one sets every button.
            scene: Scene { undo: true, redo: true, ..Scene::default() }, rows: Vec::new(), props: Vec::new(), folded: Vec::new(), search, list, title, props_list, meaning, editor,
            editing: String::new(), was: String::new(), scrub: None, brushes: [CreateSolidBrush(rgb(BACK)), CreateSolidBrush(rgb(PANEL))],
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
            let changed = rows != d.rows || old.marked != scene.marked;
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
        refresh_low(shared);
        set_text(title, if scene.title.is_empty() { "목록이나 화면에서 고르세요" } else { &scene.title });
        if (old.tool, old.snap, old.grid, old.marks, old.free, old.playing, old.undo, old.redo) != (scene.tool, scene.snap, scene.grid, scene.marks, scene.free, scene.playing, scene.undo, scene.redo) {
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

// The docks below: the log takes news by itself, files are looked for again, and a picture comes when it is made.
pub fn refresh_low(shared: &Shared) {
    let Some((low, seek, files, files_list, old, assets_list, had, about, picture, key)) = with(|u| {
        let d = &u.docks;
        (d.low, d.seek, d.files.clone(), d.files_list, d.assets.clone(), d.assets_list, d.preview.key.clone(), d.about, d.picture, d.asset.clone())
    }) else {
        return;
    };
    unsafe {
        let show = |list: HWND, n: usize| {
            SendMessageW(list, LVM_SETITEMCOUNT, n, LVSICF_NOSCROLL as isize);
            InvalidateRect(list, null(), 0);
        };
        if low == Low::Files {
            let new = assets::files(&with(|u| text_of(u.custom)).filter(|c| !c.trim().is_empty()).unwrap_or("Custom".into()));
            let new = assets::sift(new, &text_of(seek[0]));
            if new != files {
                let n = new.len();
                with(|u| u.docks.files = new);
                show(files_list, n);
            }
        }
        let new = assets::sift(with(|u| u.docks.scene.assets.clone()).unwrap_or_default(), &text_of(seek[1]));
        if new != old {
            let n = new.len();
            with(|u| u.docks.assets = new);
            show(assets_list, n);
        }
        if low == Low::Pace {
            let paces: Vec<play::Pace> = lock(&shared.pace).iter().copied().collect();
            let most = shared.max_fps.load(Ordering::Relaxed);
            let time = 1_000_000 / if most > 0 { most as u32 } else { 60 };
            let graph = assets::graph(&paces, time);
            with(|u| u.docks.graph = graph);
            set_text(about, &lines(&format!("{}그림 품질  {}\n그리는 것  {}\n", assets::figures(&paces, time), ["", "낮음", "보통", "높음"][shared.graded.load(Ordering::Relaxed) as usize & 3], lock(&shared.drawer))));
            InvalidateRect(picture, null(), 0);
        }
        if low == Low::Past
            && let Some((list, scene)) = with(|u| (u.docks.past_list, u.docks.scene.clone()))
        {
            set_text(about, &lines(if scene.done == 0 { "이 게임을 처음 열었을 때입니다. 줄을 누르면 파일이 그때로 돌아갑니다." } else { &scene.news }));
            show(list, scene.past.len());
            if with(|u| std::mem::replace(&mut u.docks.past_at, scene.done)) != Some(scene.done) {
                SendMessageW(list, LVM_ENSUREVISIBLE, scene.done, 0);
            }
        }
        let made = lock(&shared.preview).clone();
        if made.key == key && made.key != had {
            if low == Low::Assets {
                set_text(about, &lines(&made.text));
            }
            with(|u| u.docks.preview = made);
            InvalidateRect(picture, null(), 1);
            arrange_main();
        }
    }
}

// Keys in the boxes that look for files and assets: Enter takes the first that was found, the down arrow goes to the list, Esc empties the box.
pub fn seek_key(w: HWND, key: usize) -> bool {
    let Some(Some((which, list, first, shared))) = with(|u| {
        let d = &u.docks;
        let (which, list) = [(Which::Files, d.files_list), (Which::Assets, d.assets_list)][d.seek.iter().position(|s| *s == w)?];
        Some((which, list, rows_of(u, which).iter().position(|r| !r.key.is_empty()), u.shared.clone()))
    }) else {
        return false;
    };
    match key as u16 {
        VK_ESCAPE => set_text(w, ""),
        VK_RETURN | VK_DOWN => {
            if let Some(at) = first {
                select(&shared, which, at);
                unsafe {
                    if key as u16 == VK_DOWN {
                        let mut on: LVITEMW = zeroed();
                        (on.state, on.stateMask) = (LVIS_SELECTED | LVIS_FOCUSED, LVIS_SELECTED | LVIS_FOCUSED);
                        SetFocus(list);
                        SendMessageW(list, LVM_SETITEMSTATE, at, &on as *const _ as LPARAM);
                    }
                    SendMessageW(list, LVM_ENSUREVISIBLE, at, 0);
                }
            }
        }
        _ => return false,
    }
    true
}

// New lines of the log.
pub fn add_log(news: &str) {
    if news.is_empty() {
        return;
    }
    let Some((log, filter, trouble)) = with(|u| {
        let all = &mut u.docks.log;
        all.push_str(news);
        if all.len() > 400_000 {
            let cut = (200_000..).find(|i| all.is_char_boundary(*i)).unwrap_or(0);
            all.drain(..cut);
        }
        (u.log, u.docks.filter, u.docks.trouble)
    }) else {
        return;
    };
    let search = text_of(filter);
    let some: String = news.lines().filter(|l| assets::passes(l, &search, trouble)).map(|l| format!("{l}\n")).collect();
    append(log, &some);
}

pub fn filter_log() {
    let Some((all, log)) = with(|u| (std::mem::take(&mut u.docks.log), u.log)) else { return };
    set_text(log, "");
    add_log(&all);
}

pub fn picture_window_paint(dc: HDC, r: &RECT) {
    if with(|u| u.docks.low) != Some(Low::Pace) {
        fill_rect(dc, r, PANEL);
    }
    with(|u| {
        let f = if u.docks.low == Low::Pace { &u.docks.graph } else { &u.docks.preview.frame };
        if u.docks.low == Low::Pace {
            stretch(dc, f, *r);
        } else if f.width > 0 {
            let k = (r.right as f64 / f.width as f64).min(r.bottom as f64 / f.height as f64);
            let (w, h) = ((f.width as f64 * k) as i32, (f.height as f64 * k) as i32);
            stretch(dc, f, RECT { left: (r.right - w) / 2, top: (r.bottom - h) / 2, right: w, bottom: h });
        }
    });
}

// ---- lists ----

pub fn notified(b: LPARAM) -> LRESULT {
    unsafe {
        let head = &*(b as *const NMHDR);
        let found = with(|u| {
            let d = &u.docks;
            let all = [(d.list, Which::Things), (d.props_list, Which::Props), (d.files_list, Which::Files), (d.assets_list, Which::Assets), (d.past_list, Which::Past)];
            (all.iter().find(|l| l.0 == head.hwndFrom).map(|l| l.1), u.shared.clone())
        });
        let Some((Some(which), shared)) = found else { return 0 };
        let is_list = which != Which::Props;
        match head.code {
            LVN_GETDISPINFOW => {
                let d = &mut *(b as *mut NMLVDISPINFOW);
                if d.item.mask & LVIF_TEXT != 0 && d.item.cchTextMax > 0 {
                    let text = with(|u| cell(u, which, d.item.iItem as usize, d.item.iSubItem)).unwrap_or_default();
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
                        let (text, back) = with(|u| paint_of(u, which, d.nmcd.dwItemSpec)).unwrap_or((TEXT, PANEL));
                        d.clrText = rgb(text);
                        d.clrTextBk = rgb(back);
                        return if is_list { CDRF_NEWFONT } else { CDRF_NOTIFYSUBITEMDRAW } as LRESULT;
                    }
                    _ => {
                        // The value is as bright as its name only if the file says it.
                        let (text, back) = with(|u| paint_of(u, which, d.nmcd.dwItemSpec)).unwrap_or((TEXT, PANEL));
                        d.clrText = rgb(text);
                        d.clrTextBk = rgb(back);
                        return CDRF_NEWFONT as LRESULT;
                    }
                }
            }
            LVN_BEGINDRAG if !is_list => {
                let d = &*(b as *const NMLISTVIEW);
                grab(head.hwndFrom, d.iItem.max(0) as usize, d.ptAction);
            }
            // Typing in a list goes to the next line that starts so.
            LVN_ODFINDITEMW => {
                let d = &*(b as *const NMLVFINDITEMW);
                if d.lvfi.flags & (LVFI_STRING | LVFI_PARTIAL) == 0 || d.lvfi.psz.is_null() {
                    return -1;
                }
                let n = (0..).take_while(|i| *d.lvfi.psz.add(*i) != 0).count();
                let typed = String::from_utf16_lossy(std::slice::from_raw_parts(d.lvfi.psz, n)).to_lowercase();
                return with(|u| {
                    let rows = rows_of(u, which);
                    let from = d.iStart.max(0) as usize;
                    (from..rows.len()).chain(0..from.min(rows.len())).find(|i| !rows[*i].key.is_empty() && rows[*i].label.to_lowercase().starts_with(&typed))
                }).flatten().map_or(-1, |i| i as LRESULT);
            }
            LVN_BEGINDRAG => {
                let d = &*(b as *const NMLISTVIEW);
                let main = with(|u| {
                    let key = rows_of(u, which).get(d.iItem.max(0) as usize).map(|r| r.key.clone()).unwrap_or_default();
                    let thing = which == Which::Things && is_thing(&key) && !u.docks.scene.playing;
                    let fits = thing || ["p:", "texture ", "model ", "anim ", "effect "].iter().any(|k| key.starts_with(k)) && which != Which::Files;
                    u.docks.carried = Some(key).filter(|_| fits);
                    u.docks.carried.as_ref().map(|_| u.main)
                });
                if let Some(Some(main)) = main {
                    SetCapture(main);
                }
            }
            LVN_ITEMCHANGED => {
                let d = &*(b as *const NMLISTVIEW);
                if d.iItem >= 0 && d.uNewState & LVIS_SELECTED != 0 && d.uOldState & LVIS_SELECTED == 0 {
                    if is_list && !held(VK_CONTROL) {
                        select(&shared, which, d.iItem as usize);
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
                let row = with(|u| rows_of(u, which).get(d.iItem as usize).cloned()).flatten();
                let Some(row) = row else { return 0 };
                if which == Which::Things && held(VK_CONTROL) && row.key.starts_with('e') {
                    if head.code == NM_CLICK {
                        shared.send(Input::Edit(Edit::Also(row.key)));
                    }
                    return 0;
                }
                // The menu is for all that are chosen, if this is one of them.
                if head.code != NM_RCLICK || with(|u| u.docks.scene.marked.contains(&row.key)) != Some(true) {
                    select(&shared, which, d.iItem as usize);
                }
                if which == Which::Files && head.code == NM_RCLICK && !row.key.is_empty() {
                    if let Some(main) = with(|u| u.main) {
                        desk::file_menu(head.hwndFrom, main, &shared, &row.key);
                    }
                    return 0;
                }
                if which != Which::Things {
                    if head.code == NM_DBLCLK && !row.key.is_empty() && which != Which::Past {
                        press(if which == Which::Files { OPEN_FILE } else if row.key.starts_with("sound") || row.key.starts_with("tune") { LISTEN } else { USE });
                    }
                    return 0;
                }
                if head.code == NM_RCLICK && row.key.starts_with('e') {
                    match menu(head.hwndFrom, &[("화면 가운데로 (F)", true), ("바닥에 붙이기 (End)", true), ("이름 바꾸기 (F2)", true), ("-", true), ("복사 (Ctrl+C)", true), ("잘라내기 (Ctrl+X)", true), ("붙여넣기 (Ctrl+V)", true),
                        ("복제 (Ctrl+D)", true), ("지우기 (Delete)", true)]) {
                        Some(0) => shared.send(Input::Edit(Edit::Focus)),
                        Some(1) => shared.send(Input::Edit(Edit::Ground)),
                        Some(2) => rename(),
                        Some(4) => clip(&shared, 'C'),
                        Some(5) => clip(&shared, 'X'),
                        Some(6) => clip(&shared, 'V'),
                        Some(7) => shared.send(Input::Edit(Edit::Copy)),
                        Some(8) => shared.send(Input::Edit(Edit::Remove)),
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

fn held(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(key as i32) < 0 }
}

fn is_thing(key: &str) -> bool {
    key.strip_prefix('e').is_some_and(|n| n.parse::<i64>().is_ok())
}

fn rows_of(u: &Ui, which: Which) -> &[Row] {
    match which {
        Which::Files => &u.docks.files,
        Which::Assets => &u.docks.assets,
        Which::Past => &u.docks.scene.past,
        _ => &u.docks.rows,
    }
}

fn select(shared: &Shared, which: Which, at: usize) {
    if let Some(Some(row)) = with(|u| rows_of(u, which).get(at).cloned())
        && !row.key.is_empty()
    {
        close_editor(true);
        match which {
            Which::Things | Which::Props => shared.send(Input::Edit(Edit::Select(row.key))),
            Which::Past => shared.send(Input::Edit(Edit::Goto(at))),
            Which::Files => {
                let list = with(|u| {
                    u.docks.file = row.key;
                    u.docks.files_list
                });
                unsafe { InvalidateRect(list.unwrap_or(null_mut()), null(), 0) };
            }
            Which::Assets => {
                let list = with(|u| {
                    u.docks.asset = row.key.clone();
                    u.docks.assets_list
                });
                unsafe { InvalidateRect(list.unwrap_or(null_mut()), null(), 0) };
                shared.send(Input::Look(row.key));
            }
        }
    }
}

fn cell(u: &Ui, which: Which, at: usize, column: i32) -> String {
    if which != Which::Props {
        let Some(r) = rows_of(u, which).get(at) else { return String::new() };
        let mark = if !r.key.is_empty() || which != Which::Things { "" } else if u.docks.folded.contains(&fold_name(r)) { "▶ " } else { "▼ " };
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

fn paint_of(u: &Ui, which: Which, at: usize) -> (u32, u32) {
    if which == Which::Past {
        // What is undone waits below, until something new takes its place.
        return match at.cmp(&u.docks.scene.done) {
            std::cmp::Ordering::Less => (TEXT, PANEL),
            std::cmp::Ordering::Equal => (0xffffff, PICKED),
            _ => (FAINT, PANEL),
        };
    }
    if which != Which::Props {
        let chosen = match which {
            Which::Files => &u.docks.file,
            Which::Assets => &u.docks.asset,
            _ => &u.docks.scene.selected,
        };
        return match rows_of(u, which).get(at) {
            Some(_) if which == Which::Things && u.docks.over == Some(at) => (0xffffff, LIVE),
            Some(r) if r.key.is_empty() => (FAINT, PANEL),
            Some(r) if r.key == *chosen || which == Which::Things && u.docks.scene.marked.contains(&r.key) => (0xffffff, PICKED),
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

const CHOICES: [(&str, &[&str]); 8] = [
    ("body", &["none", "static", "dynamic", "kinematic"]), ("shape", &["none", "box", "sphere", "mesh", "model"]),
    ("sensor", &["0", "1"]), ("visible", &["0", "1"]), ("glow", &["0", "1"]), ("once", &["0", "1"]), ("burst", &["0", "1"]), ("over", &["0", "1"]),
];

const NAMED: [(&str, &str); 4] = [("tex", "texture"), ("model", "model"), ("anim", "anim"), ("fx", "effect")];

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
    // The assets that fit, by name.
    if let Some((_, kind)) = NAMED.iter().find(|n| n.0 == prop.name) {
        let rows = with(|u| u.docks.scene.assets.clone()).unwrap_or_default();
        let mut names = vec!["none"];
        names.extend(rows.iter().filter_map(|r| r.key.strip_prefix(kind)?.strip_prefix(' ')));
        if names.len() > 1 {
            let all: Vec<(&str, bool)> = names.iter().map(|n| (*n, true)).collect();
            if let Some(i) = menu(list, &all) {
                shared.send(Input::Edit(Edit::Set(prop.name, names[i].into())));
            }
            return;
        }
    }
    unsafe {
        if matches!(prop.name.as_str(), "color" | "sky" | "horizon") {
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

// Takes hold of the number under the mouse, to change it by pulling.
fn grab(list: HWND, at: usize, point: POINT) {
    let Some((main, prop)) = with(|u| (u.main, u.docks.props.get(at).cloned())) else { return };
    let Some(prop) = prop.filter(|p| !p.name.is_empty() && !CHOICES.iter().any(|c| c.0 == p.name)) else { return };
    unsafe {
        let mut r = RECT { left: LVIR_LABEL as i32, top: 1, right: 0, bottom: 0 };
        SendMessageW(list, LVM_GETSUBITEMRECT, at, &mut r as *mut _ as LPARAM);
        // Which of `x,y,z` it is, by how wide the words before it are.
        let dc = GetDC(list);
        let old = SelectObject(dc, SendMessageW(list, WM_GETFONT, 0, 0) as _);
        let wide_to = |text: &str| {
            let mut size: windows_sys::Win32::Foundation::SIZE = zeroed();
            let text: Vec<u16> = text.encode_utf16().collect();
            GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size);
            size.cx
        };
        let part = prop.value.match_indices(',').filter(|(i, _)| point.x > r.left + 6 + wide_to(&prop.value[..*i])).count();
        SelectObject(dc, old);
        ReleaseDC(list, dc);
        if point.x < r.left && prop.value.contains(',') || crate::edit::scrubbed(&prop.name, &prop.value, part, 0.0).is_none() {
            return;
        }
        close_editor(true);
        let mut from = POINT { x: point.x, y: point.y };
        MapWindowPoints(list, main, &mut from, 1);
        with(|u| u.docks.scrub = Some(Scrub { name: prop.name, was: prop.value.clone(), now: prop.value, part, from: from.x }));
        SetCapture(main);
        SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
    }
}

// The mouse pulls at a number: a step for every four points, ten with Shift.
fn scrub(m: u32, x: i32) -> bool {
    let Some((Some(mut s), dpi, shared)) = with(|u| (u.docks.scrub.clone(), u.dpi, u.shared.clone())) else { return false };
    if m == WM_MOUSEMOVE {
        let steps = (x - s.from) as f64 * 96.0 / dpi as f64 / 4.0 * if held(VK_SHIFT) { 10.0 } else { 1.0 };
        if let Some(now) = crate::edit::scrubbed(&s.name, &s.was, s.part, steps).filter(|n| *n != s.now) {
            s.now = now.clone();
            shared.send(Input::Edit(Edit::Scrub(s.name.clone(), now)));
            with(|u| u.docks.scrub = Some(s));
        }
        unsafe { SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE)) };
    } else if m == WM_LBUTTONUP {
        with(|u| u.docks.scrub = None);
        unsafe { ReleaseCapture() };
        if s.now != s.was {
            shared.send(Input::Edit(Edit::Set(s.name, s.now)));
        }
    }
    true
}

// Opens the box over the name of what is chosen.
fn rename() {
    if with(|u| u.docks.chat) == Some(true) {
        press(TAB_PROPS);
    }
    if let Some(Some(at)) = with(|u| u.docks.props.iter().position(|p| p.name == "name")) {
        unsafe { SendMessageW(with(|u| u.docks.props_list).unwrap_or(null_mut()), LVM_ENSUREVISIBLE, at, 0) };
        change(at);
    }
}

// Copies, cuts or pastes what is chosen, as the text that the game file has for it.
fn clip(shared: &Shared, what: char) {
    let Some(main) = with(|u| u.main) else { return };
    if what == 'V' {
        return shared.send(Input::Edit(Edit::Paste(desk::pasted(main))));
    }
    let text = lock(&shared.scene).text.clone();
    if !text.is_empty() && desk::copy(main, &text) && what == 'X' {
        shared.send(Input::Edit(Edit::Remove));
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
        let Some((shared, old, playing)) = with(|u| (u.shared.clone(), std::mem::replace(&mut u.mouse, (px, py)), u.docks.scene.playing)) else { return };
        let edit = |e| shared.send(Input::Edit(e));
        match m {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                close_editor(true);
                SetFocus(w);
                SetCapture(w);
                // While the game runs, a click only gives it the keys.
                let orbit = m == WM_LBUTTONDOWN && held(VK_MENU);
                with(|u| u.fly.orbit = orbit);
                if m == WM_RBUTTONDOWN && !playing {
                    with(|u| u.fly.last = Some(std::time::Instant::now()));
                    SetTimer(w, 1, 15, None);
                }
                if m == WM_LBUTTONDOWN && !playing && !orbit {
                    edit(if held(VK_CONTROL) { Edit::Mark(px, py) } else { Edit::Down(px, py) });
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
                    edit(if with(|u| u.fly.orbit) == Some(true) { Edit::Orbit(dx, dy) } else { Edit::Drag(px, py) });
                } else if a & MK_MBUTTON as usize != 0 || a & (MK_RBUTTON | MK_SHIFT) as usize == (MK_RBUTTON | MK_SHIFT) as usize && flying() == [0.0; 3] {
                    edit(Edit::Slide(dx, dy));
                } else if a & MK_RBUTTON as usize != 0 {
                    edit(Edit::Turn(dx, dy));
                }
            }
            WM_MOUSEWHEEL => {
                with(|u| u.mouse = old);
                let steps = (a >> 16) as i16 as f64 / 120.0;
                if held(VK_RBUTTON) && !playing {
                    // How fast it flies.
                    with(|u| u.fly.speed = (u.fly.speed * 1.25f64.powf(steps)).clamp(0.5, 200.0));
                } else {
                    edit(Edit::Zoom(steps));
                }
            }
            _ => {}
        }
    }
}

// Which way the keys want to fly: right, up, forward.
fn flying() -> [f64; 3] {
    let way = |to: u16, from: u16| held(to) as i32 as f64 - held(from) as i32 as f64;
    [way(VK_D, VK_A), way(VK_E, VK_Q), way(VK_W, VK_S)]
}

// Comes every few milliseconds while the right button is down over the picture.
pub fn fly(w: HWND) {
    let Some((Some(last), speed, shared)) = with(|u| (u.fly.last, u.fly.speed, u.shared.clone())) else { return };
    if !held(VK_RBUTTON) {
        with(|u| u.fly.last = None);
        unsafe { KillTimer(w, 1) };
        return;
    }
    let now = std::time::Instant::now();
    with(|u| u.fly.last = Some(now));
    // A window that was busy for long shouldn't throw the person far away.
    let far = now.duration_since(last).as_secs_f64().min(0.1) * speed * if held(VK_SHIFT) { 4.0 } else { 1.0 };
    let by = flying().map(|k| k * far);
    if by != [0.0; 3] {
        shared.send(Input::Edit(Edit::Fly(by)));
    }
}

// Keys of the editor. True if it was one. `text` if they are being typed into a box.
pub fn shortcut(key: usize, text: bool) -> bool {
    let Some((shared, view, shipping, playing)) = with(|u| (u.shared.clone(), u.view, u.shipping, u.docks.scene.playing)) else { return false };
    if shipping {
        return false;
    }
    let ctrl = held(VK_CONTROL);
    // Ctrl+F looks among what one is looking at.
    let low = with(|u| {
        let (d, on) = (&u.docks, unsafe { GetFocus() });
        [(Low::Files, d.files_list, d.seek[0]), (Low::Assets, d.assets_list, d.seek[1])].into_iter().find(|l| d.low == l.0 && (on == l.1 || on == l.2)).map(|l| l.2)
    });
    match key as u16 {
        VK_F5 => press(PLAY),
        VK_F6 => press(RUN),
        VK_F7 => press(STEP),
        VK_F if ctrl && low.flatten().is_some() => {
            let seek = low.flatten().unwrap_or(null_mut());
            unsafe {
                SetFocus(seek);
                SendMessageW(seek, EM_SETSEL, 0, -1);
            }
        }
        _ if text || playing || !with(|u| [u.view, u.docks.list, u.docks.props_list]).is_some_and(|w| w.contains(&unsafe { GetFocus() })) => return false,
        VK_O if ctrl => press(OPEN),
        VK_N if ctrl => press(NEW),
        VK_F if ctrl => {
            let search = with(|u| u.docks.search).unwrap_or(null_mut());
            unsafe {
                SetFocus(search);
                SendMessageW(search, EM_SETSEL, 0, -1);
            }
        }
        // Many hands do this by themselves.
        VK_S if ctrl => shared.say("바꾸는 즉시 게임 파일에 저장되므로 따로 저장하지 않아도 됩니다."),
        VK_A if ctrl => shared.send(Input::Edit(Edit::All)),
        VK_C if ctrl => clip(&shared, 'C'),
        VK_X if ctrl => clip(&shared, 'X'),
        VK_V if ctrl => clip(&shared, 'V'),
        VK_Z if ctrl && held(VK_SHIFT) => press(REDO),
        VK_Z if ctrl => press(UNDO),
        VK_Y if ctrl => press(REDO),
        VK_D if ctrl => shared.send(Input::Edit(Edit::Copy)),
        VK_DELETE => shared.send(Input::Edit(Edit::Remove)),
        VK_F2 => rename(),
        VK_END if unsafe { GetFocus() } == view => shared.send(Input::Edit(Edit::Ground)),
        _ if ctrl || unsafe { GetFocus() } != view => return false,
        // These fly while the right button is down.
        VK_W | VK_A | VK_S | VK_D | VK_Q | VK_E if held(VK_RBUTTON) => {}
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
        GRID => edit(Edit::Grid(!scene.grid)),
        MARKS => edit(Edit::Marks(!scene.marks)),
        GAME_VIEW if scene.free => match menu(main, &[("게임 카메라로 보기", true), ("이 시점을 게임 카메라로 저장", true)]) {
            Some(0) => edit(Edit::GameCamera),
            Some(1) => edit(Edit::CameraHere),
            _ => {}
        },
        GAME_VIEW => {}
        UNDO => edit(Edit::Undo),
        REDO => edit(Edit::Redo),
        TAB_LOG | TAB_FILES | TAB_ASSETS | TAB_PACE | TAB_PAST => {
            let first = with(|u| {
                u.docks.low = match id {
                    TAB_LOG => Low::Log,
                    TAB_FILES => Low::Files,
                    TAB_PACE => Low::Pace,
                    TAB_PAST => Low::Past,
                    _ => Low::Assets,
                };
                // Something to see at once.
                u.docks.assets.iter().position(|r| !r.key.is_empty()).filter(|_| id == TAB_ASSETS && u.docks.asset.is_empty())
            });
            // The words beside the picture are the asset's or the pace's.
            if let Some((about, text)) = with(|u| (u.docks.about, u.docks.preview.text.clone())).filter(|_| id == TAB_ASSETS) {
                set_text(about, &lines(&text));
            }
            if let Some(Some(at)) = first {
                select(shared, Which::Assets, at);
            }
            refresh_low(shared);
            arrange_main();
        }
        TAB_PROPS | CHAT => {
            let ask = with(|u| {
                u.docks.chat = id == CHAT;
                u.ask
            });
            arrange_main();
            if id == CHAT {
                unsafe { SetFocus(ask.unwrap_or(null_mut())) };
                return true;
            }
        }
        TROUBLE => {
            with(|u| u.docks.trouble = !u.docks.trouble);
            filter_log();
            repaint_buttons();
        }
        CLEAR => {
            with(|u| u.docks.log.clear());
            filter_log();
        }
        OPEN_FILE | NOTEPAD => {
            let path = with(|u| u.docks.file.clone()).unwrap_or_default();
            if path.is_empty() {
                return true;
            }
            // Only a game can be opened as one. What is in Custom belongs to every game.
            if id == OPEN_FILE && path.starts_with("games") && path.ends_with(".rw") {
                shared.send(Input::Open(path));
            } else {
                unsafe { ShellExecuteW(main, wide("open").as_ptr(), wide("notepad.exe").as_ptr(), wide(&format!("\"{path}\"")).as_ptr(), null(), SW_SHOWNORMAL) };
            }
        }
        NEW => {
            let path = (1..).map(|n| format!("games\\my{n}.rw")).find(|p| !std::path::Path::new(p).exists()).unwrap_or_default();
            match std::fs::write(&path, assets::NEW_GAME) {
                Ok(()) => {
                    with(|u| u.docks.file = path.clone());
                    shared.send(Input::Open(path));
                }
                Err(e) => message(main, &format!("게임을 만들지 못했습니다: {e}")),
            }
        }
        LISTEN => {
            // The samples have to stay where they are while they play, so the last ones are let go only when others begin.
            unsafe { PlaySoundW(null(), null_mut(), 0) };
            thread_local!(static WAV: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) });
            let wav = with(|u| u.docks.preview.wav.clone()).unwrap_or_default();
            if !wav.is_empty() {
                WAV.with(|w| {
                    *w.borrow_mut() = wav;
                    unsafe { PlaySoundW(w.borrow().as_ptr() as *const u16, null_mut(), SND_MEMORY | SND_ASYNC) };
                });
            }
        }
        USE => edit(Edit::Use(with(|u| u.docks.asset.clone()).unwrap_or_default())),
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

fn repaint_buttons() {
    for b in with(|u| [&u.buttons[..], &u.docks.low_buttons[..]].concat()).unwrap_or_default() {
        unsafe { InvalidateRect(b, null(), 0) };
    }
}

// ---- laying them out ----

pub fn arrange_docks(r: &RECT) {
    let Some((view, log, command, status, talk, dpi, buttons)) =
        with(|u| (u.view, u.log, u.command, u.status, u.talk, u.dpi, u.docks.low_buttons.clone()))
    else {
        return;
    };
    let Some((sizes, low, chat, d, wav)) = with(|u| {
        let d = &u.docks;
        let all = [d.search, d.list, d.title, d.props_list, d.meaning, d.filter, d.files_list, d.assets_list, d.picture, d.about, d.past_list];
        (d.sizes, d.low, d.chat, all, !d.preview.wav.is_empty())
    }) else {
        return;
    };
    let seek = with(|u| u.docks.seek).unwrap_or([null_mut(); 2]);
    let [search, list, title, props_list, meaning, filter, files_list, assets_list, picture, about, past_list] = d;
    let s = |n: i32| n * dpi / 96;
    let show = |w: HWND, on: bool| unsafe { ShowWindow(w, if on { SW_SHOWNA } else { SW_HIDE }) };
    let (top, gap) = (s(42), s(5));
    let left = s(sizes[0]).clamp(s(120), r.right / 3);
    let right = s(sizes[if chat { 3 } else { 1 }]).clamp(s(if chat { 330 } else { 200 }), r.right / 2);
    let below = s(sizes[2]).clamp(s(90), (r.bottom - top) * 3 / 4);
    let high = r.bottom - top - gap;
    place(search, gap, top, left - gap, s(24));
    place(list, gap, top + s(28), left - gap, high - s(28));

    let (x, y) = (left + gap, r.bottom - below);
    let width = r.right - left - right - gap * 2;
    place(view, x, top, width, y - top);
    for (i, b) in buttons.iter().take(3).enumerate() {
        place(*b, x + i as i32 * s(56), y + gap, s(53), s(24));
    }
    place(buttons[12], x + s(168), y + gap, s(53), s(24));
    place(buttons[13], x + s(224), y + gap, s(53), s(24));
    place(status, x + s(288), y + gap + s(3), width - s(292), s(20));
    let y = y + gap + s(28);
    let inside = r.bottom - gap - y;
    for (w, on) in [(log, Low::Log), (command, Low::Log), (filter, Low::Log), (buttons[5], Low::Log), (buttons[6], Low::Log), (files_list, Low::Files), (seek[0], Low::Files), (seek[1], Low::Assets),
        (buttons[7], Low::Files), (buttons[8], Low::Files), (buttons[9], Low::Files), (assets_list, Low::Assets), (past_list, Low::Past)]
    {
        show(w, on == low);
    }
    show(picture, matches!(low, Low::Assets | Low::Pace));
    show(about, matches!(low, Low::Assets | Low::Pace | Low::Past));
    show(buttons[10], low == Low::Assets && wav);
    show(buttons[11], low == Low::Assets && !wav);
    match low {
        Low::Log => {
            let find = (width - s(200)).clamp(s(60), s(150));
            place(log, x, y, width, inside - s(28));
            place(command, x, r.bottom - gap - s(24), width - find - s(120), s(24));
            place(filter, x + width - find - s(116), r.bottom - gap - s(24), find, s(24));
            place(buttons[5], x + width - s(112), r.bottom - gap - s(24), s(54), s(24));
            place(buttons[6], x + width - s(54), r.bottom - gap - s(24), s(54), s(24));
        }
        Low::Files => {
            place(seek[0], x, y, width - s(96), s(24));
            place(files_list, x, y + s(28), width - s(96), inside - s(28));
            for (i, b) in buttons[7..10].iter().enumerate() {
                place(*b, x + width - s(90), y + i as i32 * s(30), s(90), s(26));
            }
        }
        Low::Pace => {
            let half = (width - gap) * 3 / 5;
            place(picture, x, y, half, inside);
            place(about, x + half + gap, y, width - half - gap, inside);
        }
        Low::Past => {
            let half = (width - gap) * 2 / 5;
            place(past_list, x, y, half, inside);
            place(about, x + half + gap, y, width - half - gap, inside);
        }
        Low::Assets => {
            let side = s(180).min(width / 4);
            let rest = width - side - gap * 2;
            place(seek[1], x, y, side, s(24));
            place(assets_list, x, y + s(28), side, inside - s(28));
            place(picture, x + side + gap, y, rest / 2, inside - s(30));
            place(buttons[if wav { 10 } else { 11 }], x + side + gap, r.bottom - gap - s(26), s(130), s(26));
            place(about, x + side + gap * 2 + rest / 2, y, rest - rest / 2, inside);
        }
    }

    let x = r.right - right;
    place(buttons[3], x, top, s(60), s(24));
    place(buttons[4], x + s(63), top, s(72), s(24));
    for w in [title, props_list, meaning] {
        show(w, !chat);
    }
    show(talk, chat);
    for w in [&buttons[..5], &[status, search, buttons[12], buttons[13]]].concat() {
        show(w, true);
    }
    if chat {
        place(talk, x, top + s(28), right - gap, high - s(28));
    } else {
        place(title, x + s(6), top + s(32), right - s(10), s(20));
        place(props_list, x, top + s(56), right - gap, high - s(56) - s(44));
        place(meaning, x + s(6), r.bottom - s(42), right - s(10), s(38));
    }
    let name = s(110).min(right / 2);
    for (list, column, width) in [
        (list, 0, left - gap - s(20)), (props_list, 0, name), (props_list, 1, right - gap - name - s(20)), (files_list, 0, width - s(120)),
        (assets_list, 0, s(180).min(width / 4) - s(20)), (past_list, 0, (width - gap) * 2 / 5 - s(20)),
    ] {
        unsafe { SendMessageW(list, LVM_SETCOLUMNWIDTH, column, width as isize) };
    }
    repaint_buttons();
}

// A thing on its way over the list: another thing becomes its parent, and the heading of the things takes it from one.
fn carry(w: HWND, m: u32, mut at: POINT, key: &str, shared: &Shared) {
    unsafe {
        let Some(list) = with(|u| u.docks.list) else { return };
        MapWindowPoints(w, list, &mut at, 1);
        let mut under: LVHITTESTINFO = zeroed();
        under.pt = at;
        let line = usize::try_from(SendMessageW(list, LVM_HITTEST, 0, &mut under as *mut _ as isize)).ok();
        let Some((parent, line, old)) = with(|u| {
            let rows = &u.docks.rows;
            let heading = rows.iter().rposition(|r| r.key.is_empty());
            let goal = line.filter(|i| rows.get(*i).is_some_and(|r| is_thing(&r.key) && r.key != key) || line == heading);
            (goal.map(|i| rows[i].key.clone()), goal, std::mem::replace(&mut u.docks.over, goal))
        }) else { return };
        if m == WM_LBUTTONUP {
            with(|u| (u.docks.carried, u.docks.over) = (None, None));
            ReleaseCapture();
            if let Some(parent) = parent {
                shared.send(Input::Edit(Edit::Parent(key.into(), parent)));
            }
        } else {
            SetCursor(LoadCursorW(null_mut(), if line.is_some() { IDC_HAND } else { IDC_NO }));
        }
        if m == WM_LBUTTONUP || old != line {
            InvalidateRect(list, null(), 0);
        }
    }
}

// The mouse on the gaps between the docks. True if the message was about one.
pub fn pull(w: HWND, m: u32, b: LPARAM) -> bool {
    unsafe {
        let mut at = POINT { x: b as i16 as i32, y: (b >> 16) as i16 as i32 };
        if m == WM_SETCURSOR {
            GetCursorPos(&mut at);
            ScreenToClient(w, &mut at);
        }
        if scrub(m, at.x) {
            return true;
        }
        // An asset on its way from a list to the picture.
        if let Some((Some(key), view, shared)) = with(|u| (u.docks.carried.clone(), u.view, u.shared.clone())) {
            if is_thing(&key) {
                carry(w, m, at, &key, &shared);
                return true;
            }
            let mut v: RECT = zeroed();
            GetClientRect(view, &mut v);
            MapWindowPoints(w, view, &mut at, 1);
            let over = at.x >= 0 && at.y >= 0 && at.x < v.right && at.y < v.bottom;
            if m == WM_LBUTTONUP {
                with(|u| u.docks.carried = None);
                ReleaseCapture();
                if over {
                    shared.send(Input::Edit(Edit::Drop(key, at.x as f64 / v.right as f64, at.y as f64 / v.bottom as f64)));
                    SetFocus(view);
                }
            } else {
                SetCursor(LoadCursorW(null_mut(), if over { IDC_CROSS } else { IDC_NO }));
            }
            return true;
        }
        let mut r: RECT = zeroed();
        GetClientRect(w, &mut r);
        let mut v: RECT = zeroed();
        let Some((view, dpi, pulled, chat, shipping)) = with(|u| (u.view, u.dpi, u.docks.pulled, u.docks.chat, u.shipping)) else { return false };
        GetClientRect(view, &mut v);
        MapWindowPoints(view, w, &mut v as *mut _ as *mut POINT, 2);
        let near = |a: i32, b: i32| (a - b).abs() <= 6 * dpi / 96;
        let edge = pulled.or(if shipping || at.y < v.top {
            None
        } else if near(at.x, v.left) {
            Some(Edge::Left)
        } else if near(at.x, v.right) {
            Some(Edge::Right)
        } else if near(at.y, v.bottom) {
            Some(Edge::Low)
        } else {
            None
        });
        let Some(edge) = edge else { return false };
        match m {
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(null_mut(), if edge == Edge::Low { IDC_SIZENS } else { IDC_SIZEWE }));
            }
            WM_LBUTTONDOWN => {
                with(|u| u.docks.pulled = Some(edge));
                SetCapture(w);
            }
            WM_MOUSEMOVE if pulled.is_some() => {
                let plain = |n: i32| (n * 96 / dpi).max(60);
                with(|u| match edge {
                    Edge::Left => u.docks.sizes[0] = plain(at.x),
                    Edge::Right => u.docks.sizes[if chat { 3 } else { 1 }] = plain(r.right - at.x),
                    Edge::Low => u.docks.sizes[2] = plain(r.bottom - at.y),
                });
                arrange_main();
            }
            WM_LBUTTONUP if pulled.is_some() => {
                ReleaseCapture();
                let saved = with(|u| {
                    u.docks.pulled = None;
                    (u.chat.clone(), u.docks.sizes.map(|n| n.to_string()).join(" "))
                });
                if let Some((Some(chat), sizes)) = saved {
                    let _ = chat.settings.write("layout.txt", &sizes);
                }
            }
            _ => return false,
        }
        true
    }
}
