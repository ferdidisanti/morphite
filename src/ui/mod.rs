//! The window: messages, mouse, keyboard and dialogs. Nothing runs while the app is idle.

mod art;
mod cards;
mod compare;
mod editor;
mod film;
mod gallery;
mod home;
mod gfx;
mod loader;
mod merge;
mod panel;
mod photo;
mod presets;
mod side;
mod state;
mod studio;
mod tape;
mod view;

use crate::engine::draft::{Ask, At, Drafts, Drawn, Look as Drawing};
use crate::engine::options::{Control, Options};
use crate::engine::media::{After, What};
use crate::engine::parts::{self, Part};
use crate::engine::player::{self, Player};
use crate::engine::preview::{self, Guess, Pixels};
use crate::engine::studio::Stage;
use crate::engine::{self, Event, setup};
use crate::formats::{Cat, FORMATS, Family, Fmt, can_shrink, detect};
use crate::keys::{Action, Combo};
use crate::settings::{AUTO, Flag, Num, Paint, Settings, Tool, save_recent};
use gfx::{Backdrop, Color, Gfx, Look, Rect, Theme};
use loader::{Got, Loader, Shot, Want};
use photo::PhotoDo;
use presets::PresetDo;
use state::{MERGE_FLAGS, MERGE_NUMS, MERGE_PAINTS, TileDrag};
use state::{
    Find,
    Choice, Confirm, Draft, Drag, Edit, Leaf, Expected, Hit, Knob, Last, MAX_LENS, Mark, MenuKind, Phase, Setup, State, Status, Task, parse_number, quality_at,
};
use crate::engine::ink::Kind;
use editor::{Dial, Do, InkTool, Way, Move, Press};
use std::cell::RefCell;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmDefWindowProc;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

const SIZE: (f32, f32) = (1120.0, 680.0);
/// Wide enough for the details panel and the middle.
const MIN_SIZE: (f32, f32) = (660.0, 430.0);
const CARET_TIMER: usize = 1;
/// Waits until the user stops changing options.
const GUESS_TIMER: usize = 2;
/// Shows the name of a button after the mouse rests on it.
const TIP_TIMER: usize = 3;
/// Sent by the worker thread. `lparam` owns a boxed `Event`.
const WM_FILE_DONE: u32 = WM_APP + 1;
/// Sent by the worker thread. `wparam` is the progress in 1/1000.
const WM_PROGRESS: u32 = WM_APP + 2;
const WM_BATCH_DONE: u32 = WM_APP + 3;
/// Sent by the image thread. `wparam` is the number of the request. `lparam` owns a boxed `Option<Backdrop>`.
const WM_BACKDROP: u32 = WM_APP + 4;
/// Sent while a program installs. `wparam` is the part and `lparam` owns a boxed `News`.
const WM_PART: u32 = WM_APP + 5;
/// Sent by the installer and the uninstaller. `lparam` owns a boxed `News`.
const WM_SETUP: u32 = WM_APP + 6;
/// Sent by the loader. `lparam` owns a boxed `(Want, Got)`.
const WM_LOADED: u32 = WM_APP + 7;
/// Sent with the expected size. `wparam` is the number of the request. `lparam` owns a boxed `Option<Guess>`.
const WM_GUESS: u32 = WM_APP + 8;
/// Sent with the result at full size. `wparam` is the number of the request. `lparam` owns a boxed `Option<Guess>`.
const WM_FULL: u32 = WM_APP + 9;
/// Sent with a frame of a video as it will look. `wparam` is the number of the request. `lparam` owns a boxed `Option<Guess>`.
const WM_FRAME: u32 = WM_APP + 10;
/// A thread drew the preview of a merge. `lparam` is a boxed result.
const WM_DRAFT: u32 = WM_APP + 11;
/// Sent by the player. `wparam` is the number of the playback. `lparam` owns a boxed `player::Event`.
const WM_PLAY: u32 = WM_APP + 12;
/// The screen showed the last picture, so the next one can come.
const WM_SHOWN: u32 = WM_APP + 13;
/// The preview of GIF Maker or ASCII Maker has a new picture.
const WM_STAGE: u32 = WM_APP + 14;
/// Sent with a picture for the strip. `wparam` is the number of the request. `lparam` owns a boxed `(usize, Pixels)`.
const WM_SAMPLE: u32 = WM_APP + 15;

/// What a thread that installs or deletes something reports.
enum News {
    Step(&'static str, f32),
    /// Holds what did not work. The rest did.
    Done(Vec<String>),
    Failed(String),
}

/// What the window is for.
pub enum Mode {
    Convert(Vec<PathBuf>),
    Install,
    Uninstall,
}

/// The zoom level in percent. It is here because the window messages need it while the state is in use.
static ZOOM: AtomicU32 = AtomicU32::new(100);

/// Threads that compute an expected size. They delete their samples before the program ends.
static GUESSING: AtomicUsize = AtomicUsize::new(0);

/// What the blur of the windows depends on: effect, menu blur, dark colors, background color.
type Glass = (i32, bool, bool, u32);

struct Ui {
    main: HWND,
    popup: HWND,
    gfx: Gfx,
    state: State,
    /// Clickable areas of the main window and the menu, from the last paint.
    areas: [Vec<(Rect, Hit)>; 2],
    hover: [Hit; 2],
    /// The slider that the mouse holds, and its area.
    drag: Option<(Knob, Rect)>,
    /// The options from before the mouse took a slider.
    old_options: Options,
    /// The last click on the edge of a sidebar, to find a double-click.
    edge_click: Option<std::time::Instant>,
    /// The last click on a slider of a tool with a live preview. A double-click brings its default back.
    slide_click: Option<(Knob, std::time::Instant)>,
    /// Where the mouse took the enlarged picture, and the middle of the view at that time.
    pan: ((f32, f32), (f32, f32), f32),
    /// The estimate that made the last result at full size.
    full_request: (usize, f64),
    /// The estimate and the second of the last frame that was asked for.
    frame_request: (usize, f64),
    loader: Loader,
    drafts: Drafts,
    /// The player with what it plays, and the number of the last one.
    player: Option<(Player, Played)>,
    /// The result of this file could not play, so the file plays alone.
    only_file: Option<PathBuf>,
    play_id: usize,
    /// What the preview of the merge shows or waits for, and its number. Older numbers than `draft_from` are for other files.
    drafted: Option<Wish>,
    draft_id: usize,
    draft_from: usize,
    /// The files and the options of the drawn pages, and the first number that has them.
    leaf_key: Option<(Vec<engine::merge::Item>, Vec<i32>)>,
    leaf_from: usize,
    /// The last wish has its picture.
    drafted_ok: bool,
    /// The number of the last request for an expected size, and how to stop it.
    guess: (usize, Arc<AtomicBool>),
    /// The merge that the expected size belongs to: the files, the options and the format.
    sized: Option<(Vec<engine::merge::Item>, Vec<i32>, Option<Fmt>)>,
    glass: Option<Glass>,
    /// The picture file and the blur that were loaded last.
    picture: Option<(PathBuf, i32)>,
    picture_request: usize,
    rolling: Option<Rolling>,
    started: std::time::Instant,
    /// The size of the files in the running batch.
    before: u64,
    /// The preview of GIF Maker or ASCII Maker, and what it shows.
    stage: Option<Stage>,
    asked: Option<engine::studio::Ask>,
    /// What the strip shows, the number of its request, and how to stop it.
    sampled: Option<Sampled>,
    sampling: (usize, Arc<AtomicBool>),
    /// The first half of a character that Windows sends in two messages.
    half: u32,
}

/// The file, the place in it, and the options that change the strip.
type Sampled = (PathBuf, f64, engine::studio::Order);

/// What plays: the files, the options that change it, then the selected file and the longest side of the picture,
/// and what decides how the result looks.
type Played = (Vec<engine::merge::Item>, Vec<i32>, (usize, u32), String);

/// Everything that changes the preview of the new file: the files, the options, the place, and the size of the picture.
type Wish = (Vec<engine::merge::Item>, Vec<i32>, At, u32);

/// What the mouse wheel moves. The numbers are pixels, or steps of a zoom around a place.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Roll {
    Menu,
    Found,
    Settings,
    Thumbs,
    Options,
    Pages,
    Aside,
    Sidebar,
    Details,
    Files,
    Film,
    FilmZoom(f32),
    Zoom(f32, f32),
    Crop,
}

/// A turn of the wheel on its way: what it moves, how much is left, and the time of the last step.
type Rolling = (Roll, f32, std::time::Instant);

/// The part of the way that a turn of the wheel goes in this time.
fn roll_part(time: std::time::Duration) -> f32 {
    1.0 - (-time.as_secs_f32() / 0.045).exp()
}

/// Work that opens a dialog or sends messages. It runs after the state is free again.
enum Later {
    PickFiles(Option<Fmt>),
    PickFolder(Tool),
    PickInstallFolder,
    /// Starts Morphite with an argument, then closes this window.
    Switch(PathBuf, &'static str),
    PickImage,
    PickPaint(Paint),
    /// A color for the drawings.
    MixInk,
    /// A color for the bars of one clip or for the paper of one page.
    MixOwn,
    OpenFolder(PathBuf),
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

/// Sends news from a thread to the window.
fn tell(window: usize, message: u32, part: usize, news: News) {
    unsafe {
        let raw = Box::into_raw(Box::new(news));
        if PostMessageW(Some(HWND(window as _)), message, WPARAM(part), LPARAM(raw as isize)).is_err() {
            drop(Box::from_raw(raw));
        }
    }
}

pub fn run(mode: Mode) -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let arrow = LoadCursorW(None, IDC_ARROW)?;
        // Resource 1 is the app icon.
        let icon = LoadIconW(Some(instance), PCWSTR(1 as _)).unwrap_or_default();
        for (name, proc) in [(w!("Morphite"), main_proc as _), (w!("MorphiteMenu"), popup_proc as _)] {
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
        let sizes = if matches!(mode, Mode::Convert(_)) { WS_THICKFRAME | WS_MAXIMIZEBOX } else { WINDOW_STYLE(0) };
        let main = CreateWindowExW(
            WS_EX_APPWINDOW,
            w!("Morphite"),
            w!("Morphite"),
            // Without WS_SYSMENU, Windows draws no buttons of its own behind the glass.
            WS_OVERLAPPED | WS_CAPTION | WS_MINIMIZEBOX | sizes,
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
            w!("MorphiteMenu"),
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
        DragAcceptFiles(main, true);
        PACE.set(Some(Pace::start(main)));
        // Lets files drop from Explorer also when this app runs as administrator.
        for m in [WM_DROPFILES, WM_COPYDATA, 0x0049] {
            let _ = ChangeWindowMessageFilterEx(main, m, MSGFLT_ALLOW, None);
        }

        let mut size = SIZE;
        let mut any = false;
        let mut state = State::new(match mode {
            Mode::Convert(_) => Settings::load(),
            _ => Settings::default(),
        });
        state.see_through = gfx::transparency_on();
        state.setup = match mode {
            Mode::Convert(files) => {
                any = !files.is_empty() && state.set_files(files);
                None
            }
            Mode::Install => Some(Setup::install(setup::install_dir())),
            Mode::Uninstall => Some(Setup::uninstall(setup::app_dir())),
        };
        if let Some(setup) = &state.setup {
            size = (view::SETUP_WIDTH, view::setup_height(setup));
        }
        let mut gfx = Gfx::new()?;
        gfx.motion.get_mut().off = !gfx::movement_on();
        let mut ui = Ui {
            main,
            popup,
            gfx,
            state,
            areas: Default::default(),
            hover: Default::default(),
            drag: None,
            old_options: Options::default(),
            edge_click: None,
            slide_click: None,
            pan: Default::default(),
            full_request: (usize::MAX, -1.0),
            frame_request: (usize::MAX, -1.0),
            loader: Loader::default(),
            drafts: Drafts::default(),
            player: None,
            only_file: None,
            play_id: 0,
            drafted: None,
            draft_id: 0,
            draft_from: 0,
            leaf_key: None,
            leaf_from: 0,
            drafted_ok: false,
            guess: Default::default(),
            sized: None,
            glass: None,
            picture: None,
            picture_request: 0,
            rolling: None,
            started: std::time::Instant::now(),
            before: 0,
            stage: None,
            asked: None,
            sampled: None,
            sampling: Default::default(),
            half: 0,
        };
        ui.apply();
        UI.with(|u| *u.borrow_mut() = Some(ui));
        place_in_center(main, size);
        let _ = ShowWindow(main, SW_SHOW);
        if any {
            with(|ui| ui.files_came(true));
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let delete = with(|ui| {
            let done = |s: &Setup| s.uninstall && matches!(s.phase, Phase::Done) && s.on(Choice::Program);
            ui.state.setup.as_ref().is_some_and(done)
        });
        if delete == Some(true) {
            if let Some(file) = setup::delete_program() {
                let text = format!("Windows cannot delete the program while it is open. Delete this file yourself:\n\n{}", file.display());
                MessageBoxW(None, &HSTRING::from(text), w!("Morphite"), MB_OK | MB_ICONINFORMATION);
            }
        }
        // Dropped here, so that Direct2D closes before COM does.
        UI.with(|u| *u.borrow_mut() = None);
        // The PDF part of Windows can keep a program busy for half a minute while it closes. Everything is
        // saved at this point, so the process ends without waiting for it.
        use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        let _ = TerminateProcess(GetCurrentProcess(), 0);
    }
    Ok(())
}

/// Waits for the window of a program that this one started, and gives it the focus. Windows allows that
/// only to the program that has the focus now, so it happens before this window closes.
fn bring_to_front(child: &std::process::Child) {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::System::Threading::WaitForInputIdle;
    unsafe {
        // The first start can take some seconds, because the antivirus reads the new file.
        WaitForInputIdle(HANDLE(child.as_raw_handle()), 10_000);
        let mut window = None;
        while let Ok(next) = FindWindowExW(None, window, w!("Morphite"), None) {
            let mut process = 0;
            GetWindowThreadProcessId(next, Some(&mut process));
            if process == child.id() {
                let _ = SetForegroundWindow(next);
                return;
            }
            window = Some(next);
        }
    }
}

fn scale(hwnd: HWND) -> f32 {
    let zoom = ZOOM.load(Ordering::Relaxed) as f32 / 100.0;
    unsafe { GetDpiForWindow(hwnd).max(96) as f32 / 96.0 * zoom }
}

unsafe fn work_area(hwnd: HWND) -> RECT {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info);
    }
    info.rcWork
}

/// The area that a maximized window fills. A taskbar that hides itself needs a free line to come back.
unsafe fn maximized_area(hwnd: HWND) -> RECT {
    let mut area = unsafe { work_area(hwnd) };
    let mut bar = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
    if unsafe { SHAppBarMessage(ABM_GETSTATE, &mut bar) } as u32 & ABS_AUTOHIDE != 0 {
        area.bottom -= 2;
    }
    area
}

unsafe fn place_in_center(hwnd: HWND, size: (f32, f32)) {
    unsafe {
        let (area, k) = (work_area(hwnd), scale(hwnd));
        let (w, h) = ((size.0 * k) as i32, (size.1 * k) as i32);
        let (w, h) = (w.min(area.right - area.left), h.min(area.bottom - area.top));
        let (x, y) = ((area.left + area.right - w) / 2, (area.top + area.bottom - h) / 2);
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_FRAMECHANGED);
    }
}

/// Gives each picture its own frame of the screen. More changes than one before the next frame wait for it.
struct Pace {
    /// Waits for the screen. It sleeps while nothing changes.
    thread: std::thread::Thread,
    /// When the last picture was drawn, until the screen shows it.
    drawn: Option<std::time::Instant>,
    /// The windows that need another picture after that.
    waiting: Vec<HWND>,
}

thread_local! {
    static PACE: RefCell<Option<Pace>> = const { RefCell::new(None) };
}

impl Pace {
    fn start(window: HWND) -> Pace {
        use windows::Win32::Graphics::Dwm::DwmFlush;
        let window = window.0 as usize;
        let wait = move || {
            loop {
                std::thread::park();
                let start = std::time::Instant::now();
                // It returns at once if Windows shows nothing, for example while the screen is off.
                let ok = unsafe { DwmFlush().is_ok() && (start.elapsed().as_micros() > 300 || DwmFlush().is_ok()) };
                if !ok || start.elapsed().as_micros() < 300 {
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
                if unsafe { PostMessageW(Some(HWND(window as _)), WM_SHOWN, WPARAM(0), LPARAM(0)).is_err() } {
                    return;
                }
            }
        };
        let thread = std::thread::spawn(wait).thread().clone();
        Pace { thread, drawn: None, waiting: vec![] }
    }

    /// Call this after each picture. With `again` the window gets another one in the next frame.
    fn painted(hwnd: HWND, again: bool) {
        PACE.with_borrow_mut(|pace| {
            let Some(pace) = pace else { return };
            pace.waiting.retain(|w| *w != hwnd);
            if again {
                pace.waiting.push(hwnd);
            }
            pace.drawn = Some(std::time::Instant::now());
            pace.thread.unpark();
        });
    }

    fn shown() {
        let waiting = PACE.with_borrow_mut(|pace| {
            let pace = pace.as_mut()?;
            pace.drawn = None;
            Some(std::mem::take(&mut pace.waiting))
        });
        waiting.into_iter().flatten().for_each(gfx::invalidate);
    }
}

/// Asks for a new picture, at most one for each frame of the screen.
fn redraw(hwnd: HWND) {
    let waits = PACE.with_borrow_mut(|pace| {
        // A lost message must not stop the window.
        let busy = |p: &&mut Pace| p.drawn.is_some_and(|d| d.elapsed().as_millis() < 100);
        let Some(pace) = pace.as_mut().filter(busy) else { return false };
        if !pace.waiting.contains(&hwnd) {
            pace.waiting.push(hwnd);
        }
        true
    });
    if !waits {
        gfx::invalidate(hwnd);
    }
}

/// Asks for all pixels of a window again.
fn redraw_all(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// The pressed key with Ctrl, Alt and Shift.
fn combo(key: VIRTUAL_KEY) -> Combo {
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) < 0 };
    Combo::new(down(VK_CONTROL), down(VK_MENU), down(VK_SHIFT), key.0)
}

impl Ui {
    fn redraw(&self) {
        redraw(self.main);
        redraw(self.popup);
    }

    fn theme(&self) -> Theme {
        let set = &self.state.settings;
        let base = Color::rgb(set.paint(Paint::Background));
        let ink = set.paint(Paint::Text);
        Theme {
            base,
            accent: art::tool_color(&self.state, self.state.tool),
            ink: if ink == AUTO { base.contrast() } else { Color::rgb(ink) },
            panel: set.part(Num::PanelOpacity),
            radius: set.num(Num::Radius) as f32,
            borders: set.on(Flag::Borders),
        }
    }

    /// Puts changed settings into effect.
    fn apply(&mut self) {
        let theme = self.theme();
        let set = &self.state.settings;
        ZOOM.store(set.num(Num::Zoom) as u32, Ordering::Relaxed);
        self.gfx.motion.get_mut().off = !(set.on(Flag::Motion) && gfx::movement_on());
        self.gfx.set_look(Look {
            family: set.font.clone(),
            size: set.part(Num::TextSize),
            weight: set.num(Num::Weight),
        });

        let see_through = self.state.see_through;
        let effect = if see_through && set.num(Num::Background) == 2 { 1 + set.num(Num::Backdrop) } else { 0 };
        let menus = see_through && set.on(Flag::BlurMenus);
        let glass = (effect, menus, theme.dark(), set.paint(Paint::Background));
        if self.glass != Some(glass) {
            self.glass = Some(glass);
            gfx::blur_behind(self.main, false, effect, theme.dark(), theme.base);
            gfx::blur_behind(self.popup, true, menus as i32, theme.dark(), theme.base);
            // Windows can give a window new pixels when its transparency changes.
            redraw_all(self.main);
            redraw_all(self.popup);
        }

        let picture = match &set.image {
            Some(path) if set.num(Num::Background) == 1 => Some((path.clone(), set.num(Num::ImageBlur))),
            _ => None,
        };
        // Loading waits until the mouse lets the slider go.
        if self.picture != picture && self.drag.is_none() {
            self.load_picture(picture);
        }
        self.redraw();
    }

