//! The window: messages, mouse, keyboard and dialogs. Nothing runs while the app is idle.

mod gfx;
mod state;
mod view;

use crate::engine::{self, Event};
use crate::formats::{FORMATS, Fmt, detect};
use crate::settings::Settings;
use gfx::{Gfx, Rect};
use state::{Hit, MenuKind, State, Status};
use std::cell::RefCell;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmDefWindowProc;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

const SIZE: (f32, f32) = (720.0, 440.0);
const MIN_SIZE: (f32, f32) = (520.0, 320.0);
const CARET_TIMER: usize = 1;
/// Sent by the worker thread. `lparam` owns a boxed `Event`.
const WM_FILE_DONE: u32 = WM_APP + 1;
/// Sent by the worker thread. `wparam` is the progress in 1/1000.
const WM_PROGRESS: u32 = WM_APP + 2;
const WM_BATCH_DONE: u32 = WM_APP + 3;

struct Ui {
    main: HWND,
    popup: HWND,
    gfx: Gfx,
    state: State,
    /// Clickable areas of the main window and the menu, from the last paint.
    areas: [Vec<(Rect, Hit)>; 2],
    hover: [Hit; 2],
}

/// Work that opens a dialog or sends messages. It runs after the state is free again.
enum Later {
    PickFiles(Option<Fmt>),
    PickFolder,
    Reveal(PathBuf),
    Close,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

/// Runs `f` with the state. Returns `None` for messages that Windows sends while the state is in use.
fn with<T>(f: impl FnOnce(&mut Ui) -> T) -> Option<T> {
    UI.with(|ui| ui.try_borrow_mut().ok().and_then(|mut ui| ui.as_mut().map(f)))
}

pub fn run(files: Vec<PathBuf>) -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let arrow = LoadCursorW(None, IDC_ARROW)?;
        // Resource 1 is the app icon.
        let icon = LoadIconW(Some(instance), PCWSTR(1 as _)).unwrap_or_default();
        for (name, proc) in [(w!("LocalConvert"), main_proc as _), (w!("LocalConvertMenu"), popup_proc as _)] {
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance,
                hCursor: arrow,
                hIcon: icon,
                lpszClassName: name,
                ..Default::default()
            };
            RegisterClassW(&class);
        }
        let main = CreateWindowExW(
            WS_EX_APPWINDOW,
            w!("LocalConvert"),
            w!("Local Convert"),
            // Without WS_SYSMENU, Windows draws no buttons of its own behind the glass.
            WS_OVERLAPPED | WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            100,
            100,
            None,
            None,
            Some(instance),
            None,
        )?;
        let popup = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("LocalConvertMenu"),
            w!(""),
            WS_POPUP,
            0,
            0,
            100,
            100,
            Some(main),
            None,
            Some(instance),
            None,
        )?;
        gfx::blur_behind(main, false);
        gfx::blur_behind(popup, true);
        DragAcceptFiles(main, true);
        // Lets files drop from Explorer also when this app runs as administrator.
        for m in [WM_DROPFILES, WM_COPYDATA, 0x0049] {
            let _ = ChangeWindowMessageFilterEx(main, m, MSGFLT_ALLOW, None);
        }

        let mut state = State::new(Settings::load());
        state.blurred = gfx::transparency_on();
        let open_menu = !files.is_empty() && state.set_files(files);
        let ui = Ui { main, popup, gfx: Gfx::new()?, state, areas: Default::default(), hover: Default::default() };
        UI.with(|u| *u.borrow_mut() = Some(ui));
        place_in_center(main);
        let _ = ShowWindow(main, SW_SHOW);
        if open_menu {
            with(|ui| ui.show_menu(MenuKind::Target));
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // Dropped here, so that Direct2D closes before COM does.
        UI.with(|u| *u.borrow_mut() = None);
    }
    Ok(())
}

fn scale(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd).max(96) as f32 / 96.0 }
}

unsafe fn work_area(hwnd: HWND) -> RECT {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info);
    }
    info.rcWork
}

