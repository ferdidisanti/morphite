//! LibreOffice as a separate program, or Word, Excel and PowerPoint through COM automation.

use super::{Job, Res, err, process};
use crate::formats::Family;
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Mutex, TryLockError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::{DISPID_PROPERTYPUT, GetActiveObject};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
use windows::Win32::System::Variant::{VARIANT, VT_ERROR};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};
use windows::core::{BSTR, GUID, HSTRING, IUnknown, PCWSTR, w};

pub fn installed(name: &str) -> bool {
    unsafe { CLSIDFromProgID(&HSTRING::from(name)).is_ok() }
}

/// A COM object that is called by method name.
#[derive(Clone)]
struct Obj(IDispatch);

/// Stands for an argument that is left out.
fn missing() -> VARIANT {
    let mut v = VARIANT::default();
    unsafe {
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = VT_ERROR;
        // DISP_E_PARAMNOTFOUND
        inner.Anonymous.scode = 0x80020004u32 as i32;
    }
    v
}

fn text(s: &str) -> VARIANT {
    VARIANT::from(BSTR::from(s))
}

fn path_arg(p: &Path) -> VARIANT {
    text(&p.to_string_lossy().replace('/', "\\"))
}

fn num(n: i32) -> VARIANT {
    VARIANT::from(n)
}

fn flag(b: bool) -> VARIANT {
    VARIANT::from(b)
}

impl Obj {
    fn invoke(&self, name: &str, flags: DISPATCH_FLAGS, args: &[VARIANT]) -> Res<VARIANT> {
        unsafe {
            let wide = HSTRING::from(name);
            let mut id = 0;
            self.0
                .GetIDsOfNames(&GUID::zeroed(), &PCWSTR(wide.as_ptr()), 1, 0x0409, &mut id)
                .map_err(|e| format!("{name}: {}", e.message()))?;
            // COM expects the arguments in reverse order.
            let mut reversed: Vec<VARIANT> = args.iter().rev().cloned().collect();
            let mut put = DISPID_PROPERTYPUT;
            let mut params =
                DISPPARAMS { rgvarg: reversed.as_mut_ptr(), cArgs: reversed.len() as u32, ..Default::default() };
            if flags == DISPATCH_PROPERTYPUT {
                params.rgdispidNamedArgs = &mut put;
                params.cNamedArgs = 1;
            }
            let mut result = VARIANT::default();
            let mut info = EXCEPINFO::default();
            let r = self.0.Invoke(
                id,
                &GUID::zeroed(),
                0x0409,
                flags,
                &params,
                Some(&mut result),
                Some(&mut info),
                None,
            );
            let description = std::mem::ManuallyDrop::into_inner(info.bstrDescription).to_string();
            r.map_err(|e| if description.is_empty() { format!("{name}: {}", e.message()) } else { description })?;
            Ok(result)
        }
    }

    fn call(&self, name: &str, args: &[VARIANT]) -> Res<VARIANT> {
        self.invoke(name, DISPATCH_METHOD, args)
    }

    fn get(&self, name: &str, args: &[VARIANT]) -> Res<VARIANT> {
        self.invoke(name, DISPATCH_PROPERTYGET, args)
    }

    fn set(&self, name: &str, value: VARIANT) -> Res<()> {
        self.invoke(name, DISPATCH_PROPERTYPUT, &[value]).map(|_| ())
    }

    fn child(&self, name: &str) -> Res<Obj> {
        object(self.get(name, &[])?)
    }
}

fn object(v: VARIANT) -> Res<Obj> {
    IDispatch::try_from(&v).map(Obj).map_err(|e| e.message())
}

/// An Office program that converts files for this app.
struct App {
    name: &'static str,
    obj: Obj,
    /// PowerPoint allows one instance, so it may belong to the user. Then it stays open.
    shared: bool,
    /// 0 if unknown.
    process: u32,
}

impl Drop for App {
    fn drop(&mut self) {
        if !self.shared {
            // For Word, 0 discards changes.
            let args = if self.name == "Word.Application" { vec![num(0)] } else { vec![] };
            let _ = self.obj.call("Quit", &args);
        }
    }
}

thread_local! {
    /// Programs stay open until the batch ends, because starting one takes seconds.
    static APPS: RefCell<Vec<App>> = const { RefCell::new(vec![]) };
}