    /// Reads the background picture on another thread, so that the window never waits for it.
    fn load_picture(&mut self, picture: Option<(PathBuf, i32)>) {
        self.picture = picture.clone();
        self.picture_request += 1;
        let Some((path, blur)) = picture else {
            self.state.backdrop = None;
            return;
        };
        let (window, request) = (self.main.0 as usize, self.picture_request);
        let area = unsafe { work_area(self.main) };
        let limit = ((area.right - area.left).max(1) as u32, (area.bottom - area.top).max(1) as u32);
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let loaded = engine::backdrop(&path, limit, blur as f32).map(|(w, h, pixels)| Backdrop { w, h, pixels: pixels.into() });
            let raw = Box::into_raw(Box::new(loaded));
            if PostMessageW(Some(HWND(window as _)), WM_BACKDROP, WPARAM(request), LPARAM(raw as isize)).is_err() {
                drop(Box::from_raw(raw));
            }
            CoUninitialize();
        });
    }

    fn picture_loaded(&mut self, request: usize, loaded: Option<Backdrop>) {
        if request == self.picture_request {
            if loaded.is_none() {
                self.state.status = Status::Failed("Cannot read the background image".into());
            }
            self.state.backdrop = loaded;
            redraw(self.main);
        }
    }

    fn paint_main(&mut self) {
        let rolls = self.roll_on(false);
        let theme = self.theme();
        let mut hits = view::Hits::new(self.hover[0]);
        let maximized = unsafe { IsZoomed(self.main).as_bool() };
        let state = &mut self.state;
        state.place_cards();
        let moves = self.gfx.paint(self.main, scale(self.main), theme, |c| {
            // Another tool brings its color in smoothly.
            let to = c.t.accent;
            c.t.accent = Color(c.ease("red", to.0), c.ease("green", to.1), c.ease("blue", to.2), 1.0);
            if state.setup.is_some() {
                view::setup_window(c, state, &mut hits)
            } else {
                view::main_window(c, state, maximized, &mut hits)
            }
        });
        self.areas[0] = hits.areas;
        Pace::painted(self.main, moves || rolls);
        if self.state.setup.is_some() {
            return;
        }
        if std::mem::take(&mut self.state.panel_changed) {
            redraw(self.main);
        }
        let mut wants = std::mem::take(&mut self.state.wants);
        let missing = |p: &&PathBuf| !self.state.facts.contains_key(*p);
        // Facts about images come first, because they are quick and give each file its shape.
        let mut facts: Vec<&PathBuf> = self.state.files.iter().filter(missing).collect();
        facts.sort_by_key(|p| detect(p).is_none_or(|f| f.cat != crate::formats::Cat::Image));
        let quick = facts.iter().take(40).map(|p| Want::Facts((*p).clone()));
        wants.splice(0..0, quick);
        let window = self.main.0 as usize;
        self.full_result();
        self.video_after();
        self.draft_now();
        self.check_player();
        self.studio_now();
        self.loader.want(wants, move |want, got| unsafe {
            let raw = Box::into_raw(Box::new((want, got)));
            if PostMessageW(Some(HWND(window as _)), WM_LOADED, WPARAM(0), LPARAM(raw as isize)).is_err() {
                drop(Box::from_raw(raw));
            }
        });
    }

    fn loaded(&mut self, want: Want, got: Got) {
        self.loader.received(&want);
        let s = &mut self.state;
        match (want, got) {
            (Want::Facts(path), Got::Facts(facts)) if s.files.contains(&path) || s.made.contains(&Some(path.clone())) => {
                s.facts.insert(path, facts);
            }
            (Want::Thumb(path, size), Got::Thumb(picture)) if s.files.contains(&path) => {
                s.thumbs.insert(path, (size, picture));
            }
            (Want::Shot(path, place, false), Got::Shot(shot)) if s.files.get(s.selected) == Some(&path) => {
                s.before = Some((path, place, shot));
            }
            (Want::Shot(path, place, true), Got::Shot(shot)) if s.made.get(s.selected) == Some(&Some(path.clone())) => {
                s.after = Some((path, place, shot));
            }
            // The small preview keeps only small pictures.
            (Want::Full(path, place, after, side), Got::Full(picture)) if s.looks() || side <= loader::LARGE => {
                s.full[after as usize] = Some((path, place, picture, side));
            }
            (Want::Still(path, n, _), Got::Still(picture)) => _ = s.stills.insert((path, n), picture),
            (Want::Tape(path), Got::Tape(all)) if s.files.contains(&path) => _ = s.tapes.insert(path, all),
            (Want::Diff(a, at, b, then), Got::Diff(diff)) => s.eye.diff = Some(((a, at, b, then), diff)),
            (Want::WaveAfter(path), Got::Wave(all)) if s.files.get(1) == Some(&path) => s.wave_after = Some((path, all)),
            (Want::Wave(path), Got::Wave(all)) if s.files.get(s.selected) == Some(&path) => s.wave = Some((path, all)),
            _ => {}
        }
        redraw(self.main);
    }

    /// Tells the preview of GIF Maker and ASCII Maker what to show. The window calls this after each paint.
    fn studio_now(&mut self) {
        // Drawings change the size of a GIF. The mouse or a key ended one before this paint.
        if std::mem::take(&mut self.state.photos.fresh) && self.drag.is_none() {
            self.guess_soon();
        }
        let ask = if self.state.studio() { self.state.studio_ask() } else { None };
        let Some(ask) = ask else {
            if self.stage.take().is_some() {
                self.asked = None;
                self.sampled = None;
                self.sampling.1.store(true, Ordering::Relaxed);
            }
            return;
        };
        let window = self.main.0 as usize;
        let stage = self.stage.get_or_insert_with(|| {
            Stage::new(move || unsafe {
                let _ = PostMessageW(Some(HWND(window as _)), WM_STAGE, WPARAM(0), LPARAM(0));
            })
        });
        if self.asked.as_ref() != Some(&ask) {
            stage.ask(ask.clone());
            self.asked = Some(ask);
        }
        self.samples_now();
    }

    /// Takes the new picture of that preview.
    fn stage_news(&mut self) {
        // A window without a place on the screen needs no pictures.
        if unsafe { IsIconic(self.main) }.as_bool() {
            return;
        }
        let Some(news) = self.stage.as_ref().and_then(Stage::shown) else { return };
        let studio = &mut self.state.studio;
        match news {
            Ok(shown) => (studio.shown, studio.problem) = (Some(shown), None),
            Err(e) => studio.problem = Some(e),
        }
        redraw(self.main);
    }

    /// Draws the samples in the options again if the file, its place or an option changed.
    fn samples_now(&mut self) {
        let s = &self.state;
        // They wait while the mouse holds a slider and while files are made.
        if self.drag.is_some() || s.running.is_some() || s.page.is_some() || s.studio.shown.is_none() || !s.samples_shown() {
            return;
        }
        let Some(path) = s.files.get(s.selected).cloned() else { return };
        let now = (path, s.sample_place(), s.sample_base());
        if self.sampled.as_ref() == Some(&now) {
            return;
        }
        self.sampling.1.store(true, Ordering::Relaxed);
        self.sampling = (self.sampling.0 + 1, Default::default());
        let orders = s.sample_orders();
        self.state.studio.samples.resize_with(orders.len(), || None);
        let (window, id, cancel) = (self.main.0 as usize, self.sampling.0, self.sampling.1.clone());
        let limit = (200.0 * scale(self.main)) as u32;
        let (path, at) = (now.0.clone(), now.1);
        self.sampled = Some(now);
        std::thread::spawn(move || {
            let tell = |i: usize, picture: Pixels| unsafe {
                let raw = Box::into_raw(Box::new((i, picture)));
                if PostMessageW(Some(HWND(window as _)), WM_SAMPLE, WPARAM(id), LPARAM(raw as isize)).is_err() {
                    drop(Box::from_raw(raw));
                }
            };
            let work = || engine::studio::samples(&path, &orders, at, limit, &cancel, &tell);
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
        });
    }

    /// Computes the expected size after a short wait. Earlier requests stop.
    fn guess_soon(&mut self) {
        self.guess.1.store(true, Ordering::Relaxed);
        self.guess.0 += 1;
        self.only_file = None;
        let s = &mut self.state;
        if s.running.is_none() && (s.merge() || s.tool == Tool::Convert) {
            engine::warm_office(&s.files, s.target, &s.settings);
        }
        s.same_sound = false;
        // Compress shows the size in the middle too.
        let ready = s.can_start() && s.setup.is_none() && (s.compress() || s.large || s.settings.on(Flag::Panel));
        // After a conversion the real size is known.
        if !ready || s.last.is_some() {
            s.expected = Expected::Unknown;
            return;
        }
        s.expected = Expected::Working;
        unsafe {
            SetTimer(Some(self.main), GUESS_TIMER, 60, None);
        }
    }

    fn guess_now(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.main), GUESS_TIMER);
        }
        // Holding a slider would start many of these.
        if self.drag.is_some() || self.state.expected != Expected::Working || self.state.running.is_some() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.guess.1 = cancel.clone();
        let (window, request) = (self.main.0 as usize, self.guess.0);
        if self.state.studio() {
            let edits = if self.state.sketches() { self.state.photo_edits() } else { vec![] };
            let (files, order) = (self.state.files.clone(), engine::studio::Order { edits, ..self.state.studio_order() });
            let gif = self.state.gif();
            let Some(own) = self.state.files.get(self.state.selected).cloned() else { return };
            return guess_with(window, WM_GUESS, request, move |_| {
                if !gif {
                    // Each picture has its own changes, so the size is the one of the selected file.
                    let first = engine::studio::size(&own, &order, &cancel)?;
                    return Some(Guess { bytes: if files.len() == 1 { first } else { 0 }, first, exact: true, ..Default::default() });
                }
                // Some files stand for a long list.
                let some = &files[..files.len().min(6)];
                let bytes = some.iter().map(|f| engine::studio::guess(f, &order, &cancel)).sum::<Option<u64>>()?;
                Some(Guess { bytes: bytes * files.len() as u64 / some.len() as u64, ..Default::default() })
            });
        }
        let Some(plan) = self.plan() else { return };
        if self.state.merge() {
            let items = self.state.drawn_items();
            return guess_with(window, WM_GUESS, request, move |_| {
                engine::merge::size(&items, &plan, &cancel).map(|(bytes, exact)| Guess { bytes, exact, ..Default::default() })
            });
        }
        let mut files = self.state.files.clone();
        // The right sidebar shows how the selected file will look.
        let last = files.len() - 1;
        files.swap(0, self.state.selected.min(last));
        make_guess(window, WM_GUESS, request, files, plan, loader::LARGE, cancel, false);
    }

    /// Asks for a new preview of the merge if anything changed. The window calls this after each paint,
    /// so the preview follows a slider while the mouse holds it.
    fn draft_now(&mut self) {
        let s = &self.state;
        if !s.merge() || s.files.is_empty() {
            if self.drafted.take().is_some() {
                self.draft_from = self.draft_id + 1;
                self.leaf_key = None;
                self.drafts.forget();
            }
            return;
        }
        let pages = s.in_pages();
        // The files show pages of the result too, so those come without the panel.
        if s.running.is_some() || !(s.details_shown || s.large || pages) {
            return;
        }
        // The picture of a sound is the same at every place.
        let mut at = if s.sounds() { At::Place(0.0) } else { s.chosen_place.map_or_else(|| At::File(s.first_clip(s.selected)), At::Place) };
        let nums = MERGE_NUMS.iter().map(|n| s.settings.num(*n));
        let options = nums.chain(MERGE_FLAGS.iter().map(|f| s.settings.on(*f) as i32)).chain([s.settings.num(Num::Office)]);
        let options: Vec<i32> = options.chain(MERGE_PAINTS.iter().map(|p| s.settings.paint(*p) as i32)).collect();
        if self.drag.is_none() && s.last.is_none() {
            let key = (s.drawn_items(), options.clone(), s.target);
            if self.sized.as_ref() != Some(&key) {
                self.sized = Some(key);
                self.guess_soon();
            }
        }
        let s = &self.state;
        // More pixels for the zoom of a video.
        let mut limit = if s.large && s.lens.zoom > 1.0 { loader::FULL } else { loader::LARGE };
        let items = s.merge_items();
        let mut again = false;
        if pages {
            limit = loader::LEAF;
            if !self.leaf_key.as_ref().is_some_and(|k| k.0 == items && k.1 == options) {
                self.leaf_key = Some((items.clone(), options.clone()));
                self.leaf_from = self.draft_id + 1;
            }
            let from = self.leaf_from;
            let s = &mut self.state;
            let wants: Vec<u32> = s.leaf_wants.concat();
            if s.leaves.len() > wants.len() + 16 {
                s.leaves.retain(|p, _| wants.contains(p));
            }
            // Only the visible pages keep many pixels, because one of them can use 100 MB.
            let sharp = std::mem::take(&mut s.sharp_wants);
            s.sharp.retain(|p, _| sharp.iter().any(|w| w.0 == *p));
            // The first picture after a change also tells the new sizes. Then the others follow, one at a time.
            let old = |p: &&u32| s.leaves.get(p).is_none_or(|l| l.id < from);
            // First the document, then its sharp pages, then the files and the small pages.
            let mut missing = s.leaf_wants[0].iter().find(old).copied();
            let few = |w: &&(u32, u32)| s.sharp.get(&w.0).is_none_or(|l| l.id < from || l.limit != w.1);
            let few = sharp.iter().find(few).filter(|_| missing.is_none()).copied();
            if missing.is_none() && few.is_none() {
                missing = s.leaf_wants[1].iter().find(old).copied();
            }
            let known = s.draft.is_some() && s.leaves.values().any(|l| l.id >= from);
            match missing {
                None => {
                    let Some((page, side)) = few else { return };
                    (at, limit) = (At::Place(page as f64), side);
                }
                Some(p) if known || s.chosen_place.is_some() => at = At::Place(p as f64),
                Some(_) => at = At::File(s.selected),
            }
            // A page that left the memory comes again.
            again = self.drafted_ok;
        }
        let wish = (items, options, at, limit);
        if self.drafted.as_ref() == Some(&wish) && !again {
            return;
        }
        self.drafted_ok = false;
        let s = &self.state;
        let ask = Ask { items: wish.0.clone(), settings: s.settings.clone(), at, limit };
        self.drafted = Some(wish);
        self.draft_id += 1;
        let window = self.main.0 as usize;
        self.drafts.ask(self.draft_id, ask, move |id, drawn| unsafe {
            let raw = Box::into_raw(Box::new(drawn));
            if PostMessageW(Some(HWND(window as _)), WM_DRAFT, WPARAM(id), LPARAM(raw as isize)).is_err() {
                drop(Box::from_raw(raw));
            }
        });
    }

    fn got_draft(&mut self, id: usize, drawn: engine::Res<Drawn>) {
        // A preview that the work stopped comes again after it.
        if self.drafted.is_none() || id < self.draft_from {
            return;
        }
        self.drafted_ok = id == self.draft_id && drawn.is_ok();
        let s = &mut self.state;
        match drawn {
            Ok(d) => {
                // The files in the order of this picture. An older one can have another order.
                let order = match (&self.leaf_key, id >= self.leaf_from) {
                    (Some(key), true) => key.0.iter().map(|i| i.path.clone()).collect(),
                    _ => vec![],
                };
                let (loud, shot) = match d.look {
                    Drawing::Sound(heard) => {
                        s.ears = heard.ears.into_iter().collect();
                        (heard.loud, None)
                    }
                    Drawing::Picture(p) if d.pages > 0 => {
                        s.leaves.retain(|n, _| *n < d.pages);
                        let list = if d.limit == loader::LEAF { &mut s.leaves } else { &mut s.sharp };
                        let small = if d.limit == loader::LEAF { loader::smaller(&p, loader::TINY) } else { Backdrop { w: 0, h: 0, pixels: vec![].into() } };
                        list.insert(d.place as u32, Leaf { id, limit: d.limit, picture: p, small });
                        (vec![], None)
                    }
                    Drawing::Picture(p) => (vec![], Some(Shot::new(p))),
                };
                let (mut sizes, mut puts) = (d.sizes, d.puts);
                if let Some((w, h)) = shot.as_ref().filter(|_| d.pages == 0).map(|p| (p.large.w as f32, p.large.h as f32)) {
                    // A video is one page, and its points start in the middle.
                    let k = engine::ink::SHORT as f32 / w.min(h).max(1.0);
                    let size = (w * k, h * k);
                    sizes = vec![size];
                    puts = vec![vec![engine::pages::Put { file: 0, page: 0, m: [1.0, 0.0, 0.0, 1.0, size.0 as f64 / 2.0, size.1 as f64 / 2.0], size }]];
                }
                if d.pages == 0 {
                    s.before = Some((PathBuf::new(), d.place, shot));
                }
                s.draft = Some(Draft {
                    place: d.place,
                    pages: d.pages,
                    seconds: d.seconds,
                    starts: d.starts,
                    order,
                    sizes,
                    cells: d.cells,
                    content: d.content,
                    puts,
                    loud,
                    problem: None,
                });
            }
            // Only the newest wish can say what is wrong. The slider keeps its length.
            Err(e) if id == self.draft_id => s.draft.get_or_insert_default().problem = Some(e),
            Err(_) => {}
        }
        redraw(self.main);
    }

    /// Converts the selected file again for the zoom, this time with all pixels of the result.
    fn full_result(&mut self) {
        let s = &self.state;
        let made = s.made.get(s.selected).is_some_and(Option::is_some);
        let place = s.after.as_ref().map_or(0.0, |a| a.1);
        let here = s.full[1].as_ref().is_some_and(|f| f.1 == place);
        if s.studio() || !s.need_full || made || !panel::shrunk(&s.after) || here || self.full_request == (self.guess.0, place) {
            return;
        }
        let (Some(mut plan), Some(file)) = (self.plan(), s.files.get(s.selected).cloned()) else { return };
        // A video has its own frame instead.
        if detect(&file).is_some_and(|f| f.family == Family::Video) {
            return;
        }
        let page = detect(&file).is_some_and(|f| f.family == Family::Pdf);
        if page {
            plan.options.range = Some((place + 1.0, place + 1.0));
        }
        self.full_request = (self.guess.0, place);
        let window = self.main.0 as usize;
        make_guess(window, WM_FULL, self.guess.0, vec![file], plan, loader::FULL, self.guess.1.clone(), page);
    }

    /// Converts a second of the selected video, or a page of the selected PDF, at the place of the preview, so that before and after can be compared.
    fn video_after(&mut self) {
        let s = &self.state;
        let Some(file) = s.files.get(s.selected).cloned() else { return };
        let video = |f: Option<Fmt>| f.is_some_and(|f| f.family == Family::Video);
        let ready = matches!(s.expected, Expected::About(_)) && s.last.is_none() && s.running.is_none() && self.drag.is_none();
        let page = detect(&file).is_some_and(|f| f.family == Family::Pdf);
        if !ready || !(page || video(detect(&file))) || !s.can_compare() || s.playing.is_some() {
            return;
        }
        let place = s.place();
        if s.after.as_ref().is_some_and(|a| a.1 == place) || self.frame_request == (self.guess.0, place) {
            return;
        }
        let Some(mut plan) = self.plan() else { return };
        if page {
            plan.options.range = Some((place + 1.0, place + 1.0));
            self.frame_request = (self.guess.0, place);
            let window = self.main.0 as usize;
            return make_guess(window, WM_FRAME, self.guess.0, vec![file], plan, loader::LARGE, self.guess.1.clone(), true);
        }
        let length = s.current_facts().map_or(0.0, |f| f.seconds);
        let clip = (length - place).min(1.0);
        if clip < 0.2 {
            return;
        }
        let o = &mut plan.options;
        // A size limit is for the whole video, so the second gets its share.
        if o.limit_bytes() > 0 {
            let kb = (o.limit_bytes() as f64 / 1000.0 * clip / length).round() as u32;
            (o.goal, o.limit) = (kb.max(1), 0);
        }
        o.range = Some((place, place + clip));
        self.frame_request = (self.guess.0, place);
        let window = self.main.0 as usize;
        make_guess(window, WM_FRAME, self.guess.0, vec![file], plan, loader::LARGE, self.guess.1.clone(), true);
    }

    fn got_frame(&mut self, request: usize, guess: Option<Guess>) {
        let s = &mut self.state;
        if request != self.guess.0 || s.last.is_some() {
            return;
        }
        s.after = Some((PathBuf::new(), self.frame_request.1, guess.and_then(|g| g.after).map(Shot::new)));
        redraw(self.main);
    }

    fn got_full_result(&mut self, request: usize, guess: Option<Guess>) {
        if request == self.guess.0 && self.state.large {
            self.state.full[1] = Some((PathBuf::new(), self.full_request.1, guess.and_then(|g| g.after), loader::FULL));
            redraw(self.main);
        }
    }

    /// What the preview would play now.
    fn played(&self) -> Option<Played> {
        let s = &self.state;
        if s.play_length() <= 0.0 || s.running.is_some() || !(s.details_shown || s.looks()) {
            return None;
        }
        let limit = if s.looks() { 1280 } else { 640 };
        if s.merge() {
            let nums = MERGE_NUMS.iter().map(|n| s.settings.num(*n));
            // The quality does not show in the preview.
            let nums = nums.zip(MERGE_NUMS).filter(|n| n.1 != Num::MergeQuality).map(|n| n.0);
            let options = nums.chain(MERGE_FLAGS.iter().map(|f| s.settings.on(*f) as i32));
            let options = options.chain(MERGE_PAINTS.iter().map(|p| s.settings.paint(*p) as i32)).collect();
            return Some((s.merge_items(), options, (s.selected, limit), String::new()));
        }
        let item = engine::merge::Item { path: s.files.get(s.selected)?.clone(), ..Default::default() };
        let range = s.options.range.map_or(vec![], |(a, b)| vec![(a * 1000.0) as i32, (b * 1000.0) as i32]);
        let after = self.after_film().map_or(String::new(), |a| a.1);
        Some((vec![item], range, (0, limit), after))
    }

    /// The result that plays next to the selected file, and a text that changes with it.
    fn after_film(&self) -> Option<(After, String)> {
        let s = &self.state;
        let media = |f: &Fmt| matches!(f.family, Family::Video | Family::Audio);
        let path = s.files.get(s.selected)?;
        if self.only_file.as_ref() == Some(path) {
            return None;
        }
        if let Some(made) = s.made.get(s.selected)?.clone() {
            // An animated GIF of a video plays too.
            detect(&made).filter(|f| media(f) || f.id == "gif")?;
            let key = made.to_string_lossy().into_owned();
            return Some((After::File(made, s.options.range.map_or(0.0, |r| r.0)), key));
        }
        let plan = self.plan().filter(|_| s.last.is_none())?;
        let from = detect(path).filter(media)?;
        let to = plan.to.unwrap_or(from);
        if !media(&to) || plan.to == Some(from) || s.how.as_deref() == Some("Copied") {
            return None;
        }
        let mut reached = None;
        if plan.options.limit_bytes() > 0 {
            // The estimate finds the quality that fits the limit.
            if !matches!(s.expected, Expected::About(_)) {
                return None;
            }
            reached = s.guess_reached.as_ref().filter(|g| g.0 == *path).and_then(|g| g.1.parse().ok());
        }
        let key = format!("{} {:?} {} {reached:?}", to.id, plan.options, s.settings.num(Num::VideoCodec));
        Some((After::Make(Box::new(plan), reached), key))
    }

    /// Plays from the place of the preview. At the end, it starts again.
    fn play(&mut self) {
        let Some(played) = self.played() else { return };
        self.stop_player();
        let after = self.after_film();
        let s = &mut self.state;
        let length = s.play_length();
        let (mut first, mut end) = (0.0, length);
        let mut place = match s.chosen_place {
            Some(_) => s.place(),
            // The still picture of a merge is a little after the start of its file.
            None if s.merge() => s.draft.as_ref().and_then(|d| d.starts.get(s.first_clip(s.selected)).copied()).unwrap_or(0.0),
            None => 0.0,
        };
        if let Some((a, b)) = s.options.range.filter(|_| !s.merge()) {
            (first, end) = (a, b.min(length));
            place = place.max(a);
        }
        // A chosen transition plays with the second before it.
        if let Some(start) = s.joint_start().filter(|_| s.merge()) {
            place = start;
        }
        if place > end - 0.3 {
            place = first;
        }
        let what = if s.merge() { What::Merge(played.0.clone(), s.settings.clone()) } else { What::File(played.0[0].path.clone()) };
        let what = match (what, after) {
            (What::File(path), Some((after, _))) => What::Both(path, after),
            (what, _) => what,
        };
        let video = |f: Option<Fmt>| f.is_some_and(|f| f.cat != Cat::Audio);
        let compares = match &what {
            What::Both(path, After::File(made, _)) => video(detect(path)) && video(detect(made)),
            What::Both(path, After::Make(plan, _)) => video(detect(path)) && plan.to.is_none_or(|t| video(Some(t))),
            _ => false,
        };
        s.playing = Some(state::Playing { place, compares, ..Default::default() });
        self.play_id += 1;
        let (window, id) = (self.main.0 as usize, self.play_id);
        let ask = player::Ask { what, start: place, end, limit: played.2.1 };
        let player = Player::new(ask, s.volume(), s.hear_after, move |event| unsafe {
            let raw = Box::into_raw(Box::new(event));
            if PostMessageW(Some(HWND(window as _)), WM_PLAY, WPARAM(id), LPARAM(raw as isize)).is_err() {
                drop(Box::from_raw(raw));
            }
        });
        self.player = Some((player, played));
        redraw(self.main);
    }

    /// Stops and keeps the last picture until the still one is ready. Returns false if nothing played.
    fn stop_player(&mut self) -> bool {
        let Some((_, played)) = self.player.take() else { return false };
        redraw(self.main);
        let s = &mut self.state;
        let Some(playing) = s.playing.take() else { return true };
        // The user can have another file by now.
        let same = if s.timed() {
            // A change of the clips does not move the place.
            true
        } else if s.merge() { played.0 == s.merge_items() && played.2.0 == s.selected } else { s.files.get(s.selected) == played.0.first().map(|i| &i.path) };
        if same {
            let fine = if s.timed() { 100.0 } else { 10.0 };
            s.chosen_place = Some((playing.place * fine).round() / fine).map(|p| p.min((s.play_length() - 0.1).max(0.0)));
            if let Some(picture) = playing.picture {
                let path = if s.merge() { PathBuf::new() } else { played.0[0].path.clone() };
                s.before = Some((path, -1.0, Some(Shot::new(picture))));
            }
            if let Some(picture) = playing.after {
                let path = s.made.get(s.selected).cloned().flatten().unwrap_or_default();
                s.after = Some((path, -1.0, Some(Shot::new(picture))));
            }
        }
        true
    }

    /// Stops the player if its file is gone. Another size or another selected file only starts it again.
    fn check_player(&mut self) {
        let Some((_, played)) = &self.player else { return };
        let now = self.played();
        if now.as_ref() == Some(played) {
            return;
        }
        let again = now.as_ref().is_some_and(|n| n.0 == played.0 && n.1 == played.1);
        // While the mouse holds a slider, the old result plays on.
        if again && self.drag.is_some() && now.as_ref().is_some_and(|n| n.2 == played.2) {
            return;
        }
        // A clip with other options goes on from the same moment, so that the user hears the change at once.
        // While the mouse still holds a slider, the old one plays on.
        let tuned = self.state.timed() && now.as_ref().is_some_and(|n| n.0.len() == played.0.len() && n.0.iter().zip(&played.0).all(|(a, b)| a.path == b.path && a.part == b.part));
        if tuned && self.drag.is_some() {
            return;
        }
        self.stop_player();
        if again || tuned {
            self.play();
        }
    }

    fn player_says(&mut self, id: usize, event: player::Event) {
        let Some((player, _)) = self.player.as_ref().filter(|_| id == self.play_id) else { return };
        match event {
            player::Event::Tick => {
                let picture = player.picture();
                let place = player.place();
                let (started, two_sounds) = (player.started(), player.two_sounds());
                let length = self.state.play_length();
                if let Some(p) = &mut self.state.playing {
                    p.place = place.min(length);
                    if let Some((before, after)) = picture {
                        self.gfx.picture_arrived();
                        (p.picture, p.after) = (Some(before), after);
                    }
                    if let Some(new) = player.meter() {
                        let fall = |old: f32, new: f32, by: f32| new.max(old - by);
                        p.meter.sides = [0, 1].map(|i| fall(p.meter.sides[i], new.sides[i], 0.035));
                        p.meter.bands = std::array::from_fn(|i| fall(p.meter.bands[i], new.bands[i], 0.04));
                    }
                    p.waits = player.waits();
                    let same = p.place > 0.0 && matches!(self.player.as_ref(), Some((_, played)) if !played.3.is_empty()) && !two_sounds;
                    self.state.same_sound = same && started;
                }
                redraw(self.main);
            }
            player::Event::Ended => {
                if let Some(p) = &mut self.state.playing {
                    p.place = f64::MAX;
                }
                let end = self.state.options.range.filter(|_| !self.state.merge()).map_or(f64::MAX, |r| r.1);
                self.stop_player();
                let s = &mut self.state;
                s.chosen_place = s.chosen_place.map(|p| p.min((end - 0.1).max(0.0)));
            }
            player::Event::Failed(e) => {
                let compared = self.player.as_ref().is_some_and(|p| !p.1.3.is_empty());
                self.stop_player();
                if compared {
                    // The result cannot play, but the file may.
                    self.only_file = self.state.files.get(self.state.selected).cloned();
                    return self.play();
                }
                self.state.status = Status::Failed(e);
            }
        }
    }

    fn show_large(&mut self, on: bool) {
        // What plays belongs to the view where the user started it.
        if on != self.state.large {
            self.stop_player();
        }
        let s = &mut self.state;
        if on && !s.large && s.scrolls() {
            // The large preview starts at the current page of the document.
            s.chosen_place = Some(s.scroll.page as f64);
        }
        s.large = on && !s.files.is_empty();
        s.look_menu = false;
        // GIF Maker and ASCII Maker play as soon as they are open, and the small picture stands still.
        (s.studio.playing, s.studio.original) = (true, false);
        s.editor.options_at = if s.studio() { 0.0 } else { s.editor.options_at };
        if !s.large {
            s.lens.zoom = 1.0;
            s.sharp.clear();
            s.pick_tool(InkTool::Select);
            s.full = [None, None];
            s.need_full = false;
            self.full_request = (usize::MAX, -1.0);
        } else if !self.state.settings.on(Flag::Panel) {
            // Without the details, nobody asked for the size so far.
            self.guess_soon();
        }
        self.redraw();
    }

    fn guessed(&mut self, request: usize, guess: Option<Guess>) {
        if request != self.guess.0 || self.state.last.is_some() {
            return;
        }
        let s = &mut self.state;
        let update = guess.as_ref().is_some_and(|g| g.more) || matches!(s.expected, Expected::About(_));
        // Without a size for all files there can be one for the selected file.
        s.expected = guess.as_ref().filter(|g| g.bytes > 0).map_or(Expected::Unknown, |g| Expected::About(g.bytes));
        s.exact = guess.as_ref().is_some_and(|g| g.exact);
        s.guess_first = guess.as_ref().and_then(|g| Some((s.files.get(s.selected)?.clone(), g.first)));
        s.guess_reached = guess.as_ref().and_then(|g| Some((s.files.get(s.selected)?.clone(), g.reached.clone()?)));
        s.how = guess.as_ref().and_then(|g| g.how.clone());
        let after = guess.and_then(|g| g.after).map(|after| (PathBuf::new(), 0.0, Some(Shot::new(after))));
        // The picture can come after the size, and the frame of a video stays.
        if after.is_some() || !update {
            s.after = after;
        }
        redraw(self.main);
    }

    /// What the user chose, or nothing if Convert has no target.
    fn plan(&self) -> Option<engine::Plan> {
        let s = &self.state;
        let to = if s.compress() || s.studio() { None } else { Some(s.target?) };
        let mut settings = s.settings.clone();
        settings.out_dir = s.out_dir().clone();
        Some(engine::Plan { to, options: s.active_options(), settings, names: s.names.clone() })
    }

    /// Call this after a change of the options.
    fn options_changed(&mut self) {
        let s = &mut self.state;
        if s.sketches() {
            s.note_photo();
        }
        // The options belong to the next conversion, so the last result goes away.
        s.forget_result();
        // The old estimate stays visible until the new one is ready.
        s.full[1] = None;
        s.how = None;
        self.guess_soon();
        self.redraw();
    }

    fn select_file(&mut self, i: usize) {
        if i < self.state.files.len() && i != self.state.selected {
            self.state.select(i);
            self.state.show_selected = true;
            // The details sidebar shows the expected size of the selected file.
            if self.state.last.is_none() {
                self.guess_soon();
            }
            self.redraw();
        }
    }

    fn step_file(&mut self, step: i32) {
        if self.state.compare() {
            // Both files stay. The arrows go to another page or second.
            let s = &mut self.state;
            let last = s.pair_lengths().map_or(0.0, |(seconds, pages)| if pages > 0 { pages as f64 - 1.0 } else { seconds - 0.1 });
            if last > 0.0 {
                let place = (s.place() + step as f64).clamp(0.0, last);
                self.stop_player();
                self.state.chosen_place = Some(place);
                self.redraw();
            }
            return;
        }
        self.select_file((self.state.selected as i32 + step).max(0) as usize);
    }

    fn paint_popup(&mut self) {
        let rolls = self.roll_on(true);
        let theme = self.theme();
        let mut hits = view::Hits::new(self.hover[1]);
        let state = &self.state;
        let moves = self.gfx.paint(self.popup, scale(self.popup), theme, |c| match &state.menu {
            Some(m) if m.kind == MenuKind::Folder => view::folder_menu(c, state, m, &mut hits),
            Some(m) if m.kind == MenuKind::Track => editor::track_menu(c, state, m.selected, &mut hits),
            Some(m) if m.kind == MenuKind::Preset => presets::menu(c, state, m, &mut hits),
            Some(m) if m.kind == MenuKind::Font => view::font_menu(c, state, m, &mut hits),
            Some(m) => view::format_menu(c, state, m, &mut hits),
            None => {}
        });
        self.areas[1] = hits.areas;
        Pace::painted(self.popup, moves || rolls);
    }

    /// What a turn of the wheel at this place moves, and how far.
    fn wheel(&self, x: f32, y: f32, delta: f32, ctrl: bool, shift: bool) -> Option<(Roll, f32)> {
        let s = &self.state;
        if s.studio() && s.large && s.menu.is_none() && s.page.is_none() {
            return match () {
                // Inside the frame of a crop the wheel changes the frame: forward makes it smaller, as if the picture came closer. With Ctrl or next to it, the picture.
                _ if !ctrl && s.on_crop((x, y)) => self.drag.is_none().then_some((Roll::Crop, -delta * 1.1f32.ln())),
                _ if s.lens.view.inset(-16.0, -16.0).contains(x, y) => self.drag.is_none().then_some((Roll::Zoom(x, y), delta * 1.2f32.ln())),
                _ if s.editor.options.contains(x, y) => Some((Roll::Options, -delta * 70.0)),
                _ => None,
            };
        }
        Some(if s.menu.is_some() {
            (Roll::Menu, -delta * view::ROW * 2.0)
        } else if s.page.is_some() && matches!(self.hover[0], Hit::Found(_)) {
            (Roll::Found, -delta * view::FOUND * 2.0)
        } else if s.page.is_some() {
            (Roll::Settings, -delta * 90.0)
        } else if s.large && s.editor.side.contains(x, y) {
            (Roll::Thumbs, -delta * 110.0)
        } else if s.large && s.lined() && s.editor.film.area.contains(x, y) {
            if ctrl {
                (Roll::FilmZoom(x), delta * 1.25f32.ln())
            } else if self.drag.is_none() {
                (Roll::Film, -delta * 90.0)
            } else {
                return None;
            }
        } else if s.large && s.editor.options.contains(x, y) {
            (Roll::Options, -delta * 70.0)
        } else if s.large || s.paired() && s.lens.view.contains(x, y) {
            // While the mouse holds the picture or the line, the wheel would move it away.
            if self.drag.is_some() {
                return None;
            }
            // A document scrolls, and zooms with Ctrl, as in a PDF reader. Shift moves it to the side.
            if s.scrolls() && shift {
                (Roll::Aside, -delta * 90.0)
            } else if s.scrolls() && !ctrl {
                (Roll::Pages, -delta * 120.0)
            } else {
                (Roll::Zoom(x, y), delta * 1.2f32.ln())
            }
        } else if x < s.side_w {
            (Roll::Sidebar, -delta * 60.0)
        } else if s.scroll.room > 0.0 && s.scroll.area.contains(x, y) {
            (Roll::Pages, -delta * 90.0)
        } else if s.panel_area.contains(x, y) {
            (Roll::Details, -delta * 70.0)
        } else {
            (Roll::Files, -delta * 80.0)
        })
    }

    /// Moves something by a turn of the wheel, at once or in small steps over the next pictures.
    fn roll(&mut self, what: Roll, by: f32, smooth: bool) {
        // The place of the mouse can change during a zoom.
        let same = |old: &Rolling| std::mem::discriminant(&old.0) == std::mem::discriminant(&what);
        let left = match self.rolling.take() {
            // A turn back stops the way forth.
            Some(old) if same(&old) && old.1 * by > 0.0 => old.1,
            _ => 0.0,
        };
        if smooth && !self.gfx.motion.get_mut().off {
            // The first step comes with the next picture.
            let start = std::time::Instant::now().checked_sub(std::time::Duration::from_millis(8));
            self.rolling = start.map(|t| (what, left + by, t));
        } else {
            self.roll_by(what, left + by);
            if what == Roll::Crop {
                self.options_changed();
            }
        }
    }

    /// Goes the next step of a turn of the wheel. Returns true if there is more to go.
    fn roll_on(&mut self, popup: bool) -> bool {
        let Some((what, left, at)) = self.rolling.filter(|r| (r.0 == Roll::Menu) == popup) else { return false };
        let now = std::time::Instant::now();
        let step = left * roll_part(now - at);
        let near = if matches!(what, Roll::Zoom(..) | Roll::FilmZoom(_) | Roll::Crop) { 0.002 } else { 0.5 };
        let done = (left - step).abs() < near;
        self.rolling = (!done).then_some((what, left - step, now));
        self.roll_by(what, if done { left } else { step });
        if done && what == Roll::Crop {
            self.options_changed();
        }
        !done
    }

    fn roll_by(&mut self, what: Roll, by: f32) {
        let s = &mut self.state;
        let to = |at: &mut f32, room: f32| *at = (*at + by).clamp(0.0, room.max(0.0));
        match what {
            Roll::Menu => s.edit_menu(|m| m.scroll += by),
            // The next paint keeps it inside the list.
            Roll::Found => s.find.scroll += by,
            Roll::Settings => to(&mut s.page_scroll, s.page_room),
            Roll::Thumbs => to(&mut s.editor.side_at, s.editor.side_room),
            Roll::Options => to(&mut s.editor.options_at, s.editor.options_room),
            Roll::Pages => s.scroll_pages(by),
            Roll::Aside => s.lens.center.0 += by / s.scroll.wide.max(1.0),
            Roll::Sidebar => to(&mut s.side_scroll, s.side_room),
            Roll::Details => to(&mut s.panel_scroll, s.panel_room),
            Roll::Files => to(&mut s.files_scroll, s.files_room),
            Roll::Film => s.scroll_film(by),
            Roll::FilmZoom(x) => s.zoom_film(by.exp() as f64, Some(x)),
            Roll::Crop => s.size_crop(by.exp()),
            Roll::Zoom(x, y) => s.zoom_look(s.lens.zoom * by.exp(), Some((x, y))),
        }
    }

    /// The mouse position of a message, in pixels at 100% zoom.
    fn point(&self, lparam: LPARAM) -> (f32, f32) {
        let k = scale(self.main);
        (lparam.0 as i16 as f32 / k, (lparam.0 >> 16) as i16 as f32 / k)
    }

    /// Finds what is under the mouse. Later areas are on top of earlier ones.
    fn hit(&self, window: usize, lparam: LPARAM) -> Hit {
        let (x, y) = self.point(lparam);
        self.areas[window].iter().rev().find(|(r, _)| r.contains(x, y)).map_or(Hit::None, |(_, h)| *h)
    }

    fn mouse_move(&mut self, window: usize, hwnd: HWND, hit: Hit) {
        if self.hover[window] == hit {
            return;
        }
        self.hover[window] = hit;
        self.hide_tip();
        if self.drag.is_none() && view::tip_text(&self.state, hit).is_some() {
            unsafe {
                SetTimer(Some(self.main), TIP_TIMER, 500, None);
            }
        }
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

    fn hide_tip(&mut self) {
        self.state.tip = false;
        unsafe {
            let _ = KillTimer(Some(self.main), TIP_TIMER);
        }
    }

    fn show_menu(&mut self, kind: MenuKind) {
        if kind == MenuKind::Font {
            if self.state.fonts.is_empty() {
                self.state.fonts = vec![String::new()];
                self.state.fonts.extend(self.gfx.families());
            }
            if self.state.font_for_text && self.state.text_fonts.is_empty() {
                self.state.text_fonts = self.state.fonts.iter().filter(|f| f.is_empty() || engine::ink::has_font(f)).cloned().collect();
            }
        } else if kind != MenuKind::Folder && self.state.running.is_some() {
            return;
        } else {
            self.state.page = None;
        }
        self.state.open_menu(kind);
        self.hover[1] = Hit::None;
        // The select boxes move when their text changes, so find their current place first.
        redraw(self.main);
        self.paint_main();
        let (w, h) = match kind {
            MenuKind::Font => view::FONT_MENU_SIZE,
            MenuKind::Folder => view::FOLDER_MENU_SIZE,
            MenuKind::Preset => presets::menu_size(&self.state),
            MenuKind::Track => editor::track_menu_size(&self.state),
            _ => view::MENU_SIZE,
        };
        unsafe {
            let k = scale(self.main);
            let (w, h) = ((w * k) as i32, (h * k) as i32);
            let anchor = match kind {
                MenuKind::Source => self.state.anchors.0,
                MenuKind::Target => self.state.anchors.1,
                MenuKind::Font => self.state.font_anchor,
                MenuKind::Folder => self.state.folder_anchor,
                MenuKind::Preset => self.state.preset_anchor,
                MenuKind::Track => gfx::rect(self.state.editor.mouse.0, self.state.editor.mouse.1, 0.0, 0.0),
            };
            let gap = if kind == MenuKind::Track { 2 } else { (6.0 * k) as i32 };
            let mut top = POINT { x: (anchor.x * k) as i32, y: (anchor.y * k) as i32 };
            let _ = ClientToScreen(self.main, &mut top);
            let area = work_area(self.main);
            let below = top.y + (anchor.h * k) as i32 + gap;
            let above = top.y - h - gap;
            let y = if below + h <= area.bottom || above < area.top { below.min(area.bottom - h) } else { above };
            let mut x = top.x;
            if matches!(kind, MenuKind::Preset | MenuKind::Target) {
                // It can be wider than the room next to its button, so it stays inside the window.
                let mut window = RECT::default();
                let _ = GetWindowRect(self.main, &mut window);
                x = x.min(window.right - w - (16.0 * k) as i32);
            }
            let x = x.clamp(area.left, (area.right - w).max(area.left));
            let _ = SetWindowPos(self.popup, Some(HWND_TOP), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            SetTimer(Some(self.main), CARET_TIMER, GetCaretBlinkTime().clamp(200, 2000), None);
        }
        self.redraw();
    }

    fn hide_menu(&mut self) {
        if self.state.menu.is_some() {
            if self.state.edit.as_ref().is_some_and(|e| matches!(e.knob, Knob::Preset(_))) {
                self.commit_edit();
            }
            self.state.menu = None;
            self.state.editor.spot = None;
            self.state.gone_preset = None;
            unsafe {
                let _ = ShowWindow(self.popup, SW_HIDE);
                self.gfx.release(self.popup);
                let _ = KillTimer(Some(self.main), CARET_TIMER);
            }
            self.blink();
            self.redraw();
        }
    }

    fn set_files(&mut self, files: Vec<PathBuf>) {
        if self.state.running.is_some() {
            return;
        }
        self.hide_menu();
        let any = self.state.add_files(files);
        self.files_came(any);
    }

    /// Does what the settings want for new files. `any` says if the tool can use one of them.
    fn files_came(&mut self, any: bool) {
        self.guess_soon();
        if self.state.compress() {
            if any && self.state.settings.on(Flag::CompressStart) {
                self.start();
            }
        // The obvious next step is to pick the target, so open that menu.
        } else if any && !self.state.compare() && !self.state.studio() && self.state.target.is_none() && self.state.settings.on(Flag::AskTarget) {
            self.show_menu(MenuKind::Target);
        }
        self.redraw();
    }

    fn choose(&mut self, row: usize) -> Option<Later> {
        let menu = self.state.menu.as_ref()?;
        let kind = menu.kind;
        if kind == MenuKind::Font {
            let font = self.state.font_rows(menu).get(row)?.to_string();
            self.hide_menu();
            if self.state.font_for_text {
                self.state.set_font(font);
                return None;
            }
            self.state.settings.font = font;
            self.save_settings();
            return None;
        }
        if kind == MenuKind::Folder {
            self.hide_menu();
            return self.folder_action(row);
        }
        if kind == MenuKind::Track {
            if let Some((what, .., true)) = self.state.track_rows().get(row).copied().flatten() {
                let spot = self.state.editor.spot;
                self.hide_menu();
                self.state.editor.spot = spot;
                self.edit_ink(what);
                self.state.editor.spot = None;
            }
            return None;
        }
        if kind == MenuKind::Preset {
            // One that does not fit the files leaves the menu open.
            let i = *self.state.preset_rows().get(row)?;
            if self.state.use_preset(i) {
                self.hide_menu();
                self.save_settings();
                self.state.status = Status::Idle;
                if self.state.merge() {
                    self.state.outdate();
                }
                self.options_changed();
            }
            return None;
        }
        let fmt = *self.state.rows(menu).get(row)?;
        self.hide_menu();
        if kind == MenuKind::Source {
            return Some(Later::PickFiles(Some(fmt)));
        }
        self.set_target(fmt);
        None
    }

    /// Runs a button of the presets.
    fn preset_action(&mut self, what: PresetDo, open: bool) {
        let row = self.state.menu.as_ref().map_or(0, |m| m.selected);
        let mut name = None;
        match what {
            // A click on the button of an open menu closes it.
            PresetDo::Menu if open => return,
            PresetDo::Menu => return self.show_menu(MenuKind::Preset),
            PresetDo::Rename(i) => return self.start_edit(Knob::Preset(i), false),
            PresetDo::Save => name = self.state.save_preset(),
            PresetDo::Update(i) => self.state.update_preset(i),
            PresetDo::Delete(i) => self.state.delete_preset(i),
            PresetDo::Restore => self.state.restore_preset(),
        }
        self.save_settings();
        // The menu gets another height.
        self.show_menu(MenuKind::Preset);
        let row = if name.is_some() { usize::MAX } else { row };
        self.state.edit_menu(|m| m.selected = row);
        self.state.keep_visible();
        if let Some(i) = name {
            // The new one has a name that says what it does. The user can type another one at once.
            self.start_edit(Knob::Preset(i), false);
        }
    }

    /// Runs a row of the right-click menu of a folder.
    fn folder_action(&mut self, row: usize) -> Option<Later> {
        let i = self.state.folder_menu;
        let set = &mut self.state.settings;
        match row {
            0 => return set.folders.get(i).cloned().map(Later::OpenFolder),
            1 if i > 0 => set.move_folder(i, i - 1),
            2 => set.move_folder(i, i + 1),
            3 => set.remove_folder(i),
            _ => {}
        }
        self.save_settings();
        None
    }

    fn open_folder_menu(&mut self, hit: Hit) {
        let Hit::Folder(i @ 1..) = hit else { return };
        self.hide_menu();
        self.state.folder_menu = i - 1;
        self.state.folder_anchor = self.areas[0].iter().find(|a| a.1 == hit).map(|a| a.0).unwrap_or_default();
        self.show_menu(MenuKind::Folder);
    }

    /// A right click in the window.
    fn right_click(&mut self, lparam: LPARAM) {
        let hit = self.hit(0, lparam);
        if !matches!(hit, Hit::Look | Hit::Slide(Knob::Track)) {
            return self.open_folder_menu(hit);
        }
        let (x, y) = self.point(lparam);
        self.hide_menu();
        self.commit_edit();
        if self.drag.is_none() && self.state.edits() {
            self.stop_player();
            if self.state.press_right(x, y) {
                self.show_menu(MenuKind::Track);
            }
            self.redraw();
        }
    }

    fn select_folder(&mut self, i: usize) {
        let dir = i.checked_sub(1).and_then(|i| self.state.settings.folders.get(i).cloned());
        *self.state.settings.dir_mut(self.state.tool) = dir;
        self.save_settings();
        // The button starts again, because the files can go to the new folder too.
        if self.state.last.is_some() {
            self.options_changed();
        }
    }

    fn hold(&mut self, hit: Hit, lparam: LPARAM) -> bool {
        if let Hit::File(index) = hit
            && self.state.merge()
            && self.state.files.len() > 1
            && self.state.running.is_none()
        {
            self.hide_menu();
            self.select_file(index);
            let at = self.point(lparam);
            self.state.tile_drag = Some(TileDrag { index, from: at, at, moved: false, over: None });
            return true;
        }
        let Hit::Folder(index) = hit else { return false };
        self.hide_menu();
        self.state.folder_drag = Some(Drag { index, from: self.point(lparam), moved: false });
        true
    }

    /// Moves the held folder to the place under the mouse.
    fn drag_folder(&mut self, lparam: LPARAM) {
        let (x, y) = self.point(lparam);
        let Some(drag) = &mut self.state.folder_drag else { return };
        // The original folder always stays first.
        if drag.index == 0 {
            return;
        }
        drag.moved |= (x - drag.from.0).abs() > 4.0 || (y - drag.from.1).abs() > 4.0;
        let over = self.areas[0].iter().find_map(|(r, hit)| match hit {
            Hit::Folder(i @ 1..) if r.contains(x, y) => Some((*i, *r)),
            _ => None,
        });
        if let Some((to, r)) = over.filter(|o| drag.moved && o.0 != drag.index) {
            // The mouse must pass the middle. Otherwise a short name and a long name swap forever.
            if (to > drag.index) == (x > r.x + r.w / 2.0) {
                self.state.settings.move_folder(drag.index - 1, to - 1);
                drag.index = to;
                self.paint_main();
            }
        }
        redraw(self.main);
    }

    /// Moves the picture of the held file, and finds the place where the file would land.
    fn drag_tile(&mut self, lparam: LPARAM) {
        let (x, y) = self.point(lparam);
        let area = self.state.gallery_area;
        let away = |r: &Rect| (r.x - x).max(x - r.x - r.w).max(0.0).hypot((r.y - y).max(y - r.y - r.h).max(0.0));
        let tiles = self.areas[0].iter().filter_map(|(r, hit)| if let Hit::File(i) = hit { Some((*i, *r)) } else { None });
        let near = tiles.min_by(|a, b| away(&a.1).total_cmp(&away(&b.1))).map(|(i, r)| (i, x > r.x + r.w / 2.0));
        let Some(drag) = &mut self.state.tile_drag else { return };
        drag.moved |= (x - drag.from.0).abs() > 4.0 || (y - drag.from.1).abs() > 4.0;
        drag.at = (x, y);
        drag.over = near;
        if drag.moved {
            // Near the upper and the lower edge the list scrolls.
            let step = if y < area.y + 24.0 { -14.0 } else if y > area.y + area.h - 24.0 { 14.0 } else { 0.0 };
            let s = &mut self.state;
            s.files_scroll = (s.files_scroll + step).clamp(0.0, s.files_room);
            redraw(self.main);
        }
    }

    fn drop_held(&mut self) {
        if let Some(drag) = self.state.tile_drag.take() {
            if let Some(slot) = drag.slot()
                && self.state.move_to(drag.index, slot)
            {
                self.guess_soon();
            }
            redraw(self.main);
        }
        if let Some(drag) = self.state.folder_drag.take() {
            if drag.moved {
                self.save_settings();
            } else {
                self.select_folder(drag.index);
            }
            redraw(self.main);
        }
    }

    /// Installs or removes FFmpeg or LibreOffice on another thread.
    fn start_part(&mut self, part: Part, remove: bool) {
        let task = &mut self.state.tasks[part as usize];
        if task.working() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let step = if remove { "Removing" } else { "Downloading" };
        *task = Task::Working { step, part: 0.0, cancel: cancel.clone() };
        let window = self.main.0 as usize;
        std::thread::spawn(move || {
            setup::enter_worker_thread();
            // An open LibreOffice holds its files.
            engine::close_office();
            let app = setup::app_dir();
            let say = |step: &'static str, p: f32| tell(window, WM_PART, part as usize, News::Step(step, p));
            let done = if remove { parts::remove(part, &app) } else { parts::install(part, &app, &cancel, &say) };
            setup::update_size(&app);
            tell(window, WM_PART, part as usize, done.map_or_else(News::Failed, |_| News::Done(vec![])));
        });
    }

    fn part_news(&mut self, part: usize, news: News) {
        let (Some(task), Some(name)) = (self.state.tasks.get_mut(part), Part::ALL.get(part).map(|p| p.name())) else {
            return;
        };
        match news {
            News::Step(step, p) => {
                if let Task::Working { step: s, part, .. } = task {
                    (*s, *part) = (step, p);
                }
            }
            News::Done(_) => {
                let removed = matches!(task, Task::Working { step: "Removing", .. });
                *task = Task::Idle;
                // Someone who removed a program does not want to hear that it is missing.
                self.state.skipped[part] |= removed;
                // A running conversion needs the status line for itself.
                if self.state.running.is_none() {
                    self.state.status = Status::Done(format!("{name} is {}", if removed { "removed" } else { "ready" }));
                    self.state.results.clear();
                }
                self.programs_changed();
            }
            News::Failed(e) => {
                *task = if e == engine::CANCELLED { Task::Idle } else { Task::Failed(e) };
                self.programs_changed();
            }
        }
        self.redraw();
    }

    fn programs_changed(&mut self) {
        engine::refresh_engines();
        // FFmpeg can show files that had no picture before.
        self.state.facts.clear();
        self.state.thumbs.clear();
        self.guess_soon();
        if self.state.running.is_none() && self.state.target.is_some_and(|t| !self.state.fits(t)) {
            self.state.target = None;
        }
    }

    /// The main button of the installer and the uninstaller.
    fn setup_go(&mut self) -> Option<Later> {
        let s = self.state.setup.as_mut().filter(|s| s.ready())?;
        match s.phase {
            Phase::Working(..) => return None,
            Phase::Done if s.uninstall => return Some(Later::Close),
            Phase::Done => return Some(Later::Switch(s.app.join("morphite.exe"), "")),
            Phase::Choose | Phase::Failed(_) => {}
        }
        s.phase = Phase::Working(if s.uninstall { "Deleting" } else { "Copying Morphite" }, 0.0);
        s.cancel.store(false, Ordering::Relaxed);
        let (window, cancel) = (self.main.0 as usize, s.cancel.clone());
        let say = move |step: &'static str, p: f32| tell(window, WM_SETUP, 0, News::Step(step, p));
        if s.uninstall {
            let choice = setup::Uninstall {
                program: s.on(Choice::Program),
                settings: s.on(Choice::Settings),
                parts: s.parts(),
            };
            std::thread::spawn(move || {
                let done = setup::uninstall(&choice, &|step| say(step, 0.0));
                tell(window, WM_SETUP, 0, done.map_or_else(News::Failed, |_| News::Done(vec![])));
            });
        } else {
            let choice = setup::Install { app: s.app.clone(), desktop: s.on(Choice::Desktop), parts: s.parts() };
            std::thread::spawn(move || {
                setup::enter_worker_thread();
                let done = setup::install(&choice, &cancel, &say);
                tell(window, WM_SETUP, 0, done.map_or_else(News::Failed, News::Done));
            });
        }
        None
    }

    fn setup_news(&mut self, news: News) {
        let Some(s) = &mut self.state.setup else { return };
        s.phase = match news {
            News::Step(step, p) => Phase::Working(step, p),
            News::Failed(e) => Phase::Failed(e),
            News::Done(problems) => {
                s.problems = problems;
                Phase::Done
            }
        };
        redraw(self.main);
    }

    /// True while a thread works. The window closes after that, so that no half-finished files stay.
    fn busy(&self) -> bool {
        self.state.running.is_some()
            || GUESSING.load(Ordering::Relaxed) > 0
            || self.drafts.working()
            || self.state.tasks.iter().any(Task::working)
            || self.state.setup.as_ref().is_some_and(|s| matches!(s.phase, Phase::Working(..)))
    }

    fn stop_all(&mut self) {
        self.stop();
        self.drafts.forget();
        self.guess.1.store(true, Ordering::Relaxed);
        for task in &self.state.tasks {
            if let Task::Working { cancel, .. } = task {
                cancel.store(true, Ordering::Relaxed);
            }
        }
        if let Some(s) = &self.state.setup {
            s.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn set_target(&mut self, fmt: Fmt) {
        if self.state.running.is_some() {
            return;
        }
        if self.state.target != Some(fmt) {
            // Choices for one format rarely fit another. The chosen part does.
            self.state.options = Options { range: self.state.options.range, ..Default::default() };
        }
        self.state.target = Some(fmt);
        self.state.status = Status::Idle;
        self.options_changed();
        // PDF Maker, Video Editor and Audio Editor wait, because the order of the files may still change.
        if self.state.settings.on(Flag::AutoStart) && !self.state.merge() {
            self.start();
        }
        self.redraw();
    }

    fn open_tool(&mut self, tool: Tool) {
        if self.state.running.is_some() || self.state.tool == tool {
            return;
        }
        self.hide_menu();
        self.state.set_tool(tool);
        self.state.settings.save();
        self.state.how = None;
        self.guess_soon();
        self.apply();
    }

    fn open_page(&mut self, page: usize) {
        self.hide_menu();
        self.state.confirm = None;
        if page == view::PROGRAMS && self.state.page != Some(page) {
            engine::refresh_engines();
        }
        if self.state.page.is_none() {
            self.state.find = Find { skip: self.state.find.skip, ..Default::default() };
        }
        if self.state.page != Some(page) {
            self.state.page = Some(page);
            self.state.page_scroll = 0.0;
        }
        self.state.find.mark = None;
        self.redraw();
    }

    /// Changes the search text of the settings.
    fn find(&mut self, text: String) {
        self.state.find = Find { text, on: true, ..Default::default() };
        self.state.caret = true;
        unsafe {
            SetTimer(Some(self.main), CARET_TIMER, GetCaretBlinkTime().clamp(200, 2000), None);
        }
        redraw(self.main);
    }

    /// Opens the page of a search result and scrolls to its row.
    fn open_found(&mut self, i: usize) {
        let Some(found) = view::find_rows(&self.state).into_iter().nth(i) else { return };
        self.open_page(found.page);
        self.state.page_scroll = (found.y - 60.0).max(0.0);
        self.state.find.selected = i;
        self.state.find.mark = Some((found.group, found.title));
    }

    fn zoom(&mut self, step: i32) {
        if self.state.large {
            return self.zoom_look(step);
        }
        let now = self.state.settings.num(Num::Zoom);
        let size = Num::Zoom.range().step;
        let next = match step {
            1 => (now / size + 1) * size,
            -1 => (now - 1) / size * size,
            _ => 100,
        };
        self.hide_menu();
        self.set_zoom(next);
    }

    fn zoom_look(&mut self, step: i32) {
        let next = match step {
            0 => 1.0,
            // A document has smaller steps, because it can be read at each of them.
            _ if self.state.scrolls() => self.state.lens.zoom * 1.25f32.powi(step),
            _ => self.state.lens.zoom * 1.5f32.powi(step),
        };
        self.state.zoom_look(next, None);
        redraw(self.main);
    }

    fn set_zoom(&mut self, percent: i32) {
        self.state.settings.set_num(Num::Zoom, percent);
        self.save_settings();
        // A larger zoom needs a larger window.
        unsafe {
            if IsZoomed(self.main).as_bool() {
                return;
            }
            let (k, area, mut r) = (scale(self.main), work_area(self.main), RECT::default());
            let _ = GetWindowRect(self.main, &mut r);
            let w = ((MIN_SIZE.0 * k) as i32).max(r.right - r.left).min(area.right - area.left);
            let h = ((MIN_SIZE.1 * k) as i32).max(r.bottom - r.top).min(area.bottom - area.top);
            if (w, h) != (r.right - r.left, r.bottom - r.top) {
                let (x, y) = (r.left.min(area.right - w).max(area.left), r.top.min(area.bottom - h).max(area.top));
                let _ = SetWindowPos(self.main, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
    }

    /// Opens the field next to a slider. The old number is selected, so the first key replaces it.
    fn start_edit(&mut self, knob: Knob, end: bool) {
        let s = &mut self.state;
        if s.running.is_some() && matches!(knob, Knob::Option(_) | Knob::Num(Num::Quality) | Knob::Name | Knob::Part) {
            return;
        }
        let (first, last) = s.range_ends();
        let text = match knob {
            Knob::Num(Num::PdfSheet) => s.sheet().to_string(),
            Knob::Num(num) => studio::typed(num, s.settings.num(num)),
            Knob::Letters => s.settings.letters.clone(),
            Knob::Name if s.merge() => s.merge_name(),
            Knob::Name if s.files.is_empty() => return,
            Knob::Name => s.new_name(s.selected),
            Knob::Part => s.part(s.selected).0.to_string(),
            Knob::Preset(i) => s.settings.presets.get(i).map(|p| p.name.clone()).unwrap_or_default(),
            Knob::Option(Control::Range) => {
                let (a, b) = s.options.range.unwrap_or((first, last));
                let v = if end { b } else { a };
                if s.in_pages() { v.to_string() } else { panel::precise(v) }
            }
            Knob::Option(Control::Goal) => panel::goal_number(s.goal()),
            Knob::Option(control) => Some(s.value(control)).filter(|v| *v > 0).map_or(String::new(), |v| v.to_string()),
            Knob::Place if s.in_pages() => (s.place() + 1.0).to_string(),
            Knob::Place => panel::precise(s.place()),
            Knob::Zoom => s.shown_zoom().round().to_string(),
            Knob::Extent(cut) => s.cut(cut).map_or(String::new(), |v| ((v * 10.0).round() / 10.0).to_string()),
            Knob::Dial(d @ (Dial::From | Dial::To | Dial::Span)) => panel::precise(s.dial(d) as f64 + 1e-4),
            Knob::Dial(Dial::Loud) if s.dial(Dial::Loud) < -60.0 => "-\u{221E}".into(),
            Knob::Dial(Dial::Speed) => (s.dial(Dial::Speed) / 100.0).to_string(),
            Knob::Dial(d) => ((s.dial(d) * 10.0).round() / 10.0).to_string(),
            Knob::Split | Knob::Pan | Knob::Ink | Knob::Pages | Knob::Options | Knob::Edge(_) | Knob::Paper | Knob::Crop | Knob::Both(..) | Knob::Lift(_) | Knob::Join(_) | Knob::Effect(..) | Knob::Pad | Knob::Tones | Knob::Spot | Knob::Track | Knob::TrackZoom => return,
        };
        // A text that shows in the preview grows at its end.
        let fresh = !matches!(knob, Knob::Letters);
        s.edit = Some(Edit { knob, end, text, fresh });
        s.caret = true;
        unsafe {
            SetTimer(Some(self.main), CARET_TIMER, GetCaretBlinkTime().clamp(200, 2000), None);
        }
        self.redraw();
    }

    /// Takes the typed number. Numbers outside the range become the nearest one inside.
    fn commit_edit(&mut self) {
        let Some(edit) = self.state.edit.take() else { return };
        redraw(self.main);
        if let Knob::Preset(i) = edit.knob {
            redraw(self.popup);
            let name = edit.text.trim();
            if let Some(p) = self.state.settings.presets.get_mut(i).filter(|_| !edit.fresh && !name.is_empty()) {
                p.name = name.into();
                self.save_settings();
            }
            return;
        }
        if edit.knob == Knob::Letters {
            // The preview had each letter at once. Now the size follows.
            if self.state.settings.letters.is_empty() {
                self.state.settings.letters = Settings::default().letters;
            }
            self.save_settings();
            if self.state.running.is_none() {
                self.options_changed();
            }
            return;
        }
        if matches!(edit.knob, Knob::Name | Knob::Part) {
            if edit.fresh {
                return;
            }
            let s = &mut self.state;
            if edit.knob == Knob::Name {
                if s.merge() {
                    s.name = edit.text.trim().into();
                    s.outdate();
                } else {
                    s.rename(&edit.text);
                    // The name changes no picture and no size, so only finished files go off the list.
                    if s.last.is_some() {
                        self.options_changed();
                    }
                }
            } else if let Err(e) = s.set_part(&edit.text) {
                s.status = Status::Failed(e);
            } else if matches!(s.status, Status::Failed(_)) {
                s.status = Status::Idle;
            }
            return;
        }
        // A size can end with its unit, such as 300k or 2mb.
        let unit = edit.text.chars().find(|c| c.is_ascii_alphabetic()).map(|c| c.to_ascii_lowercase());
        let digits: String = edit.text.chars().filter(|c| !c.is_ascii_alphabetic()).collect();
        let Some(value) = parse_number(&digits).filter(|_| !edit.fresh) else { return };
        // The preview stops at the new place.
        if edit.knob == Knob::Place {
            self.stop_player();
        }
        let s = &mut self.state;
        let whole = value.round().clamp(0.0, 1e6);
        let (first, last) = s.range_ends();
        let pages = s.in_pages();
        match edit.knob {
            Knob::Num(Num::Zoom) => self.set_zoom(whole as i32),
            Knob::Num(num) => {
                let mut typed = studio::read(num, value);
                if num == Num::PdfSheet {
                    // An odd number becomes the next even one.
                    let most = s.sheet_stops().last().copied().unwrap_or(1);
                    typed = engine::pages::full_sheet(typed.max(1) as usize).min(most) as i32;
                }
                s.settings.set_num(num, typed);
                self.save_settings();
                self.number_changed(num);
            }
            Knob::Option(Control::Range) => {
                self.set_end(edit.end, if pages { whole } else { value });
                self.options_changed();
            }
            Knob::Option(Control::Goal) => {
                let (low, high) = Control::Goal.limits();
                let largest = s.stops(Control::Goal).last().copied().unwrap_or(high) as f64;
                let unit = match unit {
                    Some('k') => 1.0,
                    Some('g') => 1_000_000.0,
                    Some(_) => 1000.0,
                    // Without a unit, the number has the unit that the field showed. A size far too large for this file means a smaller one.
                    None => {
                        let shown = match s.goal() {
                            0..1000 => 1.0,
                            1000..1_000_000 => 1000.0,
                            _ => 1_000_000.0,
                        };
                        [1_000_000.0, 1000.0].into_iter().find(|u| *u <= shown && value * u <= largest * 10.0).unwrap_or(1.0)
                    }
                };
                s.options.goal = ((value * unit).min(high as f64).round() as u32).clamp(low, high);
                self.options_changed();
            }
            Knob::Option(control) => {
                let (low, high) = control.limits();
                let zero = whole == 0.0 && s.stops(control).contains(&0);
                s.options.set(control, if zero { 0 } else { (whole as u32).clamp(low, high) });
                // More than the file has means the original.
                s.options.set(control, s.value(control));
                self.options_changed();
            }
            Knob::Place if pages => s.chosen_place = Some(whole.clamp(1.0, last) - 1.0),
            Knob::Place if s.gif() => {
                s.studio.play(false);
                s.seek(value);
            }
            Knob::Place => s.chosen_place = Some(value.clamp(first, (last - 0.1).max(0.0))),
            Knob::Zoom => s.zoom_look(s.lens.zoom * value as f32 / s.shown_zoom().max(0.1), None),
            Knob::Extent(cut) => {
                s.set_cut(cut, value);
                self.options_changed();
            }
            // 2 is twice the speed, and so is 200.
            Knob::Dial(Dial::Speed) if value <= 30.0 => s.set_dial(Dial::Speed, value as f32 * 100.0),
            Knob::Dial(d) => s.set_dial(d, value as f32),
            Knob::Split | Knob::Pan | Knob::Ink | Knob::Pages | Knob::Options | Knob::Edge(_) | Knob::Name | Knob::Part | Knob::Preset(_) | Knob::Letters | Knob::Paper | Knob::Crop | Knob::Both(..) | Knob::Lift(_) | Knob::Join(_) | Knob::Effect(..) | Knob::Pad | Knob::Tones | Knob::Spot | Knob::Track | Knob::TrackZoom => {}
        }
    }

    /// The quality of Compress is a setting, and it changes the result too.
    fn number_changed(&mut self, num: Num) {
        if num == Num::PhotoShape && self.state.photo() {
            self.state.shape_photo();
        }
        let methods = matches!(num, Num::Quality | Num::CompressBy | Num::JpgMethod | Num::PngMethod | Num::WebpMethod | Num::VideoCodec);
        if MERGE_NUMS.contains(&num) && self.state.merge() && self.state.running.is_none() {
            self.state.outdate();
        }
        let s = &self.state;
        if s.running.is_none() && (s.studio() && studio::owns(num) || s.compress() && methods || num == Num::SideBy && s.options.side > 0 || num == Num::ConvertBy) {
            self.options_changed();
        }
    }

    fn paint_changed(&mut self, paint: Paint) {
        if MERGE_PAINTS.contains(&paint) && self.state.merge() && self.state.running.is_none() {
            self.state.outdate();
        }
        self.save_settings();
        if self.state.studio() && self.state.running.is_none() && matches!(paint, Paint::AsciiInk | Paint::AsciiBack) {
            self.options_changed();
        }
    }

    /// Moves the start or the end of the chosen part.
    fn set_end(&mut self, end: bool, value: f64) {
        let s = &mut self.state;
        let (first, last) = s.range_ends();
        let pages = s.in_pages();
        let (mut a, mut b) = s.options.range.unwrap_or((first, last));
        let least = if pages { 0.0 } else { 0.1 };
        if end {
            b = value.max(a + least).min(last);
        } else {
            a = value.min(b - least).max(first);
        }
        let now = if end { b } else { a };
        s.options.range = (a > first || b < last).then_some((a, b));
        if s.studio() {
            // The preview starts at the beginning of the part, and shows its end while the user moves that.
            return s.studio.go_to(if end { 0.999 } else { 0.0 });
        }
        // At the exact end there is no frame to show.
        let frame = if end { 0.2 } else { 0.0 };
        s.chosen_place = Some(if pages { now - 1.0 } else { (now - frame).clamp(first, (last - 0.1).max(first)) });
    }

    /// Moves what the mouse holds.
    fn slide(&mut self, lparam: LPARAM) {
        let Some((knob, r)) = self.drag else { return };
        let (x, y) = self.point(lparam);
        let s = &mut self.state;
        redraw(self.main);
        match knob {
            Knob::Ink => return s.drag_ink(x, y, shift_down()),
            Knob::Crop => return s.drag_crop((x, y)),
            Knob::Split => return s.lens.split = ((x - s.lens.shown.x) / s.lens.shown.w.max(1.0)).clamp(0.0, 1.0),
            Knob::Pan => {
                let (from, center, top) = self.pan;
                // A small tremble of the hand is still a click.
                if (s.editor.blank || s.eye.taps || s.studio.taps) && (x - from.0).hypot(y - from.1) < 4.0 {
                    return;
                }
                (s.editor.blank, s.eye.taps, s.studio.taps) = (false, false, false);
                if s.scrolls() {
                    s.lens.center.0 = center.0 - (x - from.0) / s.scroll.wide.max(1.0);
                    return s.scroll_to(top - (y - from.1));
                }
                let p = s.lens.place;
                return s.lens.center = (center.0 - (x - from.0) / p.w, center.1 - (y - from.1) / p.h);
            }
            Knob::Track => return s.drag_film(x, y),
            Knob::Join(_) | Knob::Effect(..) => return s.drag_card(x, y),
            Knob::Pad => return s.drag_pad(r, x, y),
            Knob::Tones => {
                s.held = Some((knob, 0.0));
                return s.drag_tones(r, y);
            }
            Knob::Spot => return s.drag_spot(r, x, y),
            Knob::Both(..) | Knob::Lift(_) => {
                s.held = Some((knob, 0.0));
                let part = |at: f32, from: f32, long: f32| ((at - from - art::PAD_EDGE) / (long - 2.0 * art::PAD_EDGE)).clamp(0.0, 1.0);
                let up = 1.0 - part(y, r.y, r.h);
                let nums = match knob {
                    Knob::Both(a, b) => [Some((a, part(x, r.x, r.w))), Some((b, up))],
                    Knob::Lift(num) => [Some((num, up)), None],
                    _ => [None, None],
                };
                for (num, part) in nums.into_iter().flatten() {
                    let range = num.range();
                    let value = range.min + (part * range.steps() as f32).round() as i32 * range.step;
                    // Close to the middle, the number is exactly zero.
                    s.settings.set_num(num, if value.abs() * 40 <= range.max - range.min { 0 } else { value });
                }
                return;
            }
            Knob::Paper => return s.settings.set_num(Num::PdfPaper, merge::paper_at(r, (x, y))),
            Knob::Pages => {
                s.held = Some((knob, 0.0));
                return s.settings.set_num(Num::PagesWidth, x.round() as i32);
            }
            Knob::Edge(_) | Knob::Options => {
                let mut client = RECT::default();
                unsafe {
                    let _ = GetClientRect(self.main, &mut client);
                }
                let w = client.right as f32 / scale(self.main);
                s.held = Some((knob, 0.0));
                let (num, wide) = match knob {
                    Knob::Options => (Num::OptionsWidth, w - x),
                    Knob::Edge(true) => (Num::PanelWidth, w - x),
                    _ => (Num::SideWidth, x),
                };
                return s.settings.set_num(num, wide.round() as i32);
            }
            _ => {}
        }
        // The area is 8 wider than the track on both sides.
        let part = ((x - r.x - 8.0) / (r.w - 16.0)).clamp(0.0, 1.0);
        // In the makers, the place is a point of the chosen part of the film.
        let film = s.studio.part;
        let part = if knob == Knob::Place && s.studio() && film.w > 0.0 { ((x - film.x) / film.w).clamp(0.0, 1.0) } else { part };
        // The end of a sound fades from the right side.
        let part = if knob == Knob::Dial(Dial::Fall) { 1.0 - part } else { part };
        let part = match knob {
            Knob::Num(num) if num.range().min < 0 && s.num_stops(num).is_none() => {
                let range = num.range();
                studio::hold_zero(part, -range.min as f32 / (range.max - range.min) as f32, 4.0 / (r.w - 16.0).max(80.0))
            }
            _ => part,
        };
        s.held = Some((knob, part));
        let (first, last) = s.range_ends();
        let pages = s.in_pages();
        let place = first + part as f64 * (last - first);
        let place = if pages { place.round() } else { (place * 10.0).round() / 10.0 };
        match knob {
            Knob::Num(num) => {
                let range = num.range();
                let mut value = range.min + (part * range.steps() as f32).round() as i32 * range.step;
                if let Some(stops) = s.num_stops(num) {
                    value = stops[(part * (stops.len() - 1) as f32).round() as usize];
                }
                if num == Num::Volume {
                    s.settings.set_flag(Flag::Muted, value == 0);
                }
                if num == Num::Zoom {
                    // Applied later. Now it would move the slider away from the mouse.
                    s.next_zoom = Some(value);
                } else if value != s.settings.num(num) {
                    s.settings.set_num(num, value);
                    self.apply();
                }
                self.set_volume();
            }
            Knob::Option(Control::Range) => {
                let end = s.held_end;
                self.set_end(end, place);
            }
            Knob::Option(Control::Quality) => s.options.set(Control::Quality, quality_at(part)),
            Knob::Option(control) => {
                let stops = s.stops(control);
                if stops.is_empty() {
                    return;
                }
                s.options.set(control, stops[(part * (stops.len() - 1) as f32).round() as usize]);
            }
            Knob::Place if s.studio() => s.studio.go_to(f64::from(part)),
            Knob::Place => s.chosen_place = Some(if pages { place - 1.0 } else { place.min((last - 0.1).max(0.0)) }),
            Knob::Zoom => s.zoom_look(MAX_LENS.powf(part), None),
            Knob::Extent(_) => s.slide_cut(part),
            Knob::Dial(d) => s.slide_dial(d, part),
            Knob::TrackZoom => s.show_film(part),
            Knob::Split | Knob::Pan | Knob::Ink | Knob::Pages | Knob::Options | Knob::Edge(_) | Knob::Name | Knob::Part | Knob::Preset(_) | Knob::Letters | Knob::Paper | Knob::Crop | Knob::Both(..) | Knob::Lift(_) | Knob::Join(_) | Knob::Effect(..) | Knob::Pad | Knob::Tones | Knob::Spot | Knob::Track => {}
        }
    }

    fn set_volume(&self) {
        if let Some((player, _)) = &self.player {
            player.set_volume(self.state.volume());
        }
    }

    fn end_slide(&mut self) {
        let Some((knob, _)) = self.drag.take() else { return };
        self.state.held = None;
        redraw(self.main);
        match knob {
            Knob::Num(Num::Zoom) => {
                if let Some(zoom) = self.state.next_zoom.take() {
                    self.set_zoom(zoom);
                }
            }
            Knob::Num(num) => {
                self.save_settings();
                self.number_changed(num);
            }
            Knob::Paper => {
                self.save_settings();
                self.number_changed(Num::PdfPaper);
            }
            Knob::Both(num, _) | Knob::Lift(num) => {
                self.save_settings();
                self.number_changed(num);
            }
            Knob::Ink => self.state.drop_ink(),
            Knob::Crop | Knob::Extent(_) => {
                self.state.drop_crop();
                self.options_changed();
            }
            Knob::Track => self.state.release_film(),
            Knob::Join(_) => self.state.drop_card(),
            Knob::Effect(..) => {
                if self.state.card_moves() {
                    self.stop_player();
                }
                self.state.drop_effect();
            }
            Knob::Pan if std::mem::take(&mut self.state.eye.taps) => self.state.choose_spot(self.pan.0),
            Knob::Pan if std::mem::take(&mut self.state.studio.taps) => self.state.studio.play(!self.state.studio.playing),
            // A click next to the pages or the video goes back to the files.
            Knob::Pan if std::mem::take(&mut self.state.editor.blank) => self.show_large(false),
            Knob::Dial(_) | Knob::Pad | Knob::Tones | Knob::Spot => self.state.end_dial(),
            Knob::Edge(_) | Knob::Pages | Knob::Options => self.save_settings(),
            Knob::Option(_) if self.state.options != self.old_options => self.options_changed(),
            _ => {}
        }
    }

    /// Returns true if this was the second click on a slider. Its number has the default again then.
    fn default_slide(&mut self, knob: Knob) -> bool {
        let (num, other) = match knob {
            Knob::Num(num) | Knob::Lift(num) => (num, None),
            Knob::Both(num, other) => (num, Some(other)),
            Knob::Extent(_) => (Num::PhotoShape, None),
            _ => return false,
        };
        if !studio::owns(num) || self.state.page.is_some() {
            return false;
        }
        let now = std::time::Instant::now();
        let wait = unsafe { GetDoubleClickTime() } as u128;
        if self.slide_click.replace((knob, now)).is_none_or(|(last, at)| last != knob || (now - at).as_millis() >= wait) {
            return false;
        }
        self.slide_click = None;
        if let Knob::Extent(cut) = knob {
            self.state.set_cut(cut, 100.0);
            self.options_changed();
            return true;
        }
        for num in [Some(num), other].into_iter().flatten() {
            self.state.settings.set_num(num, Settings::default().num(num));
        }
        self.save_settings();
        self.number_changed(num);
        redraw(self.main);
        true
    }

    /// The cursor over the pages of the large preview.
    fn ink_cursor(&self) -> Option<PCWSTR> {
        let s = &self.state;
        let pans = matches!(self.drag, Some((Knob::Pan, _))) || self.hover[0] == Hit::Look || self.hover[0] == Hit::Slide(Knob::Crop) && self.drag.is_none() && s.crop_pans(s.editor.mouse);
        if s.studio() && s.large && s.lens.zoom > 1.0 && pans && (!s.edits() || s.editor.tool == InkTool::Select && s.pull_way().is_none()) {
            return Some(IDC_SIZEALL);
        }
        if s.crops() && (self.hover[0] == Hit::Slide(Knob::Crop) || matches!(self.drag, Some((Knob::Crop, _)))) {
            return Some(match s.crop_grip(s.editor.mouse) {
                Some((0, 0)) => IDC_SIZEALL,
                Some((_, 0)) => IDC_SIZEWE,
                Some((0, _)) => IDC_SIZENS,
                Some((a, b)) if a == b => IDC_SIZENWSE,
                Some(_) => IDC_SIZENESW,
                None => IDC_ARROW,
            });
        }
        let track = matches!(self.drag, Some((Knob::Track, _))) || self.drag.is_none() && self.hover[0] == Hit::Slide(Knob::Track);
        if track && s.large && let Some(upright) = s.film_pulls() {
            return Some(if upright { IDC_SIZENS } else { IDC_SIZEWE });
        }
        let pulls = matches!(self.drag, Some((Knob::Ink, _)));
        if self.hover[0] == Hit::Look && s.paired() && self.drag.is_none() {
            return Some(IDC_CROSS);
        }
        if !s.edits() || !pulls && self.hover[0] != Hit::Look {
            return None;
        }
        // A grip works with every tool.
        if let Some(way) = s.pull_way() {
            return Some(match way {
                Way::Level => IDC_SIZEWE,
                Way::Upright => IDC_SIZENS,
                Way::Down => IDC_SIZENWSE,
                Way::Up => IDC_SIZENESW,
            });
        }
        match s.editor.tool {
            InkTool::Draw(Kind::Text) => Some(IDC_IBEAM),
            InkTool::Draw(_) | InkTool::Eraser => Some(IDC_CROSS),
            InkTool::Select => Some(if pulls || s.over_ink() { IDC_SIZEALL } else { IDC_ARROW }),
        }
    }

    /// Windows asks for the cursor before the mouse moves here, so its new place needs another look.
    fn show_cursor(&self) {
        if let Some(name) = self.ink_cursor() {
            unsafe {
                if let Ok(cursor) = LoadCursorW(None, name) {
                    SetCursor(Some(cursor));
                }
            }
        }
    }

    /// The mouse goes down on the large preview.
    fn press_ink(&mut self, lparam: LPARAM) -> Press {
        let (x, y) = self.point(lparam);
        // A drawing gets the time of the picture under the mouse, so the picture must stay.
        if self.state.film() && self.state.edits() {
            self.stop_player();
        }
        if self.state.edits() && !self.state.editor.film.always && matches!(self.state.editor.tool, InkTool::Draw(_)) {
            self.hold_gif();
        }
        let picked = self.state.editor.picked.is_some();
        let press = self.state.press_ink(x, y, shift_down());
        let s = &mut self.state;
        // A click plays or stops a GIF, unless it lets a drawing go.
        s.studio.taps = press == Press::Pan && s.studio() && !picked && s.lens.shown.contains(x, y) && s.stage().is_some_and(|s| s.count > 1);
        if press == Press::Held {
            self.drag = Some((Knob::Ink, Rect::default()));
        }
        self.blink();
        redraw(self.main);
        press
    }

    /// Lets the caret of a text on a page blink, starting visible.
    fn blink(&mut self) {
        if self.state.editor.typing.is_some() {
            self.state.caret = true;
            unsafe { SetTimer(Some(self.main), CARET_TIMER, GetCaretBlinkTime().clamp(200, 2000), None) };
        }
    }

    /// A GIF stops at the picture that it shows, because the next step needs its moment.
    fn hold_gif(&mut self) {
        if self.state.gif() && self.state.studio.playing {
            self.state.studio.play(false);
            let place = self.state.studio_place();
            self.state.studio.go_to(place);
        }
    }

    fn edit_ink(&mut self, what: Do) {
        if matches!(what, Do::Split | Do::CutLeft | Do::CutRight | Do::Cut | Do::Copy | Do::Paste | Do::Double | Do::Delete | Do::DropJoin | Do::Way(_)) {
            self.stop_player();
            self.hold_gif();
        }
        if self.state.sketches() {
            let step = match what {
                Do::Undo => Some(PhotoDo::Undo(false)),
                Do::Redo => Some(PhotoDo::Undo(true)),
                Do::TurnPage => Some(PhotoDo::Turn(true)),
                Do::Mirror => Some(PhotoDo::Mirror(false)),
                Do::Flip => Some(PhotoDo::Mirror(true)),
                _ => None,
            };
            if let Some(step) = step {
                self.state.finish_text();
                self.click(0, Hit::Photo(step));
                return;
            }
        }
        let flag = match what {
            Do::Pages => Flag::EditorPages,
            Do::Options => Flag::EditorOptions,
            Do::Bar => Flag::EditorTop,
            Do::Snap => Flag::EditorSnap,
            Do::Unmix(..) => {
                self.state.act_ink(what);
                return self.save_settings();
            }
            Do::Font => {
                self.state.font_for_text = true;
                return self.show_menu(MenuKind::Font);
            }
            _ => return self.state.act_ink(what),
        };
        let on = self.state.settings.on(flag);
        self.state.settings.set_flag(flag, !on);
        self.save_settings();
    }

    fn hold_slider(&mut self, knob: Knob, lparam: LPARAM) {
        self.hide_menu();
        if matches!(knob, Knob::Option(_) | Knob::Num(Num::Quality)) && self.state.running.is_some() {
            return;
        }
        if let Some(num) = match knob {
            Knob::Edge(true) => Some(Num::PanelWidth),
            Knob::Edge(false) => Some(Num::SideWidth),
            Knob::Pages => Some(Num::PagesWidth),
            Knob::Options => Some(Num::OptionsWidth),
            _ => None,
        } {
            let now = std::time::Instant::now();
            let wait = unsafe { GetDoubleClickTime() } as u128;
            if self.edge_click.replace(now).is_some_and(|last| (now - last).as_millis() < wait) {
                self.edge_click = None;
                self.state.settings.set_num(num, Settings::default().num(num));
                self.save_settings();
                return self.redraw();
            }
        }
        let hit = if knob == Knob::Pan { Hit::Look } else { Hit::Slide(knob) };
        let (x, y) = self.point(lparam);
        self.drag = self.areas[0].iter().rev().find(|a| a.1 == hit && a.0.contains(x, y)).map(|a| (knob, a.0));
        // The user looks for another moment, so the video stops there.
        if matches!(knob, Knob::Place | Knob::Track | Knob::Join(_)) || knob == Knob::Dial(Dial::Cross) {
            self.stop_player();
        }
        if matches!(knob, Knob::Place | Knob::Option(Control::Range) | Knob::Track) && self.state.studio() {
            self.state.studio.play(false);
        }
        match knob {
            Knob::Track => {
                self.state.press_film(x, y);
                return redraw(self.main);
            }
            Knob::Join(kind) => return self.state.press_card(kind, x, y),
            Knob::Effect(look, kind) => return self.state.press_effect(look, kind, x, y),
            Knob::Pad => {
                if let Some((_, r)) = self.drag {
                    self.state.press_pad(r, x, y);
                }
            }
            Knob::Tones => {
                if let Some((_, r)) = self.drag {
                    self.state.press_tones(r, x);
                }
            }
            _ => {}
        }
        self.old_options = self.state.options;
        self.pan = (self.point(lparam), self.state.lens.center, self.state.scroll.at);
        self.state.held_end = false;
        if knob == Knob::Split {
            self.state.held = Some((knob, 0.0));
        }
        if let (Knob::Option(Control::Range), Some((_, r))) = (knob, self.drag) {
            // The mouse takes the nearest handle.
            let (first, last) = self.state.range_ends();
            let (a, b) = self.state.options.range.unwrap_or((first, last));
            let at = first + ((self.point(lparam).0 - r.x - 8.0) / (r.w - 16.0)) as f64 * (last - first);
            self.state.held_end = if a == b { at > a } else { (at - a).abs() > (at - b).abs() };
        }
        self.slide(lparam);
    }

    /// Posted, because Windows sends more messages that need the state.
    fn window_command(&self, command: u32) {
        unsafe {
            let _ = PostMessageW(Some(self.main), WM_SYSCOMMAND, WPARAM(command as usize), LPARAM(0));
        }
    }

    fn click(&mut self, window: usize, hit: Hit) -> Option<Later> {
        let open = self.state.menu.as_ref().map(|m| m.kind);
        self.hide_tip();
        if window == 0 {
            self.hide_menu();
        }
        // Only two clicks in a row on the same button count.
        let sure = self.state.confirm.take();
        match hit {
            Hit::None => {}
            Hit::Close => return Some(Later::Close),
            Hit::Minimize => self.window_command(SC_MINIMIZE),
            Hit::Maximize => {
                let maximized = unsafe { IsZoomed(self.main).as_bool() };
                self.window_command(if maximized { SC_RESTORE } else { SC_MAXIMIZE });
            }
            // A click on an open menu's button closes it.
            Hit::Source if open != Some(MenuKind::Source) => self.show_menu(MenuKind::Source),
            Hit::Target if open != Some(MenuKind::Target) => self.show_menu(MenuKind::Target),
            Hit::Fonts if open != Some(MenuKind::Font) => {
                self.state.font_for_text = false;
                self.show_menu(MenuKind::Font);
            }
            Hit::Source | Hit::Target | Hit::Fonts => {}
            Hit::Tool(tool) => self.open_tool(tool),
            Hit::Turn(i) if self.state.running.is_none() => {
                if let Some(file) = self.state.files.get(i).cloned() {
                    let turn = &mut self.state.parts.entry(file).or_default().1;
                    *turn = (*turn + 1) % 4;
                    self.state.outdate();
                    // The preview goes to the file that turned.
                    self.state.select(i);
                }
            }
            Hit::ResetOptions if self.state.running.is_none() => {
                self.state.reset_options();
                self.save_settings();
                if !self.state.merge() {
                    self.options_changed();
                }
            }
            Hit::ResetGroup(group) if self.state.running.is_none() => {
                self.state.reset_group(group);
                self.save_settings();
                if !self.state.merge() {
                    self.options_changed();
                }
            }
            Hit::Turn(_) | Hit::ResetOptions | Hit::ResetGroup(_) => {}
            Hit::Preset(what) => self.preset_action(what, open == Some(MenuKind::Preset) && window == 0),
            Hit::Do(Do::Font) if open == Some(MenuKind::Font) => {}
            Hit::Do(Do::Mix) => return Some(Later::MixInk),
            Hit::Do(Do::MixOwn) if self.state.running.is_none() => return Some(Later::MixOwn),
            Hit::Do(what) => self.edit_ink(what),
            Hit::Thumb(page) => self.state.chosen_place = Some(page as f64),
            Hit::ShowResult(on) => self.state.show_result = on,
            Hit::Group(group) => self.state.fold_card(group),
            Hit::Fold(tool) => {
                let flag = state::fold_flag(tool)?;
                let on = self.state.settings.on(flag);
                self.state.settings.set_flag(flag, !on);
                self.save_settings();
            }
            Hit::ClearTool(tool) => self.state.forget_tool(tool),
            Hit::Settings(page) => self.open_page(page),
            Hit::CloseSettings => self.state.page = None,
            Hit::Modal | Hit::Look | Hit::Off(_) => {}
            Hit::File(i) => self.select_file(i),
            Hit::Edit(knob, end) => self.start_edit(knob, end),
            Hit::Rename(i) => {
                self.select_file(i);
                self.start_edit(Knob::Name, false);
            }
            Hit::LookMenu(on) => self.state.look_menu = on,
            Hit::Record(action) => self.state.recording = Some(action).filter(|a| self.state.recording != Some(*a)),
            Hit::LookZoom(step) => self.zoom_look(step),
            Hit::Forget(i) => self.state.forget(i),
            Hit::Find => self.find(self.state.find.text.clone()),
            Hit::FindClear => self.find(String::new()),
            Hit::Found(i) => self.open_found(i),
            Hit::New => self.new_conversion(),
            Hit::Large(on) => self.show_large(on),
            Hit::Options => {
                self.state.settings.set_flag(Flag::EditorOptions, true);
                self.show_large(true);
            }
            Hit::Play if self.state.studio() && !self.state.large => self.show_large(true),
            Hit::Play if self.state.studio() => self.state.studio.play(!self.state.studio.playing),
            Hit::Original(on) => self.state.studio.original = on,
            Hit::StudioTab(i) => self.state.open_tab(i),
            Hit::Photo(what) if self.state.running.is_none() => {
                if self.state.act_photo(what) {
                    self.state.studio.original = false;
                    // A step back is no new step.
                    self.options_changed();
                    if what == PhotoDo::All {
                        self.state.status = Status::Done(format!("All {} files have this light and these colors", self.state.files.len()));
                    }
                }
            }
            Hit::Photo(_) => {}
            Hit::Kind(kind) => self.state.studio.kind = kind,
            Hit::Sample(i) => {
                self.state.take_sample(i);
                self.state.studio.original = false;
                self.save_settings();
                if self.state.running.is_none() {
                    self.options_changed();
                }
            }
            Hit::Play if self.player.is_some() => {
                self.stop_player();
            }
            Hit::Play => self.play(),
            Hit::Mute => {
                let set = &mut self.state.settings;
                let silent = set.on(Flag::Muted) || set.num(Num::Volume) == 0;
                set.set_flag(Flag::Muted, !silent);
                if silent && set.num(Num::Volume) == 0 {
                    set.set_num(Num::Volume, Settings::default().num(Num::Volume));
                }
                self.save_settings();
                self.set_volume();
            }
            Hit::Hear(after) => {
                self.state.hear_after = after;
                if let Some((player, _)) = &self.player {
                    player.set_after(after);
                }
            }
            Hit::Side(i) => {
                self.state.side = Some(i);
                return Some(Later::PickFiles(None));
            }
            Hit::Swap if self.state.paired() => {
                let (split, zoom, center) = (self.state.lens.split, self.state.lens.zoom, self.state.lens.center);
                let place = self.state.chosen_place;
                let (shows, strength) = (self.state.eye.shows, self.state.eye.strength);
                let files = self.state.files.iter().rev().cloned().collect();
                self.stop_player();
                self.state.set_files(files);
                // Both files stay at the same spot and moment.
                (self.state.lens.split, self.state.lens.zoom, self.state.lens.center) = (split, zoom, center);
                self.state.chosen_place = place;
                (self.state.eye.shows, self.state.eye.strength) = (shows, strength);
            }
            Hit::Swap => {}
            Hit::Differences(on) => {
                // A film has to stand still for this.
                if on {
                    self.stop_player();
                }
                self.state.eye.shows = on;
            }
            Hit::Strength(i) => self.state.eye.strength = i,
            Hit::DropSpot => self.state.eye.spot = None,
            Hit::CopyColor(i) => {
                if let Some(color) = self.state.spot_colors().and_then(|s| s[i]) {
                    copy_text(self.main, &compare::hex(color));
                    self.state.eye.copied = Some(i);
                }
            }
            Hit::Step(step) => self.step_file(step),
            Hit::Recent(i) => {
                let path = self.state.recent.get(i).map(|r| r.path.clone())?;
                if path.exists() {
                    return Some(Later::Reveal(path));
                }
                self.state.status = Status::Failed("That file was moved or deleted".into());
            }
            Hit::OpenFolder => {
                let recent = || self.state.recent.first().and_then(|r| r.path.parent());
                let folder = self.state.out_folder().or_else(recent).map(PathBuf::from);
                let home = || std::env::var_os("USERPROFILE").map(PathBuf::from);
                return folder.or_else(home).map(Later::OpenFolder);
            }
            Hit::RemoveFile(i) => {
                self.state.remove_file(i);
                self.guess_soon();
            }
            Hit::AddFiles if self.state.running.is_none() => return Some(Later::PickFiles(None)),
            Hit::AddFiles => {}
            Hit::ClearFiles => {
                self.state.set_files(vec![]);
                self.state.saved = Default::default();
                self.guess_soon();
            }
            Hit::Start => self.start(),
            Hit::Stop => self.stop(),
            Hit::Format(id) => {
                let format = crate::formats::by_name(id);
                match format.filter(|f| self.state.target != Some(*f)) {
                    Some(format) => self.set_target(format),
                    None => self.state.target = None,
                }
            }
            Hit::Wish(goal) => {
                self.state.wish = goal;
                self.state.settings.set_num(Num::CompressBy, (goal > 0) as i32);
                self.save_settings();
            }
            Hit::Reveal => {
                let path = self.state.last_saved().cloned()?;
                if path.exists() {
                    return Some(Later::Reveal(path));
                }
                self.state.status = Status::Failed("That file was moved or deleted".into());
            }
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
                self.state.settings.set_flag(Flag::Lossless, on);
                self.save_settings();
            }
            Hit::Toggle(flag) => {
                let mut on = !self.state.settings.on(flag);
                let mut client = RECT::default();
                unsafe {
                    let _ = GetClientRect(self.main, &mut client);
                }
                // In a narrow window the two sides take turns.
                let narrow = (client.right as f32) < view::BOTH * scale(self.main);
                if flag == Flag::Sidebar && narrow && self.state.side_w == 0.0 {
                    on = true;
                    self.state.settings.set_flag(Flag::Panel, false);
                }
                self.state.settings.set_flag(flag, on);
                if let Some(tool) = self.state.next_tool() {
                    self.open_tool(tool);
                }
                if flag == Flag::Remember {
                    save_recent(if on { &self.state.recent } else { &[] });
                }
                self.save_settings();
                if (MERGE_FLAGS.contains(&flag) || flag == Flag::Strip) && self.state.merge() && self.state.running.is_none() {
                    self.state.outdate();
                }
                let own = studio::GIF_FLAGS.contains(&flag) || studio::ASCII_FLAGS.contains(&flag);
                if self.state.studio() && own && self.state.running.is_none() {
                    self.options_changed();
                }
                if flag == Flag::Strip && !self.state.merge() && self.state.running.is_none() {
                    self.options_changed();
                } else if matches!(flag, Flag::Strip | Flag::Panel) && self.state.last.is_none() {
                    self.guess_soon();
                }
            }
            Hit::Set(Num::CompressBy | Num::ConvertBy | Num::SideBy | Num::JpgMethod | Num::PngMethod | Num::WebpMethod | Num::VideoCodec, _)
                if self.state.running.is_some() => {}
            Hit::Set(num, value) => {
                self.state.settings.set_num(num, value);
                if num == Num::Office && self.state.target.is_some_and(|t| !self.state.fits(t)) {
                    self.state.target = None;
                }
                self.save_settings();
                self.number_changed(num);
                if num == Num::Background && value == 1 && self.state.settings.image.is_none() {
                    return Some(Later::PickImage);
                }
            }
            // The mouse handler moves sliders.
            Hit::Slide(_) => {}
            Hit::Paint(paint, color) => {
                self.state.settings.set_paint(paint, color);
                self.paint_changed(paint);
            }
            Hit::PickPaint(paint) => return Some(Later::PickPaint(paint)),
            Hit::PickImage => return Some(Later::PickImage),
            Hit::SaveBeside(tool) => {
                *self.state.settings.dir_mut(tool) = None;
                self.save_settings();
            }
            Hit::SaveFolder(tool) => return Some(Later::PickFolder(tool)),
            Hit::AddFolder => return Some(Later::PickFolder(self.state.tool)),
            // The mouse handler picks and moves folders.
            Hit::Folder(_) => {}
            Hit::SkipPart(part) => {
                self.state.skipped[part as usize] = true;
                self.state.tasks[part as usize] = Task::Idle;
            }
            Hit::InstallPart(part) => self.start_part(part, false),
            Hit::StopPart(part) => {
                if let Task::Working { cancel, .. } = &self.state.tasks[part as usize] {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            Hit::RemovePart(part) => {
                if self.state.running.is_some() {
                    self.state.status = Status::Failed("Wait until the files are ready".into());
                } else if sure == Some(Confirm::Part(part)) {
                    self.start_part(part, true);
                } else {
                    self.state.confirm = Some(Confirm::Part(part));
                }
            }
            Hit::HideNote => {
                self.state.settings.set_flag(Flag::ProgramsNote, false);
                self.save_settings();
            }
            Hit::Uninstall => {
                if self.busy() {
                    self.state.page = None;
                    self.state.status = Status::Failed("Wait until the current work ends, then uninstall".into());
                } else {
                    return std::env::current_exe().ok().map(|exe| Later::Switch(exe, "--uninstall"));
                }
            }
            Hit::SetupToggle(i) => {
                if let Some(on) = self.state.setup.as_mut().and_then(|s| s.items.get_mut(i)?.on.as_mut()) {
                    *on = !*on;
                }
            }
            Hit::SetupFolder => return Some(Later::PickInstallFolder),
            Hit::SetupGo => {
                let later = self.setup_go();
                self.redraw();
                return later;
            }
            Hit::SetupStop => self.stop_all(),
            Hit::ClearRecent => {
                self.state.recent.clear();
                save_recent(&[]);
            }
            Hit::ResetAll => {
                if self.state.running.is_some() {
                    self.state.status = Status::Failed("Wait until the files are ready".into());
                } else if sure == Some(Confirm::Reset) {
                    self.state.reset_all();
                    self.restored();
                    // This also saves the settings and applies them.
                    self.set_zoom(100);
                } else {
                    self.state.confirm = Some(Confirm::Reset);
                }
            }
            Hit::DeletePresets => {
                if sure == Some(Confirm::Presets) {
                    self.state.delete_presets();
                    self.save_settings();
                } else {
                    self.state.confirm = Some(Confirm::Presets);
                }
            }
            Hit::Restore => {
                self.state.restore(self.state.page.unwrap_or(0));
                self.restored();
                self.save_settings();
            }
        }
        self.redraw();
        None
    }

    /// Does what the settings with their first values need: the saved recent list goes, and the results are old.
    fn restored(&mut self) {
        if !self.state.settings.on(Flag::Remember) {
            save_recent(&[]);
        }
        if self.state.running.is_none() {
            if self.state.target.is_some_and(|t| !self.state.fits(t)) {
                self.state.target = None;
            }
            if self.state.merge() {
                self.state.outdate();
            }
        }
        self.number_changed(Num::Quality);
    }

    fn save_settings(&mut self) {
        self.state.settings.save();
        self.state.edit_menu(|_| {});
        self.apply();
    }

    fn new_conversion(&mut self) {
        if self.state.running.is_none() {
            self.show_large(false);
            self.state.set_files(vec![]);
            self.state.target = None;
            self.state.options = Options::default();
            self.guess_soon();
        }
    }

    fn key(&mut self, key: VIRTUAL_KEY) -> Option<Later> {
        if self.state.setup.is_some() {
            return match key {
                VK_RETURN => self.click(0, Hit::SetupGo),
                VK_ESCAPE if !self.busy() => Some(Later::Close),
                _ => None,
            };
        }
        if matches!(key, VK_CONTROL | VK_SHIFT | VK_MENU | VK_LWIN | VK_RWIN | VK_CAPITAL) {
            return None;
        }
        let pressed = combo(key);
        self.state.find.skip = self.state.recording.is_some() || self.state.page.is_none();
        if let Some(action) = self.state.recording {
            self.record(action, pressed);
            return None;
        }
        self.state.editor.skip_enter = key == VK_RETURN && (self.state.edit.is_some() || self.state.menu.is_some());
        if self.state.edit.is_some() {
            match key {
                VK_RETURN | VK_TAB => self.commit_edit(),
                // Keeps the old text, so that the next letters go behind it.
                VK_RIGHT | VK_END => {
                    self.state.edit.iter_mut().for_each(|e| e.fresh = false);
                    self.redraw();
                }
                VK_ESCAPE => {
                    self.state.edit = None;
                    self.redraw();
                }
                _ => {}
            }
            return None;
        }
        if key == VK_ESCAPE && self.state.look_menu && self.state.menu.is_none() && self.state.page.is_none() {
            self.state.look_menu = false;
            self.redraw();
            return None;
        }
        let writes = self.state.editor.typing.is_some() && self.state.menu.is_none();
        if writes {
            self.text_key(key, pressed);
            return None;
        }
        if self.state.edits() && self.state.menu.is_none() && self.state.page.is_none() && self.editor_key(key, pressed) {
            redraw(self.main);
            return None;
        }
        if self.state.large && !self.state.merge() && self.state.menu.is_none() && self.state.page.is_none() && !pressed.ctrl && !pressed.alt {
            match key {
                VK_OEM_PLUS | VK_ADD => self.zoom_look(1),
                VK_OEM_MINUS | VK_SUBTRACT => self.zoom_look(-1),
                VK_0 | VK_NUMPAD0 => self.zoom_look(0),
                _ => {}
            }
        }
        if self.state.sketches() && self.state.menu.is_none() && self.state.page.is_none() {
            let ctrl = pressed.ctrl && !pressed.alt;
            match key {
                VK_Z if ctrl => return self.click(0, Hit::Photo(PhotoDo::Undo(pressed.shift))),
                VK_Y if ctrl => return self.click(0, Hit::Photo(PhotoDo::Undo(true))),
                VK_RETURN if self.state.crops() => return self.click(0, Hit::StudioTab(0)),
                _ => {}
            }
        }
        let (found, row) = self.state.settings.keys.find(pressed).map_or((None, 0), |(a, row)| (Some(a), row));
        let bare = !pressed.ctrl && !pressed.alt;
        if self.state.menu.is_some() {
            let chosen = self.state.menu.as_ref().map_or(0, |m| m.selected);
            let back = Combo { shift: false, ..pressed };
            let tab = |c| self.state.settings.keys.find(c).is_some_and(|f| f.0 == Action::NextTab);
            match key {
                VK_ESCAPE => self.hide_menu(),
                VK_RETURN => return self.choose(chosen),
                VK_UP | VK_DOWN if self.state.menu.as_ref().is_some_and(|m| m.kind == MenuKind::Track) => {
                    // Lines and actions that are not possible are skipped.
                    let rows = self.state.track_rows();
                    let can = |i: &usize| matches!(rows[*i], Some((.., true)));
                    let next = if key == VK_UP { (0..chosen.min(rows.len())).rev().find(can) } else { (chosen.wrapping_add(1)..rows.len()).find(can) };
                    if let Some(next) = next {
                        self.state.edit_menu(|m| m.selected = next);
                        redraw(self.popup);
                    }
                }
                VK_UP | VK_DOWN => {
                    self.state.edit_menu(|m| m.selected = if key == VK_UP { chosen.saturating_sub(1) } else { chosen + 1 });
                    self.state.keep_visible();
                    redraw(self.popup);
                }
                _ if tab(pressed) => return self.next_tab(false),
                _ if tab(back) => return self.next_tab(true),
                _ if found == Some(Action::PickRow) => return self.choose(row),
                // Keys without Ctrl or Alt type into the search field.
                _ if !bare || (0x70..=0x87).contains(&key.0) => return self.act(found?),
                _ => {}
            }
            return None;
        }
        match key {
            VK_ESCAPE if self.state.page.is_some() && !self.state.find.text.is_empty() => self.find(String::new()),
            VK_ESCAPE if self.state.page.is_some() => {
                self.state.page = None;
                self.redraw();
            }
            VK_ESCAPE if self.state.large => self.show_large(false),
            VK_UP | VK_DOWN if self.state.page.is_some() && !self.state.find.text.is_empty() => {
                let last = view::find_rows(&self.state).len().saturating_sub(1);
                let find = &mut self.state.find;
                find.selected = if key == VK_UP { find.selected.saturating_sub(1) } else { (find.selected + 1).min(last) };
                let top = find.selected as f32 * view::FOUND;
                find.scroll = find.scroll.clamp((top + view::FOUND - find.height).max(0.0), top);
                self.redraw();
            }
            VK_RETURN if self.state.page.is_some() && !self.state.find.text.is_empty() => {
                self.open_found(self.state.find.selected);
            }
            VK_UP | VK_DOWN if self.state.page.is_some() => {
                let count = view::PAGES.len();
                let step = if key == VK_UP { count - 1 } else { 1 };
                self.open_page((self.state.page.unwrap_or(0) + step) % count);
            }
            // Keys without Ctrl or Alt type into the search field of the settings.
            _ if self.state.page.is_some() && bare && !(0x70..=0x87).contains(&key.0) => {}
            _ if found.is_some() => return self.act(found?),
            // As in Explorer.
            VK_F2 if bare && self.state.page.is_none() && !self.state.compare() => self.start_edit(Knob::Name, false),
            VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT | VK_HOME | VK_END if self.state.large && self.state.scrolls() => {
                let page = self.state.scroll.area.h * 0.9;
                match key {
                    VK_UP => self.roll(Roll::Pages, -60.0, true),
                    VK_DOWN => self.roll(Roll::Pages, 60.0, true),
                    VK_PRIOR => self.roll(Roll::Pages, -page, true),
                    VK_NEXT => self.roll(Roll::Pages, page, true),
                    VK_HOME => self.roll(Roll::Pages, f32::MIN, false),
                    _ => self.roll(Roll::Pages, f32::MAX, false),
                }
                self.redraw();
            }
            _ if bare && (self.state.edits() && !self.state.tape() || self.state.crops()) && editor::TOOLS.iter().any(|t| t.1 as u16 == key.0) => {
                self.state.pick_tool(editor::TOOLS.into_iter().find(|t| t.1 as u16 == key.0)?.0);
                self.redraw();
            }
            VK_OEM_PLUS | VK_ADD if self.state.looks() => self.zoom_look(1),
            VK_OEM_MINUS | VK_SUBTRACT if self.state.looks() => self.zoom_look(-1),
            VK_0 | VK_NUMPAD0 if self.state.looks() => self.zoom_look(0),
            _ => {}
        }
        None
    }

    /// A key while the user writes on a page. Letters arrive in `type_char`.
    fn text_key(&mut self, key: VIRTUAL_KEY, pressed: Combo) {
        let s = &mut self.state;
        let ctrl = pressed.ctrl && !pressed.alt;
        let way = match key {
            VK_LEFT if ctrl => Some(Move::WordLeft),
            VK_RIGHT if ctrl => Some(Move::WordRight),
            VK_HOME if ctrl => Some(Move::Start),
            VK_END if ctrl => Some(Move::Last),
            VK_LEFT => Some(Move::Left),
            VK_RIGHT => Some(Move::Right),
            VK_UP => Some(Move::Up),
            VK_DOWN => Some(Move::Down),
            VK_HOME => Some(Move::Home),
            VK_END => Some(Move::End),
            _ => None,
        };
        match key {
            _ if way.is_some() => s.move_caret(way.unwrap_or(Move::Left), pressed.shift),
            VK_ESCAPE => s.finish_text(),
            VK_DELETE => s.delete_text(if ctrl { Move::WordRight } else { Move::Right }),
            VK_A if ctrl => s.choose_all_text(),
            VK_B if ctrl => s.act_ink(Do::Bold),
            VK_I if ctrl => s.act_ink(Do::Italic),
            VK_U if ctrl => s.act_ink(Do::Under),
            VK_Z if ctrl => return self.edit_ink(Do::Undo),
            VK_C | VK_X if ctrl => {
                let Some(text) = s.editor.can_copy() else { return };
                if key == VK_X {
                    s.insert_text("");
                }
                copy_text(self.main, &text);
            }
            VK_V if ctrl => {
                let text = clipboard_text(self.main).replace("\r\n", "\n");
                let text: String = text.chars().filter(|c| *c == '\n' || !c.is_control()).take(5000).collect();
                s.insert_text(&text);
            }
            _ => return,
        }
        self.blink();
        redraw(self.main);
    }

    /// A key for the drawings. Returns false if it does something else.
    fn editor_key(&mut self, key: VIRTUAL_KEY, pressed: Combo) -> bool {
        let s = &mut self.state;
        let ctrl = pressed.ctrl && !pressed.alt;
        let picked = s.editor.picked.is_some();
        let film = s.lined();
        let step = if pressed.shift { 10.0 } else { 1.0 };
        match key {
            VK_Z if ctrl => self.edit_ink(if pressed.shift { Do::Redo } else { Do::Undo }),
            VK_Y if ctrl => self.edit_ink(Do::Redo),
            VK_ESCAPE if picked => s.editor.picked = None,
            VK_ESCAPE if s.editor.tool != InkTool::Select => s.pick_tool(InkTool::Select),
            // The button that starts is not here, so a second Enter after a number must not start the work.
            VK_RETURN if !ctrl && !pressed.alt => {}
            VK_S if ctrl || pressed.alt => return false,
            VK_S if film => {
                self.edit_ink(Do::Split);
            }
            VK_SPACE if film && !ctrl && !pressed.alt && !pressed.shift => _ = self.click(0, Hit::Play),
            VK_B if film && ctrl => self.edit_ink(Do::Split),
            VK_Q if film && !ctrl && !pressed.alt => self.edit_ink(Do::CutLeft),
            VK_W if film && !ctrl && !pressed.alt => self.edit_ink(Do::CutRight),
            VK_N if film && !ctrl && !pressed.alt => self.edit_ink(Do::Snap),
            VK_Z if film && pressed.shift && !pressed.alt => self.edit_ink(Do::WholeFilm),
            VK_D if ctrl && (film || picked) => self.edit_ink(Do::Double),
            VK_C if ctrl && (film || picked) => self.edit_ink(Do::Copy),
            // Without a chosen thing, Cut must not take the clip that only shows now.
            VK_X if ctrl && (picked || film && s.editor.film.clip.is_some()) => self.edit_ink(Do::Cut),
            VK_V if ctrl && s.can_paste() => self.edit_ink(Do::Paste),
            VK_ESCAPE if film && s.editor.film.clip.is_some() => s.editor.film.clip = None,
            VK_ESCAPE if s.joint_now().is_some() => s.editor.film.joint = None,
            VK_DELETE | VK_BACK if film && !picked => {
                let joint = s.joint_now().is_some();
                if joint || s.editor.film.clip.is_some() {
                    self.stop_player();
                    if joint { self.state.drop_joint() } else { self.state.drop_clip() }
                }
            }
            VK_LEFT | VK_RIGHT if film && !picked && !ctrl && !pressed.alt => {
                let by = if key == VK_LEFT { -1.0 } else { 1.0 };
                self.stop_player();
                self.hold_gif();
                let s = &mut self.state;
                if pressed.shift { s.seek(s.place() + by) } else { s.step_frame(by) }
            }
            VK_HOME | VK_END if film && !ctrl => {
                self.stop_player();
                self.hold_gif();
                self.state.seek(if key == VK_HOME { 0.0 } else { f64::MAX });
            }
            // Without a drawing, these keys must not take a file off the list.
            VK_DELETE | VK_BACK => s.remove_ink(),
            VK_LEFT if picked => s.nudge_ink(-step, 0.0),
            VK_RIGHT if picked => s.nudge_ink(step, 0.0),
            VK_UP if picked => s.nudge_ink(0.0, -step),
            VK_DOWN if picked => s.nudge_ink(0.0, step),
            _ => return false,
        }
        true
    }

    /// Runs a shortcut.
    fn act(&mut self, action: Action) -> Option<Later> {
        let (free, idle) = (self.state.page.is_none(), self.state.running.is_none());
        match action {
            Action::ChooseFiles if idle => {
                self.hide_menu();
                return Some(Later::PickFiles(None));
            }
            Action::ToolConvert => self.open_tool(Tool::Convert),
            Action::ToolCompress => self.open_tool(Tool::Compress),
            Action::ToolCompare => self.open_tool(Tool::Compare),
            Action::ToolGif => self.open_tool(Tool::Gif),
            Action::ToolAscii => self.open_tool(Tool::Ascii),
            Action::ToolPdf => self.open_tool(Tool::Pdf),
            Action::ToolPhoto => self.open_tool(Tool::Photo),
            Action::ToolVideo => self.open_tool(Tool::Video),
            Action::ToolAudio => self.open_tool(Tool::Audio),
            Action::MoveEarlier if free && idle && self.state.merge() => {
                self.state.move_file(self.state.selected, false);
                self.redraw();
            }
            Action::MoveLater if free && idle && self.state.merge() => {
                self.state.move_file(self.state.selected, true);
                self.redraw();
            }
            Action::ChooseTarget if self.state.tool == Tool::Convert || self.state.merge() => self.show_menu(MenuKind::Target),
            Action::Convert if free => self.start(),
            Action::Cancel => self.stop(),
            Action::Play if free => return self.click(0, Hit::Play),
            // Here the preview is open already, so the space bar plays.
            Action::Preview if free && self.state.compare() && self.state.play_length() > 0.0 => return self.click(0, Hit::Play),
            Action::Preview if free => self.show_large(!self.state.large),
            Action::Previous if free => self.step_file(-1),
            Action::Next if free => self.step_file(1),
            Action::Remove if free && idle => return self.click(0, Hit::RemoveFile(self.state.selected)),
            Action::New => return self.click(0, Hit::New),
            Action::Settings => self.open_page(0),
            Action::Sidebar => return self.click(0, Hit::Toggle(Flag::Sidebar)),
            Action::Details => return self.click(0, Hit::Toggle(Flag::Panel)),
            Action::ZoomIn => self.zoom(1),
            Action::ZoomOut => self.zoom(-1),
            Action::ZoomReset => self.zoom(0),
            _ => {}
        }
        None
    }

    /// Gives the pressed keys to an action.
    fn record(&mut self, action: Action, pressed: Combo) {
        let escape = pressed.key == VK_ESCAPE.0 && !pressed.ctrl && !pressed.alt && !pressed.shift;
        if escape && action != Action::Cancel {
            self.state.recording = None;
            return redraw(self.main);
        }
        match self.state.settings.keys.set(action, pressed) {
            Ok(lost) => {
                self.state.recording = None;
                self.state.key_note = lost.map(|title| (action, format!("Taken from: {title}")));
                self.save_settings();
            }
            Err(problem) => self.state.key_note = Some((action, problem.into())),
        }
        redraw(self.main);
    }

    /// Goes to the next category of the menu that has formats.
    fn next_tab(&mut self, back: bool) -> Option<Later> {
        let menu = self.state.menu.as_ref().filter(|m| !matches!(m.kind, MenuKind::Font | MenuKind::Folder | MenuKind::Preset | MenuKind::Track))?;
        let count = 1 + crate::formats::Cat::ALL.len();
        let step = if back { count - 1 } else { 1 };
        let next = (1..=count).map(|n| (menu.tab + n * step) % count).find(|t| !self.state.rows_of(menu, *t).is_empty())?;
        self.click(1, Hit::Tab(next))
    }

    fn type_char(&mut self, c: char) {
        if self.state.editor.typing.is_some() && self.state.edit.is_none() && self.state.menu.is_none() {
            match c {
                '\u{8}' => self.state.delete_text(Move::Left),
                '\u{7F}' => self.state.delete_text(Move::WordLeft),
                '\r' if std::mem::take(&mut self.state.editor.skip_enter) => return,
                '\r' => self.state.insert_text("\n"),
                c if !c.is_control() => self.state.insert_text(c.encode_utf8(&mut [0; 4])),
                _ => return,
            }
            self.blink();
            return redraw(self.main);
        }
        if c == '\u{16}' && self.state.edit.is_some() {
            // Ctrl+V types the text on the clipboard.
            return clipboard_text(self.main).chars().filter(|c| !c.is_control()).for_each(|c| self.type_char(c));
        }
        if let Some(edit) = &mut self.state.edit {
            let size = edit.knob == Knob::Option(Control::Goal) && "kKmMgGbB".contains(c);
            let (known, longest) = match edit.knob {
                // Windows does not allow these in a name.
                Knob::Name => (!c.is_control() && !r#"<>:"/\|?*"#.contains(c), 120),
                Knob::Preset(_) => (!c.is_control() && c != '|', presets::LONGEST),
                Knob::Letters => (!c.is_control(), 100),
                Knob::Part => (c.is_ascii_digit() || ",;- ".contains(c), 60),
                // Only some numbers can be below zero.
                Knob::Num(num) if c == '-' && num.range().min < 0 => (edit.fresh || edit.text.is_empty(), 9),
                Knob::Dial(_) if c == '-' => (edit.fresh || edit.text.is_empty(), 9),
                _ => (c.is_ascii_digit() || ".,:".contains(c) || size, 9),
            };
            // Ctrl+Backspace deletes everything.
            if c == '\u{7F}' {
                edit.text.clear();
            }
            if c != '\u{8}' && !known {
                return redraw(self.main);
            }
            if std::mem::take(&mut edit.fresh) {
                edit.text.clear();
            }
            if c == '\u{8}' {
                edit.text.pop();
            } else if edit.text.chars().count() < longest {
                edit.text.push(c);
            }
            match edit.knob {
                Knob::Letters => self.state.settings.letters = edit.text.clone(),
                _ => {}
            }
            self.state.caret = true;
            return self.redraw();
        }
        if c.is_control() && c != '\u{8}' {
            return;
        }
        if self.state.menu.is_none() {
            let find = &self.state.find;
            // A space alone finds nothing.
            if self.state.page.is_some() && !find.skip && !(find.text.is_empty() && c.is_whitespace()) {
                let mut text = find.text.clone();
                if c == '\u{8}' {
                    text.pop();
                } else if text.chars().count() < 24 {
                    text.push(c);
                }
                self.find(text);
            }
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
        self.state.finish_text();
        let Some(plan) = self.plan().filter(|_| self.state.can_start()) else { return };
        self.guess.1.store(true, Ordering::Relaxed);
        self.guess.0 += 1;
        let to = plan.to;
        // Files of a mixed selection that already have the target format need no work.
        let state = &mut self.state;
        let merge = state.merge();
        state.batch = (0..state.files.len()).filter(|i| merge || to.is_none() || detect(&state.files[*i]) != to).collect();
        state.marks.fill(Mark::Waiting);
        state.last = None;
        state.made.fill(None);
        state.new_sizes.fill(0);
        state.after = None;
        state.full[1] = None;
        let before = state.batch.iter().filter_map(|i| state.sizes.get(*i)).sum();
        let (items, name) = (if merge { state.drawn_items() } else { vec![] }, state.name.clone());
        self.drafts.stop();
        // After the merge the preview is drawn again, in case this stopped it.
        self.drafted = None;
        self.draft_from = self.draft_id + 1;
        let files: Vec<PathBuf> = state.batch.iter().map(|i| state.files[*i].clone()).collect();
        let edits = if state.sketches() { state.photo_edits() } else { vec![] };
        let studio = state.studio().then(|| (engine::studio::Order { edits, ..state.studio_order() }, state.names.clone()));
        let total = if merge { 1 } else { files.len() };
        let cancel = Arc::new(AtomicBool::new(false));
        self.state.running = Some(cancel.clone());
        self.state.results.clear();
        self.state.failures.clear();
        self.state.notes.clear();
        self.state.took = None;
        self.state.status = Status::Working { done: 0, total, progress: 0.0 };
        self.started = std::time::Instant::now();
        self.before = before;
        let window = self.main.0 as usize;
        std::thread::spawn(move || {
            let post = |m: u32, w: usize, l: isize| unsafe {
                PostMessageW(Some(HWND(window as _)), m, WPARAM(w), LPARAM(l)).is_ok()
            };
            let shown = AtomicU32::new(0);
            if merge {
                let progress = |p: f32| {
                    let p = (p.clamp(0.0, 1.0) * 200.0) as u32;
                    if shown.swap(p, Ordering::Relaxed) != p {
                        post(WM_PROGRESS, p as usize * 5, 0);
                    }
                };
                let done = Event::Done(0, engine::merge::merge(&items, &name, &plan, &cancel, &progress));
                let raw = Box::into_raw(Box::new(done));
                if !post(WM_FILE_DONE, 0, raw as isize) {
                    drop(unsafe { Box::from_raw(raw) });
                }
                post(WM_BATCH_DONE, 0, 0);
                return;
            }
            let tell = |event| match event {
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
            };
            match studio {
                Some((order, names)) => engine::studio::make_all(&files, &order, &names, &cancel, &tell),
                None => engine::run_batch(&files, &plan, &cancel, &tell),
            }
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
        let Event::Done(i, result) = event else { return };
        let i = self.state.batch.get(i).copied().unwrap_or(0);
        let mark = match &result {
            Ok(o) if o.files.is_empty() => Mark::Kept,
            Ok(_) => Mark::Done,
            Err(_) => Mark::Failed,
        };
        let made = result.as_ref().ok().and_then(|o| o.files.first().cloned());
        if let (Some(m), Some(slot)) = (self.state.marks.get_mut(i), self.state.made.get_mut(i)) {
            (*m, *slot) = (mark, made);
        }
        // Every file of a merge went into the one result.
        if self.state.merge() {
            self.state.marks.fill(mark);
        }
        if let (Some(size), Ok(o)) = (self.state.new_sizes.get_mut(i), &result) {
            *size = o.files.iter().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum();
        }
        match result {
            Ok(o) => {
                if let Some(source) = self.state.files.get(i).cloned() {
                    if self.state.remember(&source, &o.files) {
                        self.save_settings();
                    }
                }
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

    fn batch_done(&mut self) -> Option<Later> {
        let cancelled = self.state.running.as_ref().is_some_and(|c| c.load(Ordering::Relaxed));
        self.state.finish();
        if cancelled && self.state.results.is_empty() {
            self.state.status = Status::Failed(engine::CANCELLED.into());
        }
        if !self.state.results.is_empty() {
            self.state.took = Some(self.started.elapsed());
            let s = &self.state;
            let kept: u64 = s.marks.iter().zip(&s.sizes).filter(|m| *m.0 == Mark::Kept).map(|m| m.1).sum();
            let after = kept + s.new_sizes.iter().sum::<u64>();
            self.state.last = Some(Last { before: self.before, after });
            self.state.show_result = true;
        } else {
            // The start stopped the estimate.
            self.guess_soon();
        }
        self.redraw();
        unsafe {
            if GetForegroundWindow() != self.main {
                let _ = FlashWindow(self.main, true);
            }
            if self.state.settings.on(Flag::Sound) && !cancelled {
                let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_OK);
            }
        }
        let show = self.state.settings.on(Flag::OpenWhenDone) && !cancelled;
        self.state.results.last().filter(|_| show).cloned().map(Later::Reveal)
    }
}

/// Converts samples on another thread and sends what it learns to the window.
/// With `frame`, it converts a part of the first video and sends its first frame.
#[allow(clippy::too_many_arguments)]
fn make_guess(
    window: usize,
    message: u32,
    request: usize,
    files: Vec<PathBuf>,
    plan: engine::Plan,
    look: u32,
    cancel: Arc<AtomicBool>,
    frame: bool,
) {
    guess_with(window, message, request, move |tell| {
        if frame { preview::part_look(&files[0], &plan, look, &cancel) } else { preview::guess(&files, &plan, look, &cancel, tell) }
    });
}

/// Runs `work` on another thread. The window gets its result, and before it what `work` tells.
fn guess_with(window: usize, message: u32, request: usize, work: impl FnOnce(&(dyn Fn(Guess) + Sync)) -> Option<Guess> + Send + 'static) {
    GUESSING.fetch_add(1, Ordering::Relaxed);
    std::thread::spawn(move || {
        setup::enter_worker_thread();
        let send = |guess: Option<Guess>| unsafe {
            let raw = Box::into_raw(Box::new(guess));
            if PostMessageW(Some(HWND(window as _)), message, WPARAM(request), LPARAM(raw as isize)).is_err() {
                drop(Box::from_raw(raw));
            }
        };
        let guess = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&|guess| send(Some(guess))))).unwrap_or(None);
        GUESSING.fetch_sub(1, Ordering::Relaxed);
        send(guess);
    });
}

/// Runs the part of a click or key press that can open a dialog.
fn finish(hwnd: HWND, later: Option<Option<Later>>) {
    match later.flatten() {
        None => {}
        Some(Later::PickFiles(fmt)) => {
            let pattern = match fmt {
                Some(f) => (f.name, f.exts.to_vec()),
                None => {
                    let tool = with(|ui| ui.state.tool).unwrap_or(Tool::Convert);
                    let kind = with(|ui| ui.state.kind_wanted()).flatten();
                    let e = engine::engines();
                    let shown = FORMATS.iter().filter(|f| match tool {
                        Tool::Convert => true,
                        Tool::Compress => can_shrink(f, &e),
                        Tool::Gif | Tool::Ascii => engine::studio::fits(f, e.ffmpeg),
                        Tool::Photo => f.family == Family::Image,
                        Tool::Pdf | Tool::Video | Tool::Audio => engine::merge::kind(f, &e) == state::tool_kind(tool),
                        Tool::Compare => compare::pair(f).is_some_and(|p| kind.is_none_or(|k| k == p)),
                    });
                    ("All formats", shown.flat_map(|f| f.exts).copied().collect())
                }
            };
            let most = with(|ui| ui.state.most_files()).unwrap_or(usize::MAX);
            if let Ok(files) = pick(hwnd, Some(pattern), most) {
                with(|ui| ui.set_files(files));
            }
            with(|ui| ui.state.side = None);
        }
        Some(Later::PickFolder(tool)) => {
            if let Ok(folders) = pick(hwnd, None, usize::MAX) {
                with(|ui| {
                    folders.into_iter().for_each(|f| ui.state.settings.add_folder(tool, f));
                    ui.save_settings();
                });
            }
        }
        Some(Later::PickInstallFolder) => {
            if let Some(mut folder) = pick(hwnd, None, 1).ok().and_then(|mut f| f.pop()) {
                // The program gets a folder of its own.
                if !folder.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Morphite")) {
                    folder.push("Morphite");
                }
                with(|ui| {
                    if let Some(s) = &mut ui.state.setup {
                        s.app = folder;
                        s.find_items();
                    }
                    ui.redraw();
                });
            }
        }
        Some(Later::Switch(exe, argument)) => {
            let mut next = std::process::Command::new(&exe);
            if !argument.is_empty() {
                next.arg(argument);
            }
            if let Ok(child) = next.spawn() {
                bring_to_front(&child);
                finish(hwnd, Some(Some(Later::Close)));
            }
        }
        Some(Later::PickImage) => {
            let exts = FORMATS.iter().filter(|f| f.cat == crate::formats::Cat::Image && f.id != "svg");
            let pattern = ("Images", exts.flat_map(|f| f.exts).copied().collect());
            let picked = pick(hwnd, Some(pattern), 1).ok().and_then(|mut f| f.pop());
            with(|ui| {
                if picked.is_some() {
                    ui.state.settings.image = picked;
                } else if ui.state.settings.image.is_none() {
                    ui.state.settings.set_num(Num::Background, 0);
                }
                ui.save_settings();
            });
        }
        Some(Later::PickPaint(paint)) => {
            let now = with(|ui| {
                let t = ui.theme();
                match ui.state.settings.paint(paint) {
                    AUTO if paint == Paint::Preview => ui.state.settings.paint(Paint::Background),
                    AUTO => (t.ink.0 * 255.0) as u32 * 0x010101,
                    c => c,
                }
            });
            if let Some(color) = now.and_then(|c| pick_color(hwnd, c)) {
                with(|ui| {
                    if matches!(paint, Paint::Preview | Paint::Page | Paint::Bars | Paint::AsciiInk | Paint::AsciiBack) {
                        ui.state.mix_backdrop(paint, color);
                    } else {
                        ui.state.settings.set_paint(paint, color);
                    }
                    ui.paint_changed(paint);
                });
            }
        }
        Some(Later::MixInk) => {
            let now = with(|ui| ui.state.ink_color()).flatten();
            if let Some(color) = now.and_then(|c| pick_color(hwnd, c)) {
                with(|ui| {
                    ui.state.mix_ink(color);
                    ui.save_settings();
                });
            }
        }
        Some(Later::MixOwn) => {
            if let Some(color) = with(|ui| ui.state.own_shown()).and_then(|c| pick_color(hwnd, c)) {
                with(|ui| {
                    ui.state.mix_own(color);
                    ui.save_settings();
                });
            }
        }
        Some(Later::OpenFolder(path)) => {
            let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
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

/// The Windows dialog for choosing a color.
fn pick_color(hwnd: HWND, now: u32) -> Option<u32> {
    use windows::Win32::UI::Controls::Dialogs::{CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW};
    thread_local! {
        static SAVED: std::cell::Cell<[COLORREF; 16]> = const { std::cell::Cell::new([COLORREF(0xFFFFFF); 16]) };
    }
    // Windows stores colors as blue, green, red.
    let swap = |c: u32| (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16 & 0xFF);
    let mut saved = SAVED.get();
    let mut dialog = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: hwnd,
        rgbResult: COLORREF(swap(now)),
        lpCustColors: saved.as_mut_ptr(),
        Flags: CC_FULLOPEN | CC_RGBINIT,
        ..Default::default()
    };
    let chosen = unsafe { ChooseColorW(&mut dialog) }.as_bool();
    SAVED.set(saved);
    chosen.then(|| swap(dialog.rgbResult.0))
}

/// Keeps the dialog open if the user chooses too many files.
#[windows::core::implement(IFileDialogEvents)]
struct Limit(u32);

impl IFileDialogEvents_Impl for Limit_Impl {
    fn OnFileOk(&self, dialog: windows::core::Ref<IFileDialog>) -> Result<()> {
        use windows::core::Interface;
        unsafe {
            let dialog = dialog.ok()?;
            let count = dialog.cast::<IFileOpenDialog>()?.GetResults()?.GetCount()?;
            if count <= self.0 {
                return Ok(());
            }
            let owner = dialog.cast::<windows::Win32::System::Ole::IOleWindow>()?.GetWindow().ok();
            let text = HSTRING::from(format!("You chose {count} files. Choose one or two."));
            MessageBoxW(owner, &text, w!("Compare"), MB_OK | MB_ICONINFORMATION);
            Err(S_FALSE.into())
        }
    }
    fn OnFolderChanging(&self, _: windows::core::Ref<IFileDialog>, _: windows::core::Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn OnFolderChange(&self, _: windows::core::Ref<IFileDialog>) -> Result<()> {
        Ok(())
    }
    fn OnSelectionChange(&self, _: windows::core::Ref<IFileDialog>) -> Result<()> {
        Ok(())
    }
    fn OnShareViolation(&self, _: windows::core::Ref<IFileDialog>, _: windows::core::Ref<IShellItem>) -> Result<FDE_SHAREVIOLATION_RESPONSE> {
        Ok(FDESVR_DEFAULT)
    }
    fn OnTypeChange(&self, _: windows::core::Ref<IFileDialog>) -> Result<()> {
        Ok(())
    }
    fn OnOverwrite(&self, _: windows::core::Ref<IFileDialog>, _: windows::core::Ref<IShellItem>) -> Result<FDE_OVERWRITE_RESPONSE> {
        Ok(FDEOR_DEFAULT)
    }
}

/// The Windows dialog for choosing files, at most `most`. Without a filter (name and extensions), it chooses folders.
fn pick(hwnd: HWND, filter: Option<(&str, Vec<&str>)>, most: usize) -> Result<Vec<PathBuf>> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT;
        options |= if filter.is_none() { FOS_PICKFOLDERS } else { FOS_FILEMUSTEXIST };
        if most > 1 {
            options |= FOS_ALLOWMULTISELECT;
        }
        dialog.SetOptions(options)?;
        if let Some((name, exts)) = filter {
            let name = HSTRING::from(name);
            let exts = HSTRING::from(exts.iter().map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";"));
            let filter = COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(exts.as_ptr()) };
            dialog.SetFileTypes(&[filter])?;
        }
        if (2..usize::MAX).contains(&most) {
            let limit: IFileDialogEvents = Limit(most as u32).into();
            dialog.Advise(&limit)?;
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

/// Puts a text on the clipboard.
fn copy_text(hwnd: HWND, text: &str) {
    unsafe {
        let wide: Vec<u16> = text.replace('\n', "\r\n").encode_utf16().chain([0]).collect();
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) else { return };
        let start = GlobalLock(memory) as *mut u16;
        if start.is_null() || OpenClipboard(Some(hwnd)).is_err() {
            return;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), start, wide.len());
        let _ = GlobalUnlock(memory);
        let _ = EmptyClipboard();
        // From here on the memory belongs to Windows.
        let _ = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(memory.0)));
        let _ = CloseClipboard();
    }
}

fn shift_down() -> bool {
    unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 }
}

/// The text on the clipboard, or nothing.
fn clipboard_text(hwnd: HWND) -> String {
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return String::new();
        }
        let mut text = String::new();
        if let Ok(data) = GetClipboardData(CF_UNICODETEXT.0 as u32) {
            let memory = HGLOBAL(data.0);
            let start = GlobalLock(memory) as *const u16;
            if !start.is_null() {
                let all = std::slice::from_raw_parts(start, GlobalSize(memory) / 2);
                text = String::from_utf16_lossy(all.split(|c| *c == 0).next().unwrap_or(&[]));
                let _ = GlobalUnlock(memory);
            }
        }
        let _ = CloseClipboard();
        text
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
        // A maximized window cannot be resized by its edges.
        let resizable = !IsZoomed(hwnd).as_bool() && GetWindowLongPtrW(hwnd, GWL_STYLE) & WS_THICKFRAME.0 as isize != 0;
        let mut p = POINT { x, y };
        let _ = ScreenToClient(hwnd, &mut p);
        let client = LPARAM(((p.y as isize) << 16) | (p.x as isize & 0xFFFF));
        let hit = with(|ui| ui.hit(0, client)).unwrap_or(Hit::Modal);
        // The buttons of the window reach to its edges and come before resizing.
        if matches!(hit, Hit::Close | Hit::Maximize | Hit::Minimize) {
            return LRESULT(HTCLIENT as isize);
        }
        let code = match (left && resizable, right && resizable, top && resizable, bottom && resizable) {
            (true, _, true, _) => HTTOPLEFT,
            (_, true, true, _) => HTTOPRIGHT,
            (true, _, _, true) => HTBOTTOMLEFT,
            (_, true, _, true) => HTBOTTOMRIGHT,
            (true, ..) => HTLEFT,
            (_, true, ..) => HTRIGHT,
            (_, _, true, _) => HTTOP,
            (_, _, _, true) => HTBOTTOM,
            _ => {
                let free = hit == Hit::None;
                let in_title = (p.y as f32) < view::TITLE_HEIGHT * scale(hwnd);
                if free && in_title { HTCAPTION } else { HTCLIENT }
            }
        };
        LRESULT(code as isize)
    }
}

/// The place in the window of a message that counts from the corner of the screen.
fn on_screen(hwnd: HWND, lparam: LPARAM) -> (f32, f32) {
    let mut p = POINT { x: lparam.0 as i16 as i32, y: (lparam.0 >> 16) as i16 as i32 };
    let _ = unsafe { ScreenToClient(hwnd, &mut p) };
    (p.x as f32 / scale(hwnd), p.y as f32 / scale(hwnd))
}

extern "system" fn main_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if matches!(msg, WM_LOADED | WM_GUESS | WM_FULL | WM_FRAME | WM_DRAFT | WM_BACKDROP) {
            with(|ui| ui.gfx.picture_arrived());
        }
        let mut dwm = LRESULT(0);
        if msg == WM_NCHITTEST && DwmDefWindowProc(hwnd, msg, wparam, lparam, &mut dwm).as_bool() {
            return dwm;
        }
        match msg {
            // The client area covers the whole window, so Windows draws no title bar.
            WM_NCCALCSIZE if wparam.0 != 0 => {
                if IsZoomed(hwnd).as_bool() {
                    // Windows makes a maximized window larger than the screen. Draw in the visible part only.
                    let size = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
                    size.rgrc[0] = maximized_area(hwnd);
                }
                return LRESULT(0);
            }
            WM_NCHITTEST => return frame_hit(hwnd, lparam),
            WM_PAINT => {
                if with(Ui::paint_main).is_some() {
                    return LRESULT(0);
                }
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE if wparam.0 == SIZE_MINIMIZED as usize => _ = with(|ui| ui.gfx.release(hwnd)),
            WM_SIZE => redraw_all(hwnd),
            WM_MOVE | WM_ENTERSIZEMOVE => {
                with(Ui::hide_menu);
            }
            WM_GETMINMAXINFO if GetWindowLongPtrW(hwnd, GWL_STYLE) & WS_THICKFRAME.0 as isize != 0 => {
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
                    ui.state.see_through = gfx::transparency_on();
                    ui.gfx.motion.get_mut().off = !(ui.state.settings.on(Flag::Motion) && gfx::movement_on());
                    ui.apply();
                });
            }
            WM_ACTIVATE if wparam.0 & 0xFFFF == WA_INACTIVE as usize => {
                with(|ui| {
                    ui.commit_edit();
                    ui.state.recording = None;
                    ui.hide_menu();
                    ui.redraw();
                });
            }
            WM_SETCURSOR if lparam.0 as u16 as u32 == HTCLIENT => {
                let edge = with(|ui| matches!(ui.hover[0], Hit::Slide(Knob::Edge(_) | Knob::Pages | Knob::Options)));
                let own = with(|ui| ui.ink_cursor()).flatten();
                if let Some(Ok(cursor)) = own.map(|c| LoadCursorW(None, c)) {
                    SetCursor(Some(cursor));
                    return LRESULT(1);
                }
                if edge == Some(true) && let Ok(cursor) = LoadCursorW(None, IDC_SIZEWE) {
                    SetCursor(Some(cursor));
                    return LRESULT(1);
                }
            }
            WM_MOUSEMOVE => {
                with(|ui| {
                    if ui.drag.is_some() {
                        ui.slide(lparam);
                        ui.show_cursor();
                    } else if ui.state.tile_drag.is_some() {
                        ui.drag_tile(lparam);
                    } else if ui.state.folder_drag.is_some() {
                        ui.drag_folder(lparam);
                    } else {
                        let hit = ui.hit(0, lparam);
                        ui.state.editor.mouse = ui.point(lparam);
                        // The circle of the eraser follows the mouse. The papers show the one next to it.
                        let reads = ui.state.paired() && ui.state.eye.spot.is_none();
                        if hit == Hit::Look && (reads || ui.state.editor.tool == InkTool::Eraser) || matches!(hit, Hit::Slide(Knob::Paper | Knob::Track)) || ui.hover[0] == Hit::Slide(Knob::Track) {
                            redraw(hwnd);
                        }
                        ui.mouse_move(0, hwnd, hit);
                        ui.show_cursor();
                    }
                });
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
                let hit = with(|ui| {
                    ui.rolling = None;
                    let hit = ui.hit(0, lparam);
                    ui.commit_edit();
                    if !matches!(hit, Hit::Record(_)) {
                        ui.state.recording = None;
                    }
                    hit
                });
                let held = with(|ui| {
                    let knob = match hit? {
                        Hit::Slide(Knob::Crop) if ui.state.crop_pans(ui.point(lparam)) => {
                            (ui.state.editor.blank, ui.state.studio.taps) = (false, false);
                            Knob::Pan
                        }
                        Hit::Slide(knob) => knob,
                        Hit::Look if ui.state.studio() && !ui.state.edits() => {
                            // A click plays or stops a film, and a drag moves its picture.
                            ui.state.editor.blank = false;
                            ui.state.studio.taps = ui.state.stage().is_some_and(|s| s.count > 1);
                            Knob::Pan
                        }
                        Hit::Look => match ui.press_ink(lparam) {
                            Press::Pan => Knob::Pan,
                            Press::Held => return Some(()),
                            Press::Done => return None,
                        },
                        hit => return ui.hold(hit, lparam).then_some(()),
                    };
                    if ui.default_slide(knob) {
                        return Some(());
                    }
                    ui.state.eye.taps = knob == Knob::Pan && ui.state.paired();
                    ui.hold_slider(knob, lparam);
                    Some(())
                });
                if held.flatten().is_some() {
                    SetCapture(hwnd);
                } else if let Some(hit) = hit {
                    finish(hwnd, with(|ui| ui.click(0, hit)));
                }
                return LRESULT(0);
            }
            // The wheel button moves the document with every tool.
            WM_MBUTTONDOWN => {
                let held = with(|ui| {
                    let over = ui.state.looks() && ui.drag.is_none() && matches!(ui.hit(0, lparam), Hit::Look | Hit::Slide(Knob::Crop));
                    if over {
                        (ui.state.editor.blank, ui.state.eye.taps, ui.state.studio.taps) = (false, false, false);
                        ui.hold_slider(Knob::Pan, lparam);
                    }
                    over
                });
                if held == Some(true) {
                    SetCapture(hwnd);
                }
                return LRESULT(0);
            }
            WM_MBUTTONUP => {
                let _ = ReleaseCapture();
                return LRESULT(0);
            }
            WM_RBUTTONDOWN => {
                with(|ui| ui.right_click(lparam));
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                with(Ui::drop_held);
                let _ = ReleaseCapture();
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => {
                with(|ui| {
                    ui.end_slide();
                    ui.state.folder_drag = None;
                    if ui.state.tile_drag.take().is_some() {
                        redraw(ui.main);
                    }
                });
            }
            // Two fingers on a touchpad, or a wheel that tilts, move things to the side.
            WM_MOUSEHWHEEL => {
                let delta = (wparam.0 >> 16) as i16 as f32 / 120.0;
                with(|ui| {
                    let (x, y) = on_screen(hwnd, lparam);
                    let s = &mut ui.state;
                    if !s.large || s.menu.is_some() || s.page.is_some() || ui.drag.is_some() {
                        return;
                    }
                    if s.lined() && s.editor.film.area.contains(x, y) {
                        s.scroll_film(delta * 90.0);
                    } else if s.scrolls() && !s.editor.side.contains(x, y) && !s.editor.options.contains(x, y) {
                        s.lens.center.0 += delta * 90.0 / s.scroll.wide.max(1.0);
                    }
                    ui.redraw();
                });
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let delta = (wparam.0 >> 16) as i16 as f32 / 120.0;
                with(|ui| {
                    let (x, y) = on_screen(hwnd, lparam);
                    if let Some((what, by)) = ui.wheel(x, y, delta, wparam.0 & 8 != 0, wparam.0 & 4 != 0) {
                        // Two fingers on a touchpad send small steps, which are smooth on their own.
                        // The frame waits for the end of them all, so that they are one step for Undo.
                        ui.roll(what, by, delta.fract() == 0.0 || what == Roll::Crop);
                    }
                    ui.redraw();
                });
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                finish(hwnd, with(|ui| ui.key(VIRTUAL_KEY(wparam.0 as u16))));
                return LRESULT(0);
            }
            // Alt and F10 arrive here. Windows keeps the keys that are no shortcut, such as Alt+F4.
            WM_SYSKEYDOWN => {
                let key = VIRTUAL_KEY(wparam.0 as u16);
                let ours = with(|ui| {
                    let k = combo(key);
                    let modifier = matches!(key, VK_MENU | VK_CONTROL | VK_SHIFT);
                    !modifier && (ui.state.recording.is_some() || ui.state.settings.keys.find(k).is_some())
                });
                if ours == Some(true) {
                    finish(hwnd, with(|ui| ui.key(key)));
                    return LRESULT(0);
                }
            }
            // Without this, Windows beeps for Alt with a letter.
            WM_SYSCHAR => return LRESULT(0),
            WM_CHAR => {
                with(|ui| {
                    // An emoji comes in two halves.
                    let code = wparam.0 as u32;
                    if let 0xD800..=0xDBFF = code {
                        ui.half = code;
                        return;
                    }
                    let first = std::mem::take(&mut ui.half);
                    let whole = if (0xDC00..=0xDFFF).contains(&code) && first > 0 { 0x10000 + ((first - 0xD800) << 10) + (code - 0xDC00) } else { code };
                    if let Some(c) = char::from_u32(whole) {
                        ui.type_char(c);
                    }
                });
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == CARET_TIMER => {
                with(|ui| {
                    ui.state.caret = !ui.state.caret;
                    if ui.state.menu.is_some() {
                        redraw(ui.popup);
                    } else if ui.state.edit.is_some() || ui.state.editor.typing.is_some() {
                        redraw(hwnd);
                    } else if ui.state.page.is_some() && ui.state.find.on {
                        redraw(hwnd);
                    } else {
                        let _ = KillTimer(Some(hwnd), CARET_TIMER);
                    }
                });
                return LRESULT(0);
            }
            WM_SHOWN => {
                Pace::shown();
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIP_TIMER => {
                with(|ui| {
                    ui.hide_tip();
                    ui.state.tip = true;
                    ui.redraw();
                });
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == GUESS_TIMER => {
                with(Ui::guess_now);
                return LRESULT(0);
            }
            WM_STAGE => {
                with(Ui::stage_news);
                return LRESULT(0);
            }
            WM_SAMPLE => {
                let (i, picture) = *Box::from_raw(lparam.0 as *mut (usize, Pixels));
                with(|ui| {
                    if wparam.0 == ui.sampling.0 && let Some(place) = ui.state.studio.samples.get_mut(i) {
                        *place = Some(picture);
                        redraw(hwnd);
                    }
                });
                return LRESULT(0);
            }
            WM_LOADED => {
                let (want, got) = *Box::from_raw(lparam.0 as *mut (Want, Got));
                with(|ui| ui.loaded(want, got));
                return LRESULT(0);
            }
            WM_GUESS => {
                let guess = *Box::from_raw(lparam.0 as *mut Option<Guess>);
                with(|ui| ui.guessed(wparam.0, guess));
                return LRESULT(0);
            }
            WM_FULL => {
                let guess = *Box::from_raw(lparam.0 as *mut Option<Guess>);
                with(|ui| ui.got_full_result(wparam.0, guess));
                return LRESULT(0);
            }
            WM_FRAME => {
                let guess = *Box::from_raw(lparam.0 as *mut Option<Guess>);
                with(|ui| ui.got_frame(wparam.0, guess));
                return LRESULT(0);
            }
            WM_PLAY => {
                let event = *Box::from_raw(lparam.0 as *mut player::Event);
                with(|ui| ui.player_says(wparam.0, event));
                return LRESULT(0);
            }
            WM_DRAFT => {
                let drawn = *Box::from_raw(lparam.0 as *mut engine::Res<Drawn>);
                with(|ui| ui.got_draft(wparam.0, drawn));
                return LRESULT(0);
            }
            WM_DROPFILES => {
                let files = dropped_files(HDROP(wparam.0 as _));
                let _ = SetForegroundWindow(hwnd);
                with(|ui| {
                    if ui.state.setup.is_none() {
                        ui.set_files(files);
                    }
                });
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
                finish(hwnd, with(Ui::batch_done));
                return LRESULT(0);
            }
            WM_BACKDROP => {
                let loaded = *Box::from_raw(lparam.0 as *mut Option<Backdrop>);
                with(|ui| ui.picture_loaded(wparam.0, loaded));
                return LRESULT(0);
            }
            WM_PART => {
                let news = *Box::from_raw(lparam.0 as *mut News);
                with(|ui| ui.part_news(wparam.0, news));
                return LRESULT(0);
            }
            WM_SETUP => {
                let news = *Box::from_raw(lparam.0 as *mut News);
                with(|ui| ui.setup_news(news));
                return LRESULT(0);
            }
            WM_CLOSE => {
                let running = with(|ui| {
                    ui.hide_menu();
                    ui.stop_all();
                    ui.busy()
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
                let click = |ui: &mut Ui| {
                    let hit = ui.hit(1, lparam);
                    // A click outside the field of a name ends it.
                    if hit != Hit::Modal {
                        ui.commit_edit();
                    }
                    ui.click(1, hit)
                };
                finish(owner(), with(click));
                return LRESULT(0);
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => return SendMessageW(owner(), msg, Some(wparam), Some(lparam)),
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}