unsafe fn place_in_center(hwnd: HWND) {
    unsafe {
        let (area, k) = (work_area(hwnd), scale(hwnd));
        let (w, h) = ((SIZE.0 * k) as i32, (SIZE.1 * k) as i32);
        let x = (area.left + area.right - w) / 2;
        // Sits a little higher on small screens, so that the menu fits under the select boxes.
        let room = ((SIZE.1 / 2.0 + view::MENU_SIZE.1 + 36.0) * k) as i32;
        let y = ((area.top + area.bottom - h) / 2).min(area.bottom - room).max(area.top);
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_FRAMECHANGED);
    }
}

fn redraw(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn ctrl_down() -> bool {
    unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 }
}

impl Ui {
    fn redraw(&self) {
        redraw(self.main);
        redraw(self.popup);
    }

    fn paint_main(&mut self) {
        let mut hits = view::Hits::new(self.hover[0]);
        let state = &mut self.state;
        let _ = self.gfx.paint(self.main, scale(self.main), |c| view::main_window(c, state, &mut hits));
        self.areas[0] = hits.areas;
    }

    fn paint_popup(&mut self) {
        let mut hits = view::Hits::new(self.hover[1]);
        let state = &self.state;
        let _ = self.gfx.paint(self.popup, scale(self.popup), |c| match &state.menu {
            Some(m) if m.kind == MenuKind::Settings => view::settings_menu(c, state, &mut hits),
            Some(m) => view::format_menu(c, state, m, &mut hits),
            None => {}
        });
        self.areas[1] = hits.areas;
    }

    /// Finds what is under the mouse. Later areas are on top of earlier ones.
    fn hit(&self, window: usize, lparam: LPARAM) -> Hit {
        let k = scale(self.main);
        let (x, y) = (lparam.0 as i16 as f32 / k, (lparam.0 >> 16) as i16 as f32 / k);
        self.areas[window].iter().rev().find(|(r, _)| r.contains(x, y)).map_or(Hit::None, |(_, h)| *h)
    }