/// The hidden LibreOffice of this program. It stays open for a while after its last file.
static LIBRE: Mutex<Option<Server>> = Mutex::new(None);

pub fn shutdown() {
    APPS.with(|a| a.borrow_mut().clear());
}

fn app(name: &'static str) -> Res<Obj> {
    if let Some(obj) = APPS.with(|a| a.borrow().iter().find(|a| a.name == name).map(|a| a.obj.clone())) {
        // The program can be closed or crash between two files.
        if obj.get("Version", &[]).is_ok() {
            return Ok(obj);
        }
        APPS.with(|a| a.borrow_mut().retain(|a| a.name != name));
    }
    let bad = err::<windows::core::Error>("Cannot start Office");
    unsafe {
        let id = CLSIDFromProgID(&HSTRING::from(name)).map_err(&bad)?;
        let is_powerpoint = name == "PowerPoint.Application";
        let mut running: Option<IUnknown> = None;
        let shared = is_powerpoint && GetActiveObject(&id, None, &mut running).is_ok();
        let obj = Obj(CoCreateInstance(&id, None, CLSCTX_LOCAL_SERVER).map_err(&bad)?);
        let process = if shared { 0 } else { process_of(name, &obj) };
        APPS.with(|a| a.borrow_mut().push(App { name, obj: obj.clone(), shared, process }));
        if !shared {
            // 3 blocks all macros.
            obj.set("AutomationSecurity", num(3))?;
            let _ = obj.set("DisplayAlerts", num(if is_powerpoint { 1 } else { 0 }));
        }
        if name == "Word.Application" {
            let _ = obj.child("Options").and_then(|o| o.set("UpdateLinksAtOpen", flag(false)));
        }
        Ok(obj)
    }
}

/// Finds the process behind an automation object, so that only this instance is ever ended by force.
fn process_of(name: &str, obj: &Obj) -> u32 {
    let window = if name == "Word.Application" {
        // Word does not report its window, so find it by a title that no other window has.
        let title = format!("Morphite {}", std::process::id());
        let _ = obj.set("Caption", text(&title));
        unsafe { FindWindowW(w!("OpusApp"), &HSTRING::from(title)).unwrap_or_default() }
    } else {
        let handle = obj.get("HWND", &[]).ok().and_then(|v| i32::try_from(&v).ok()).unwrap_or(0);
        HWND(handle as isize as _)
    };
    let mut process = 0;
    if !window.is_invalid() {
        unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    }
    process
}