    fn mouse_move(&mut self, window: usize, hwnd: HWND, hit: Hit) {
        if self.hover[window] == hit {
            return;
        }
        self.hover[window] = hit;
        if let Hit::Row(i) | Hit::Star(i) = hit {
            self.state.edit_menu(|m| m.selected = i);
        }
        redraw(hwnd);
        unsafe {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                ..Default::default()
            };
            let _ = TrackMouseEvent(&mut track);
        }
    }

    fn show_menu(&mut self, kind: MenuKind) {
        if self.state.running.is_some() && kind != MenuKind::Settings {
            return;
        }
        self.state.open_menu(kind);
        self.hover[1] = Hit::None;
        // The select boxes move when their text changes, so find their current place first.
        redraw(self.main);
        self.paint_main();
        let (w, h) = if kind == MenuKind::Settings { view::SETTINGS_SIZE } else { view::MENU_SIZE };
        unsafe {
            let k = scale(self.main);
            let (w, h) = ((w * k) as i32, (h * k) as i32);
            let mut client = RECT::default();
            let _ = GetClientRect(self.main, &mut client);
            let anchor = match kind {
                MenuKind::Source => self.state.anchors.0,
                MenuKind::Target => self.state.anchors.1,
                MenuKind::Settings => {
                    let right = client.right as f32 / k;
                    gfx::rect(right - view::SETTINGS_SIZE.0 - 8.0, 6.0, 0.0, 28.0)
                }
            };
            let gap = (6.0 * k) as i32;
            let mut top = POINT { x: (anchor.x * k) as i32, y: (anchor.y * k) as i32 };
            let _ = ClientToScreen(self.main, &mut top);
            let area = work_area(self.main);
            let below = top.y + (anchor.h * k) as i32 + gap;
            let above = top.y - h - gap;
            let y = if below + h <= area.bottom || above < area.top { below.min(area.bottom - h) } else { above };
            let x = top.x.clamp(area.left, (area.right - w).max(area.left));
            let _ = SetWindowPos(self.popup, Some(HWND_TOP), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            SetTimer(Some(self.main), CARET_TIMER, GetCaretBlinkTime().clamp(200, 2000), None);
        }
        self.redraw();
    }

    fn hide_menu(&mut self) {
        if self.state.menu.take().is_some() {
            unsafe {
                let _ = ShowWindow(self.popup, SW_HIDE);
                let _ = KillTimer(Some(self.main), CARET_TIMER);
            }
            self.redraw();
        }
    }

    fn set_files(&mut self, files: Vec<PathBuf>) {
        if self.state.running.is_some() {
            return;
        }
        self.hide_menu();
        // The obvious next step is to pick the target, so open that menu.
        if self.state.set_files(files) && self.state.target.is_none() {
            self.show_menu(MenuKind::Target);
        }
        self.redraw();
    }

    fn choose(&mut self, row: usize) -> Option<Later> {
        let menu = self.state.menu.as_ref()?;
        let kind = menu.kind;
        let fmt = *self.state.rows(menu).get(row)?;
        self.hide_menu();
        if kind == MenuKind::Source {
            return Some(Later::PickFiles(Some(fmt)));
        }
        self.state.target = Some(fmt);
        if !matches!(self.state.status, Status::Working { .. }) {
            self.state.status = Status::Idle;
        }
        self.redraw();
        None
    }

    fn click(&mut self, window: usize, hit: Hit) -> Option<Later> {
        let open = self.state.menu.as_ref().map(|m| m.kind);
        if window == 0 {
            self.hide_menu();
        }
        match hit {
            Hit::None => {}
            Hit::Close => return Some(Later::Close),
            Hit::Minimize => unsafe {
                let _ = PostMessageW(Some(self.main), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
            },
            // A click on an open menu's button closes it.
            Hit::Settings if open != Some(MenuKind::Settings) => self.show_menu(MenuKind::Settings),
            Hit::Source if open != Some(MenuKind::Source) => self.show_menu(MenuKind::Source),
            Hit::Target if open != Some(MenuKind::Target) => self.show_menu(MenuKind::Target),
            Hit::Settings | Hit::Source | Hit::Target => {}
            Hit::AddFiles if self.state.running.is_none() => return Some(Later::PickFiles(None)),
            Hit::AddFiles => {}
            Hit::ClearFiles => {
                self.state.set_files(vec![]);
            }
            Hit::Start => self.start(),
            Hit::Stop => self.stop(),
            Hit::Folder => self.show_menu(MenuKind::Settings),
            Hit::Reveal => return self.state.results.last().cloned().map(Later::Reveal),
            Hit::Tab(i) => self.state.edit_menu(|m| {
                m.tab = i;
                m.query.clear();
                m.selected = 0;
                m.scroll = 0.0;
            }),
            Hit::Row(i) => return self.choose(i),
            Hit::Star(i) => {
                let fmt = self.state.menu.as_ref().and_then(|m| self.state.rows(m).get(i).copied());
                if let Some(fmt) = fmt {
                    self.state.toggle_favorite(fmt);
                    self.save_settings();
                }
            }
            Hit::Lossless(on) => {
                self.state.settings.lossless_only = on;
                self.save_settings();
            }
            Hit::SaveBeside => {
                self.state.settings.out_dir = None;
                self.save_settings();
            }
            Hit::SaveFolder => return Some(Later::PickFolder),
            Hit::Quiet(on) => {
                self.state.settings.quiet = on;
                self.save_settings();
            }
            Hit::Strip(on) => {
                self.state.settings.strip_metadata = on;
                self.save_settings();
            }
        }
        self.redraw();
        None
    }

    fn save_settings(&mut self) {
        self.state.settings.save();
        self.state.edit_menu(|_| {});
    }

    fn key(&mut self, key: VIRTUAL_KEY) -> Option<Later> {
        let ctrl = ctrl_down();
        let format_menu = self.state.menu.as_ref().is_some_and(|m| m.kind != MenuKind::Settings);
        match key {
            VK_ESCAPE if self.state.menu.is_some() => self.hide_menu(),
            VK_ESCAPE => self.stop(),
            VK_O if ctrl && self.state.running.is_none() => {
                self.hide_menu();
                return Some(Later::PickFiles(None));
            }
            VK_K if ctrl => self.show_menu(MenuKind::Target),
            VK_OEM_COMMA if ctrl => self.show_menu(MenuKind::Settings),
            VK_RETURN if format_menu => {
                let row = self.state.menu.as_ref().map_or(0, |m| m.selected);
                return self.choose(row);
            }
            VK_RETURN if self.state.menu.is_none() => self.start(),
            _ if format_menu => return self.menu_key(key, ctrl),
            _ => {}
        }
        None
    }

    fn menu_key(&mut self, key: VIRTUAL_KEY, ctrl: bool) -> Option<Later> {
        match key {
            VK_DOWN => self.state.edit_menu(|m| m.selected += 1),
            VK_UP => self.state.edit_menu(|m| m.selected = m.selected.saturating_sub(1)),
            VK_TAB => {
                let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
                let menu = self.state.menu.as_ref()?;
                let count = 1 + crate::formats::Cat::ALL.len();
                let step = if back { count - 1 } else { 1 };
                let next = (1..=count)
                    .map(|n| (menu.tab + n * step) % count)
                    .find(|t| !self.state.rows_of(menu, *t).is_empty())?;
                return self.click(1, Hit::Tab(next));
            }
            VIRTUAL_KEY(n @ 0x31..=0x39) if ctrl => return self.choose(n as usize - 0x31),
            _ => return None,
        }
        self.state.keep_visible();
        redraw(self.popup);
        None
    }

    fn type_char(&mut self, c: char) {
        if self.state.menu.as_ref().is_none_or(|m| m.kind == MenuKind::Settings) || (c.is_control() && c != '\u{8}') {
            return;
        }
        self.state.edit_menu(|m| {
            if c == '\u{8}' {
                m.query.pop();
            } else if m.query.chars().count() < 24 {
                m.query.push(c);
            }
            m.selected = 0;
            m.scroll = 0.0;
        });
        self.state.caret = true;
        redraw(self.popup);
    }

    fn start(&mut self) {
        let Some(to) = self.state.target.filter(|_| self.state.can_start()) else { return };
        // Files of a mixed selection that already have the target format need no work.
        let files: Vec<PathBuf> = self.state.files.iter().filter(|f| detect(f) != Some(to)).cloned().collect();
        let settings = self.state.settings.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.state.running = Some(cancel.clone());
        self.state.results.clear();
        self.state.failures.clear();
        self.state.notes.clear();
        self.state.status = Status::Working { done: 0, total: files.len(), progress: 0.0 };
        let window = self.main.0 as usize;
        std::thread::spawn(move || {
            let post = |m: u32, w: usize, l: isize| unsafe {
                PostMessageW(Some(HWND(window as _)), m, WPARAM(w), LPARAM(l)).is_ok()
            };
            let shown = AtomicU32::new(0);
            engine::run_batch(&files, to, &settings, &cancel, &|event| match event {
                Event::Progress(p) => {
                    let p = (p * 200.0) as u32;
                    if shown.swap(p, Ordering::Relaxed) != p {
                        post(WM_PROGRESS, p as usize * 5, 0);
                    }
                }
                done => {
                    let raw = Box::into_raw(Box::new(done));
                    if !post(WM_FILE_DONE, 0, raw as isize) {
                        drop(unsafe { Box::from_raw(raw) });
                    }
                }
            });
            post(WM_BATCH_DONE, 0, 0);
        });
        self.redraw();
    }

    fn stop(&mut self) {
        if let Some(cancel) = &self.state.running {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    fn file_done(&mut self, event: Event) {
        let Event::Done(_, result) = event else { return };
        match result {
            Ok(o) => {
                self.state.results.extend(o.files);
                self.state.notes.extend(o.note);
            }
            Err(e) => self.state.failures.push(e),
        }
        if let Status::Working { done, total, .. } = &mut self.state.status {
            *done = (*done + 1).min(*total - 1);
        }
        redraw(self.main);
    }

    fn batch_done(&mut self) {
        let cancelled = self.state.running.as_ref().is_some_and(|c| c.load(Ordering::Relaxed));
        self.state.finish();
        if cancelled && self.state.results.is_empty() {
            self.state.status = Status::Failed(engine::CANCELLED.into());
        }
        unsafe {
            if GetForegroundWindow() != self.main {
                let _ = FlashWindow(self.main, true);
            }
        }
        self.redraw();
    }
}

/// Runs the part of a click or key press that can open a dialog.
fn finish(hwnd: HWND, later: Option<Option<Later>>) {
    match later.flatten() {
        None => {}
        Some(Later::PickFiles(fmt)) => {
            if let Ok(files) = pick(hwnd, fmt, false) {
                with(|ui| ui.set_files(files));
            }
        }
        Some(Later::PickFolder) => {
            if let Ok(mut folder) = pick(hwnd, None, true) {
                with(|ui| {
                    ui.state.settings.out_dir = folder.pop();
                    ui.save_settings();
                    ui.redraw();
                });
            }
        }
        Some(Later::Reveal(path)) => {
            let mut select = std::ffi::OsString::from("/select,\"");
            select.push(path);
            select.push("\"");
            let mut explorer = std::process::Command::new("explorer.exe");
            std::os::windows::process::CommandExt::raw_arg(&mut explorer, select);
            let _ = explorer.spawn();
        }
        Some(Later::Close) => unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        },
    }
}

/// The Windows dialog for choosing files or a folder.
fn pick(hwnd: HWND, fmt: Option<Fmt>, folder: bool) -> Result<Vec<PathBuf>> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT;
        options |= if folder { FOS_PICKFOLDERS } else { FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST };
        dialog.SetOptions(options)?;
        let pattern = |list: &[&str]| HSTRING::from(list.iter().map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";"));
        let all: Vec<&str> = FORMATS.iter().flat_map(|f| f.exts).copied().collect();
        let (name, exts) = match fmt {
            Some(f) => (HSTRING::from(f.name), pattern(f.exts)),
            None => (HSTRING::from("All formats"), pattern(&all)),
        };
        if !folder {
            let filter = COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(exts.as_ptr()) };
            dialog.SetFileTypes(&[filter])?;
        }
        dialog.Show(Some(hwnd))?;
        let items = dialog.GetResults()?;
        let mut paths = vec![];
        for i in 0..items.GetCount()? {
            let name = items.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            paths.push(PathBuf::from(name.to_hstring().to_os_string()));
            CoTaskMemFree(Some(name.0.cast()));
        }
        Ok(paths)
    }
}

unsafe fn dropped_files(drop: HDROP) -> Vec<PathBuf> {
    unsafe {
        let mut paths = vec![];
        for i in 0..DragQueryFileW(drop, u32::MAX, None) {
            let mut name = vec![0; DragQueryFileW(drop, i, None) as usize + 1];
            DragQueryFileW(drop, i, Some(&mut name));
            name.pop();
            let path = PathBuf::from(std::ffi::OsString::from_wide(&name));
            if path.is_dir() {
                // A folder stands for the files directly inside it.
                let inside = std::fs::read_dir(&path).into_iter().flatten().flatten().map(|e| e.path());
                paths.extend(inside.filter(|p| p.is_file() && detect(p).is_some()));
            } else {
                paths.push(path);
            }
        }
        DragFinish(drop);
        paths
    }
}

/// Decides which part of the borderless window moves it or resizes it.
unsafe fn frame_hit(hwnd: HWND, lparam: LPARAM) -> LRESULT {
    unsafe {
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        let edge = (6.0 * scale(hwnd)) as i32;
        let (left, right) = (x < r.left + edge, x >= r.right - edge);
        let (top, bottom) = (y < r.top + edge, y >= r.bottom - edge);
        let code = match (left, right, top, bottom) {
            (true, _, true, _) => HTTOPLEFT,
            (_, true, true, _) => HTTOPRIGHT,
            (true, _, _, true) => HTBOTTOMLEFT,
            (_, true, _, true) => HTBOTTOMRIGHT,
            (true, ..) => HTLEFT,
            (_, true, ..) => HTRIGHT,
            (_, _, true, _) => HTTOP,
            (_, _, _, true) => HTBOTTOM,
            _ => {
                let mut p = POINT { x, y };
                let _ = ScreenToClient(hwnd, &mut p);
                let client = LPARAM(((p.y as isize) << 16) | (p.x as isize & 0xFFFF));
                let free = with(|ui| ui.hit(0, client) == Hit::None).unwrap_or(false);
                let in_title = (p.y as f32) < view::TITLE_HEIGHT * scale(hwnd);
                if free && in_title { HTCAPTION } else { HTCLIENT }
            }
        };
        LRESULT(code as isize)
    }
}