/// Runs `f` while another thread waits for a cancel or the time limit. Then it ends the Office program,
/// which makes the call inside `f` return with an error.
fn watched<T>(job: &Job, name: &str, f: impl FnOnce() -> Res<T>) -> Res<T> {
    const LIMIT: Duration = Duration::from_secs(600);
    let process = APPS.with(|a| a.borrow().iter().find(|a| a.name == name).map_or(0, |a| a.process));
    let finished = AtomicBool::new(false);
    let result = std::thread::scope(|scope| {
        scope.spawn(|| {
            let start = Instant::now();
            while !finished.load(Ordering::Relaxed) {
                if process != 0 && (job.check().is_err() || start.elapsed() > LIMIT) {
                    unsafe {
                        if let Ok(handle) = OpenProcess(PROCESS_TERMINATE, false, process) {
                            let _ = TerminateProcess(handle, 1);
                            let _ = CloseHandle(handle);
                        }
                    }
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let result = f();
        finished.store(true, Ordering::Relaxed);
        result
    });
    job.check()?;
    result
}

/// Word asks for confirmation before it opens a PDF, and nobody can see that question here.
/// This turns the question off and restores the setting afterwards.
struct PdfPrompt {
    previous: Option<u32>,
}

const WORD_OPTIONS: PCWSTR = w!(r"Software\Microsoft\Office\16.0\Word\Options");
const PDF_WARNING: PCWSTR = w!("DisableConvertPdfWarning");

impl PdfPrompt {
    fn silence() -> Self {
        let mut value = 0u32;
        let mut size = 4;
        unsafe {
            let data = Some((&raw mut value).cast());
            let found = RegGetValueW(HKEY_CURRENT_USER, WORD_OPTIONS, PDF_WARNING, RRF_RT_REG_DWORD, None, data, Some(&mut size));
            let previous = found.is_ok().then_some(value);
            if previous != Some(1) {
                Self::write(1);
            }
            PdfPrompt { previous }
        }
    }

    fn write(value: u32) {
        unsafe {
            let data = Some((&raw const value).cast());
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, WORD_OPTIONS, PDF_WARNING, REG_DWORD.0, data, 4);
        }
    }
}

impl Drop for PdfPrompt {
    fn drop(&mut self) {
        match self.previous {
            Some(1) => {}
            Some(value) => Self::write(value),
            None => unsafe {
                let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, WORD_OPTIONS, PDF_WARNING);
            },
        }
    }
}

/// A wrong password makes Office report an error. Without one it would wait for input in a hidden dialog.
const NO_PASSWORD: &str = "\u{1}";

fn friendly(e: String) -> String {
    let l = e.to_lowercase();
    if ["password", "contraseña", "mot de passe"].iter().any(|w| l.contains(w)) {
        "The document has a password".into()
    } else {
        e.lines().next().unwrap_or("Office could not convert the file").trim().to_string()
    }
}

pub fn word(job: &Job, src: &Path, out: &Path) -> Res<Option<String>> {
    // Word may read this setting when it starts, so it is set before.
    let _prompt = PdfPrompt::silence();
    let word = creep(job, 0.05, 0.4, 2.0, || app("Word.Application"))?;
    creep(job, 0.4, 0.95, 2.0, || watched(job, "Word.Application", || word_convert(job, &word, src, out)))
}

fn word_convert(job: &Job, word: &Obj, src: &Path, out: &Path) -> Res<Option<String>> {
    let mut open = vec![path_arg(src), flag(false), flag(true), flag(false), text(NO_PASSWORD)];
    let is_utf8 = || std::fs::read(src).is_ok_and(|b| std::str::from_utf8(&b).is_ok());
    if job.from.id == "txt" && is_utf8() {
        open.extend((0..4).map(|_| missing()));
        // 5 is encoded text. 65001 is UTF-8.
        open.extend([num(5), num(65001)]);
    }
    let doc = object(word.child("Documents")?.call("Open", &open).map_err(friendly)?)?;
    let extension = out.extension().unwrap_or_default().to_string_lossy().into_owned();
    if job.from.id == "pdf" && extension != "txt" {
        // Without this, the text is still complete.
        let _ = part_pages(&doc, src);
    }
    let result = if extension == "pdf" {
        // PDF, print quality, whole document, with document properties and headings as bookmarks.
        let args = [
            path_arg(out), num(17), flag(false), num(0), num(0), num(1), num(1), num(0),
            flag(!job.settings.on(crate::settings::Flag::Strip)), flag(true), num(1),
        ];
        doc.call("ExportAsFixedFormat", &args)
    } else {
        if job.settings.on(crate::settings::Flag::Strip) {
            // 8 removes the document properties, such as the author.
            let _ = doc.call("RemoveDocumentInformation", &[num(8)]);
        }
        let format = match extension.as_str() {
            "doc" => 0,
            "rtf" => 6,
            "txt" => 7,
            "html" => 10,
            "odt" => 23,
            _ => 16,
        };
        let mut save = vec![path_arg(out), num(format), missing(), missing(), flag(false)];
        if matches!(format, 7 | 10) {
            let _ = doc.child("WebOptions").and_then(|o| o.set("Encoding", num(65001)));
            save.extend((0..6).map(|_| missing()));
            save.push(num(65001));
        }
        doc.call("SaveAs2", &save)
    };
    let _ = doc.call("Close", &[num(0)]);
    result.map_err(friendly)?;
    if extension == "html" {
        embed_images(out)?;
    }
    Ok(None)
}

/// Word forgets where a page of a PDF ends if there is room for the next one below it. This starts each page on its own again.
fn part_pages(doc: &Obj, pdf: &Path) -> Res<()> {
    let number = |v: VARIANT| i32::try_from(&v).map_err(|e| e.message());
    let source = lopdf::Document::load(pdf).map_err(|e| e.to_string())?;
    let pages: Vec<u32> = source.get_pages().into_keys().collect();
    let end = number(doc.child("Content")?.get("End", &[])?)?;
    // The place of a text after another place.
    let find = |text: &str, from: i32| -> Option<(Obj, i32)> {
        let range = object(doc.call("Range", &[num(from), num(end)]).ok()?).ok()?;
        // Word reads ^ as the start of a code.
        let text: String = text.chars().take(60).collect::<String>().replace('^', "^^");
        let found = range.child("Find").ok()?.call("Execute", &[self::text(text.trim()), flag(true)]).ok()?;
        let stop = number(range.get("End", &[]).ok()?).ok()?;
        bool::try_from(&found).is_ok_and(|f| f).then_some((range, stop))
    };
    let mut at = 0;
    for (i, page) in pages.iter().enumerate() {
        let text = source.extract_text(&[*page]).unwrap_or_default();
        let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| l.chars().count() > 2).collect();
        // A line at the top can be a page header, which Word keeps elsewhere.
        if i > 0 && let Some((start, stop)) = lines.iter().take(4).find_map(|l| find(l, at)) {
            // 3 is the number of the page. A text that is far enough down already needs no new page,
            // and one in the middle of a paragraph goes on from the page before.
            let page = number(start.get("Information", &[num(3)])?)?;
            let paragraph = object(start.child("Paragraphs")?.call("Item", &[num(1)])?)?.child("Range")?;
            if page <= i as i32 && number(paragraph.get("Start", &[])?)? + 2 >= number(start.get("Start", &[])?)? {
                start.child("ParagraphFormat")?.set("PageBreakBefore", num(-1))?;
            }
            at = stop;
        }
        if let Some((_, stop)) = lines.iter().rev().take(4).find_map(|l| find(l, at)) {
            at = stop;
        }
    }
    Ok(())
}

/// Word saves pictures in a folder next to the page. This puts them inside the page instead.
fn embed_images(page: &Path) -> Res<()> {
    let bad = err::<std::io::Error>("Cannot read the page");
    let mut html = super::data::decode_text(&std::fs::read(page).map_err(&bad)?).into_owned();
    let entries = std::fs::read_dir(page.parent().unwrap()).map_err(&bad)?;
    for folder in entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
        for file in std::fs::read_dir(&folder).map_err(&bad)?.flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            let kind = match Path::new(&name).extension().and_then(|e| e.to_str()) {
                Some("png") => "image/png",
                Some("jpg" | "jpeg") => "image/jpeg",
                Some("gif") => "image/gif",
                _ => continue,
            };
            let data = format!("\"data:{kind};base64,{}\"", base64(&std::fs::read(file.path()).map_err(&bad)?));
            // Word encodes the folder name in its own way, so match on the part that is always plain.
            let end = format!("/{name}\"");
            while let Some(at) = html.find(&end) {
                let start = html[..at].rfind('"').unwrap_or(at);
                html.replace_range(start..at + end.len(), &data);
            }
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
    std::fs::write(page, html).map_err(err("Cannot write the page"))
}

fn base64(bytes: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len() * 4 / 3 + 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { SET[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

fn start_excel(job: &Job) -> Res<Obj> {
    creep(job, 0.05, 0.4, 2.0, || app("Excel.Application"))
}

fn open_workbook(job: &Job, excel: &Obj) -> Res<Obj> {
    // 0 leaves links to other files alone.
    let args = [path_arg(job.src), num(0), flag(true), missing(), text(NO_PASSWORD)];
    object(excel.child("Workbooks")?.call("Open", &args).map_err(friendly)?)
}

pub fn excel(job: &Job, out: &Path) -> Res<Option<String>> {
    let excel = start_excel(job)?;
    creep(job, 0.4, 0.95, 2.0, || watched(job, "Excel.Application", || excel_convert(job, &excel, out)))
}

fn excel_convert(job: &Job, excel: &Obj, out: &Path) -> Res<Option<String>> {
    let book = open_workbook(job, excel)?;
    let result = match job.to.id {
        "xls" => book.call("SaveAs", &[path_arg(out), num(56)]),
        "ods" => book.call("SaveAs", &[path_arg(out), num(60)]),
        "xlsx" => book.call("SaveAs", &[path_arg(out), num(51)]),
        _ => book.call("ExportAsFixedFormat", &[num(0), path_arg(out)]),
    };
    let _ = book.call("Close", &[flag(false)]);
    result.map_err(friendly)?;
    Ok(None)
}

/// Saves each sheet as CSV in the work folder. Returns the sheet names and paths.
pub fn excel_to_csv(job: &Job) -> Res<Vec<(String, PathBuf)>> {
    let excel = start_excel(job)?;
    let mut files = watched(job, "Excel.Application", || {
        let book = open_workbook(job, &excel)?;
        let result = save_sheets(job, &book);
        let _ = book.call("Close", &[flag(false)]);
        result
    })?;
    drop_empty_sheets(&mut files);
    if files.is_empty() { Err("The workbook is empty".into()) } else { Ok(files) }
}

fn save_sheets(job: &Job, book: &Obj) -> Res<Vec<(String, PathBuf)>> {
    let sheets = book.child("Worksheets")?;
    let count = i32::try_from(&sheets.get("Count", &[])?).map_err(|e| e.message())?;
    let mut files = vec![];
    for i in 1..=count {
        job.check()?;
        let sheet = object(sheets.get("Item", &[num(i)])?)?;
        let name = BSTR::try_from(&sheet.get("Name", &[])?).map_err(|e| e.message())?.to_string();
        // Excel writes "####" for numbers that do not fit their column.
        let _ = sheet.child("Columns").and_then(|c| c.call("AutoFit", &[]));
        let csv = job.temp(&format!("sheet{i}.csv"));
        // 62 is CSV in UTF-8.
        sheet.call("SaveAs", &[path_arg(&csv), num(62)]).map_err(friendly)?;
        let safe = name.chars().map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
        files.push((safe, csv));
    }
    Ok(files)
}

pub fn powerpoint(job: &Job, out: &Path) -> Res<Option<String>> {
    let ppt = creep(job, 0.05, 0.4, 2.0, || app("PowerPoint.Application"))?;
    creep(job, 0.4, 0.95, 2.0, || watched(job, "PowerPoint.Application", || powerpoint_convert(job, &ppt, out)))
}

fn powerpoint_convert(job: &Job, ppt: &Obj, out: &Path) -> Res<Option<String>> {
    // Read-only, with its own name, without a window.
    let open = [path_arg(job.src), num(-1), num(0), num(0)];
    let deck = object(ppt.child("Presentations")?.call("Open", &open).map_err(friendly)?)?;
    let format = match out.extension().and_then(|e| e.to_str()) {
        Some("pdf") => 32,
        Some("ppt") => 1,
        Some("odp") => 35,
        _ => 24,
    };
    let result = deck.call("SaveAs", &[path_arg(out), num(format)]);
    let _ = deck.call("Close", &[]);
    result.map_err(friendly)?;
    Ok(None)
}

/// The settings folder for LibreOffice, apart from the user's own one. Creating it takes LibreOffice
/// about 10 seconds, so it stays on disk. The file with the settings and the list of opened files is
/// written again for each start and deleted at the end.
struct Profile {
    dir: PathBuf,
    /// Held open, so that a second copy of this app does not use the same folder.
    lock: Option<std::fs::File>,
}

impl Profile {
    fn open() -> Res<Profile> {
        use std::os::windows::fs::OpenOptionsExt;
        let bad = err::<std::io::Error>("Cannot prepare LibreOffice");
        let base = std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from).join("Morphite");
        let dir = base.join("libreoffice");
        std::fs::create_dir_all(dir.join("user")).map_err(&bad)?;
        let lock = std::fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(dir.join("in-use"));
        if let Ok(lock) = lock {
            return Ok(Profile { dir, lock: Some(lock) });
        }
        let dir = std::env::temp_dir().join(format!("morphite-office-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("user")).map_err(&bad)?;
        Ok(Profile { dir, lock: None })
    }

    fn settings(&self) -> PathBuf {
        self.dir.join("user").join("registrymodifications.xcu")
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let settings = self.settings();
        for _ in 0..20 {
            if std::fs::remove_file(&settings).is_ok() || !settings.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if self.lock.is_some() {
            return;
        }
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.dir).is_ok() || !self.dir.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Blocks macros and sends all network traffic to a closed port.
const PROFILE: [(&str, &str, &str); 9] = [
    ("Common/Misc", "CrashReport", "false"),
    ("Common/Security/Scripting", "DisableMacrosExecution", "true"),
    ("Common/Security/Scripting", "MacroSecurityLevel", "3"),
    ("Common/Security/Scripting", "BlockUntrustedRefererLinks", "true"),
    ("Inet/Settings", "ooInetProxyType", "2"),
    ("Inet/Settings", "ooInetHTTPProxyName", "127.0.0.1"),
    ("Inet/Settings", "ooInetHTTPProxyPort", "9"),
    ("Inet/Settings", "ooInetHTTPSProxyName", "127.0.0.1"),
    ("Inet/Settings", "ooInetHTTPSProxyPort", "9"),
];

fn profile(strip: bool) -> Res<Profile> {
    let profile = Profile::open()?;
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<oor:items xmlns:oor=\"http://openoffice.org/2001/registry\">\n",
    );
    let privacy = ("Common/Security/Scripting", "RemovePersonalInfoOnSaving", if strip { "true" } else { "false" });
    for (path, name, value) in PROFILE.into_iter().chain([privacy, ("Inet/Settings", "ooInetNoProxy", "")]) {
        let root = if path.starts_with("Inet") { "/org.openoffice." } else { "/org.openoffice.Office." };
        xml += &format!(
            "<item oor:path=\"{root}{path}\"><prop oor:name=\"{name}\" oor:op=\"fuse\"><value>{value}</value></prop></item>\n"
        );
    }
    xml += "</oor:items>\n";
    std::fs::write(profile.settings(), xml).map_err(err("Cannot prepare LibreOffice"))?;
    Ok(profile)
}

/// A LibreOffice that converts one file after the other. The Python that comes with it tells it what to do.
struct Server {
    child: Child,
    group: Option<process::Group>,
    input: ChildStdin,
    answers: Receiver<String>,
    ready: bool,
    used: Instant,
    /// The last one, because the folder is free only after the programs end.
    _profile: Profile,
}

impl Server {
    /// The time that it stays open without work.
    const IDLE: Duration = Duration::from_secs(120);

    /// Nothing if this LibreOffice has no Python.
    fn start() -> Option<Server> {
        let office = process::libreoffice()?;
        let folder = office.parent()?;
        let python = folder.join("python.exe");
        if !python.is_file() {
            return None;
        }
        let profile = profile(false).ok()?;
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let pipe = format!("morphite-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let mut cmd = process::command(python);
        cmd.args(["-c", include_str!("office_server.py")]).arg(&office).arg(super::web::file_url(&profile.dir)).arg(pipe);
        // Only its own modules, and none from the folder where the user started Morphite.
        cmd.current_dir(folder).env_remove("PYTHONPATH").env_remove("PYTHONHOME").env_remove("PYTHONSTARTUP");
        let (mut child, group) = process::talk(&mut cmd).ok()?;
        let (input, output) = (child.stdin.take()?, child.stdout.take()?);
        let (send, answers) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    return;
                }
            }
        });
        std::thread::spawn(|| {
            loop {
                std::thread::sleep(Duration::from_secs(5));
                // A lock means work.
                let Ok(mut server) = LIBRE.try_lock() else { continue };
                if server.as_ref().is_none_or(|s| s.used.elapsed() > Self::IDLE) {
                    *server = None;
                    return;
                }
            }
        });
        Some(Server { child, group: Some(group), input, answers, ready: false, used: Instant::now(), _profile: profile })
    }

    /// Waits for the next answer. `Ok(None)` means that the program ended.
    fn answer(&mut self, job: &Job) -> Res<Option<String>> {
        loop {
            match self.answers.recv_timeout(Duration::from_millis(30)) {
                Ok(line) => return Ok(Some(line)),
                Err(RecvTimeoutError::Timeout) => job.check()?,
                Err(RecvTimeoutError::Disconnected) => return Ok(None),
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.group = None;
        let _ = self.child.wait();
    }
}

/// Starts LibreOffice in the background, so that it is ready when the user sends a document.
pub fn warm() {
    static STARTING: AtomicBool = AtomicBool::new(false);
    if STARTING.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        if let Ok(mut server) = LIBRE.try_lock() {
            match &mut *server {
                Some(s) => s.used = Instant::now(),
                None => *server = Server::start(),
            }
        }
        STARTING.store(false, Ordering::Relaxed);
    });
}

/// Ends the hidden LibreOffice. With work in it, it ends together with this app.
pub fn close() {
    if let Ok(mut server) = LIBRE.try_lock() {
        *server = None;
    }
}

/// Lets the open LibreOffice convert a file. Nothing if there is none, or if it ended by itself.
fn ask_server(job: &Job, parts: [&str; 7]) -> Res<Option<String>> {
    let mut server = loop {
        match LIBRE.try_lock() {
            Ok(server) => break server,
            Err(TryLockError::Poisoned(e)) => break e.into_inner(),
            Err(TryLockError::WouldBlock) => {
                job.check()?;
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    };
    for _ in 0..3 {
        if server.is_none() {
            *server = Server::start();
        }
        let Some(s) = &mut *server else { return Ok(None) };
        // A cancel leaves a LibreOffice that still starts alone, because the next file needs it.
        if !s.ready {
            creep(job, 0.05, 0.5, 6.0, || s.answer(job).map(|line| s.ready = line.is_some()))?;
        }
        let sent = s.ready && s.input.write_all((parts.join("\x1f") + "\n").as_bytes()).and_then(|_| s.input.flush()).is_ok();
        let answer = if sent { creep(job, 0.5, 0.95, 2.0, || s.answer(job)) } else { Ok(None) };
        s.used = Instant::now();
        if matches!(answer, Ok(Some(_))) {
            return answer;
        }
        // It ended by itself, or it still works on a file that nobody wants anymore.
        *server = None;
        answer?;
    }
    Ok(None)
}

/// Moves the progress while `f` runs, for work that tells nothing about it. After `usual` seconds it is two thirds of the way.
fn creep<T>(job: &Job, from: f32, to: f32, usual: f32, f: impl FnOnce() -> T) -> T {
    let (stop, wait) = channel::<()>();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let start = Instant::now();
            loop {
                let part = 1.0 - (-start.elapsed().as_secs_f32() / usual).exp();
                (job.progress)(from + (to - from) * part);
                if wait.recv_timeout(Duration::from_millis(100)) != Err(RecvTimeoutError::Timeout) {
                    return;
                }
            }
        });
        let made = f();
        drop(stop);
        made
    })
}

/// Runs LibreOffice. Returns the files that it made, sorted by name.
fn run_libreoffice(job: &Job, src: &Path, filter: &str, input: Option<&str>) -> Res<Vec<PathBuf>> {
    let soffice = process::libreoffice().ok_or("This conversion needs LibreOffice or Microsoft Office")?;
    let dir = job.temp("office");
    let unreadable = "LibreOffice could not open the file. It may be damaged or have a password";
    let files = |dir: &Path| {
        let mut made: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        made.retain(|p| p.is_file());
        made.sort();
        made
    };
    // "ending:name:options"
    let mut words = filter.splitn(3, ':');
    let (extension, name, writing) = (words.next().unwrap_or_default(), words.next().unwrap_or_default(), words.next().unwrap_or_default());
    if !name.is_empty() {
        std::fs::create_dir_all(&dir).map_err(err("Cannot prepare the file"))?;
        let (reader, reading) = input.map_or(("", ""), |i| i.split_once(':').unwrap_or((i, "")));
        let target = dir.join(format!("{}.{extension}", src.file_stem().unwrap_or_default().to_string_lossy()));
        let (from, to) = (super::web::file_url(src), super::web::file_url(&target));
        let strip = if job.settings.on(crate::settings::Flag::Strip) { "1" } else { "0" };
        match ask_server(job, [&from, reader, reading, &to, name, writing, strip])?.as_deref() {
            Some("done") if !files(&dir).is_empty() => return Ok(files(&dir)),
            Some("closed") => return Err(unreadable.into()),
            // The way below starts a LibreOffice for this file alone.
            _ => job.check()?,
        }
    }
    let profile = profile(job.settings.on(crate::settings::Flag::Strip))?;
    let mut cmd = process::command(soffice);
    cmd.args(["--headless", "--norestore", "--nolockcheck"])
        .arg(format!("-env:UserInstallation={}", super::web::file_url(&profile.dir)));
    if let Some(input) = input {
        cmd.arg(format!("--infilter={input}"));
    }
    cmd.args(["--convert-to", filter, "--outdir"]).arg(&dir).arg(src);
    creep(job, 0.05, 0.95, 8.0, || process::run(job, &mut cmd, |_| {}))
        .map_err(|e| if e.contains("could not be loaded") { unreadable.to_string() } else { e })?;
    let made = files(&dir);
    if made.is_empty() {
        return Err(unreadable.into());
    }
    Ok(made)
}

pub fn libreoffice(job: &Job, src: &Path, out: &Path) -> Res<Option<String>> {
    let extension = out.extension().unwrap_or_default().to_string_lossy().into_owned();
    // Pictures inside the PDF keep every pixel.
    let pdf = |kind: &str| {
        format!(
            "pdf:{kind}_pdf_Export:{{\"UseLosslessCompression\":{{\"type\":\"boolean\",\"value\":\"true\"}},\
             \"ReduceImageResolution\":{{\"type\":\"boolean\",\"value\":\"false\"}},\
             \"ExportBookmarks\":{{\"type\":\"boolean\",\"value\":\"true\"}}}}"
        )
    };
    let filter = match extension.as_str() {
        "pdf" => pdf(match job.from.family {
            Family::Sheet => "calc",
            Family::Slides => "impress",
            _ => "writer",
        }),
        "docx" => "docx:MS Word 2007 XML".into(),
        "doc" => "doc:MS Word 97".into(),
        "odt" => "odt:writer8".into(),
        "rtf" => "rtf:Rich Text Format".into(),
        "txt" => "txt:Text (encoded):UTF8".into(),
        "html" => "html:HTML (StarWriter):EmbedImages".into(),
        "xlsx" => "xlsx:Calc MS Excel 2007 XML".into(),
        "xls" => "xls:MS Excel 97".into(),
        "pptx" => "pptx:Impress MS PowerPoint 2007 XML".into(),
        "ppt" => "ppt:MS PowerPoint 97".into(),
        "ods" => "ods:calc8".into(),
        "odp" => "odp:impress8".into(),
        other => other.to_string(),
    };
    let input = match src.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("html" | "htm") => Some("HTML (StarWriter)"),
        // Writer puts the text of a PDF in frames, and a text file would leave those out.
        Some("pdf") if extension == "txt" => Some("draw_pdf_import"),
        Some("pdf") => Some("writer_pdf_import"),
        Some("txt") => Some("Text (encoded):UTF8"),
        _ => None,
    };
    let mut src = src.to_path_buf();
    if job.from.id == "txt" {
        // LibreOffice guesses the encoding, so it gets a UTF-8 copy.
        let text = super::data::decode_text(&std::fs::read(&src).map_err(err("Cannot open the file"))?).into_owned();
        src = job.temp("source.txt");
        std::fs::write(&src, text).map_err(err("Cannot prepare the file"))?;
    }
    let made = run_libreoffice(job, &src, &filter, input)?;
    std::fs::rename(&made[0], out).map_err(err("Cannot save the result"))?;
    Ok(None)
}