extern "system" fn main_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let mut dwm = LRESULT(0);
        if msg == WM_NCHITTEST && DwmDefWindowProc(hwnd, msg, wparam, lparam, &mut dwm).as_bool() {
            return dwm;
        }
        match msg {
            // The client area covers the whole window, so Windows draws no title bar.
            WM_NCCALCSIZE if wparam.0 != 0 => return LRESULT(0),
            WM_NCHITTEST => return frame_hit(hwnd, lparam),
            WM_PAINT => {
                if with(Ui::paint_main).is_some() {
                    return LRESULT(0);
                }
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => redraw(hwnd),
            WM_MOVE | WM_ENTERSIZEMOVE => {
                with(Ui::hide_menu);
            }
            WM_GETMINMAXINFO => {
                let info = &mut *(lparam.0 as *mut MINMAXINFO);
                let k = scale(hwnd);
                info.ptMinTrackSize = POINT { x: (MIN_SIZE.0 * k) as i32, y: (MIN_SIZE.1 * k) as i32 };
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                let r = &*(lparam.0 as *const RECT);
                let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
                return LRESULT(0);
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED => {
                with(|ui| {
                    ui.state.blurred = gfx::transparency_on();
                    ui.redraw();
                });
            }
            WM_ACTIVATE if wparam.0 & 0xFFFF == WA_INACTIVE as usize => {
                with(Ui::hide_menu);
            }
            WM_MOUSEMOVE => {
                with(|ui| ui.mouse_move(0, hwnd, ui.hit(0, lparam)));
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                with(|ui| ui.mouse_move(0, hwnd, Hit::None));
                return LRESULT(0);
            }
            WM_NCLBUTTONDOWN => {
                with(Ui::hide_menu);
            }
            WM_LBUTTONDOWN => {
                finish(hwnd, with(|ui| ui.click(0, ui.hit(0, lparam))));
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let delta = (wparam.0 >> 16) as i16 as f32 / 120.0;
                with(|ui| {
                    ui.state.edit_menu(|m| m.scroll -= delta * view::ROW * 2.0);
                    redraw(ui.popup);
                });
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                finish(hwnd, with(|ui| ui.key(VIRTUAL_KEY(wparam.0 as u16))));
                return LRESULT(0);
            }
            WM_CHAR => {
                if let Some(c) = char::from_u32(wparam.0 as u32) {
                    with(|ui| ui.type_char(c));
                }
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == CARET_TIMER => {
                with(|ui| {
                    ui.state.caret = !ui.state.caret;
                    redraw(ui.popup);
                });
                return LRESULT(0);
            }
            WM_DROPFILES => {
                let files = dropped_files(HDROP(wparam.0 as _));
                let _ = SetForegroundWindow(hwnd);
                with(|ui| ui.set_files(files));
                return LRESULT(0);
            }
            WM_PROGRESS => {
                with(|ui| {
                    if let Status::Working { progress, .. } = &mut ui.state.status {
                        *progress = progress.max(wparam.0 as f32 / 1000.0);
                    }
                    redraw(hwnd);
                });
                return LRESULT(0);
            }
            WM_FILE_DONE => {
                let event = *Box::from_raw(lparam.0 as *mut Event);
                with(|ui| ui.file_done(event));
                return LRESULT(0);
            }
            WM_BATCH_DONE => {
                with(Ui::batch_done);
                return LRESULT(0);
            }
            WM_CLOSE => {
                let running = with(|ui| {
                    ui.hide_menu();
                    ui.stop();
                    ui.state.running.is_some()
                });
                let _ = ShowWindow(hwnd, SW_HIDE);
                if running == Some(true) {
                    // The worker deletes its unfinished files first. Then this message comes again.
                    std::thread::sleep(std::time::Duration::from_millis(30));
                    let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                    return LRESULT(0);
                }
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

extern "system" fn popup_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let owner = || GetWindow(hwnd, GW_OWNER).unwrap_or_default();
        match msg {
            WM_PAINT => {
                if with(Ui::paint_popup).is_some() {
                    return LRESULT(0);
                }
            }
            WM_ERASEBKGND => return LRESULT(1),
            // The main window keeps the keyboard.
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_MOUSEMOVE => {
                with(|ui| ui.mouse_move(1, hwnd, ui.hit(1, lparam)));
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                with(|ui| ui.mouse_move(1, hwnd, Hit::None));
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                finish(owner(), with(|ui| ui.click(1, ui.hit(1, lparam))));
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => return SendMessageW(owner(), msg, Some(wparam), Some(lparam)),
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}