/// Saves each sheet as CSV in the work folder. Returns the sheet names and paths.
pub fn libreoffice_to_csv(job: &Job) -> Res<Vec<(String, PathBuf)>> {
    // Comma, quotes, UTF-8, values as shown in the cells, all sheets.
    let filter = "csv:Text - txt - csv (StarCalc):44,34,76,1,,0,false,true,false,false,false,-1";
    let made = run_libreoffice(job, job.src, filter, None)?;
    // The files are called "<file>-<sheet>.csv".
    let start = job.src.file_stem().unwrap_or_default().to_string_lossy().chars().count() + 1;
    let mut files: Vec<(String, PathBuf)> = made
        .into_iter()
        .map(|p| (p.file_stem().unwrap_or_default().to_string_lossy().chars().skip(start).collect(), p))
        .collect();
    drop_empty_sheets(&mut files);
    if files.is_empty() { Err("The workbook is empty".into()) } else { Ok(files) }
}

fn drop_empty_sheets(files: &mut Vec<(String, PathBuf)>) {
    if files.len() > 1 {
        files.retain(|(_, p)| std::fs::read(p).is_ok_and(|b| b.iter().any(|c| !b"\xEF\xBB\xBF\r\n,".contains(c))));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_known_values() {
        assert_eq!(["", "f", "fo", "foo"].map(|s| super::base64(s.as_bytes())), ["", "Zg==", "Zm8=", "Zm9v"]);
    }
}
