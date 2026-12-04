#![windows_subsystem = "windows"]

// Memory Cleaner: a Rust rebuild of the memory-list cleaning features, on raw Win32 (no GUI crates)
// so the idle footprint stays tiny. Numbers and rules come from app/MECHANICS.md.
// ponytail: standby-list and low-priority commands use the public Windows values; combine-memory-lists is not implemented yet.

use std::{
    ffi::c_void,
    fs,
    mem::{size_of, zeroed},
    path::PathBuf,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};

// ---------- Win32 FFI ----------

#[repr(C)]
struct MemStatus {
    len: u32,
    load: u32,
    total_phys: u64,
    avail_phys: u64,
    total_page: u64,
    avail_page: u64,
    total_virt: u64,
    avail_virt: u64,
    avail_ext: u64,
}

#[repr(C)]
#[derive(Default)]
struct PerfInfo {
    cb: u32,
    commit_total: usize,
    commit_limit: usize,
    commit_peak: usize,
    phys_total: usize,
    phys_avail: usize,
    system_cache: usize,
    kernel_total: usize,
    kernel_paged: usize,
    kernel_nonpaged: usize,
    page_size: usize,
    handle_count: u32,
    process_count: u32,
    thread_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Luid {
    low: u32,
    high: i32,
}
#[repr(C)]
struct LuidAttr {
    luid: Luid,
    attr: u32,
}
#[repr(C)]
struct TokenPrivs {
    count: u32,
    privilege: LuidAttr,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    l: i32,
    t: i32,
    r: i32,
    b: i32,
}
#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}
#[repr(C)]
struct Msg {
    hwnd: isize,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    pt: Point,
    private: u32,
}
#[repr(C)]
struct WndClass {
    style: u32,
    proc_: unsafe extern "system" fn(isize, u32, usize, isize) -> isize,
    cls_extra: i32,
    wnd_extra: i32,
    instance: isize,
    icon: isize,
    cursor: isize,
    brush: isize,
    menu: *const u16,
    class: *const u16,
}
#[repr(C)]
struct PaintStruct {
    hdc: isize,
    erase: i32,
    rc: Rect,
    restore: i32,
    inc_update: i32,
    reserved: [u8; 32],
}
#[repr(C)]
struct NotifyIcon {
    cb: u32,
    hwnd: isize,
    id: u32,
    flags: u32,
    cb_msg: u32,
    icon: isize,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    timeout: u32,
    info_title: [u16; 64],
    info_flags: u32,
    guid: [u8; 16],
    balloon_icon: isize,
}

#[link(name = "kernel32")]
extern "system" {
    fn GlobalMemoryStatusEx(buf: *mut MemStatus) -> i32;
    fn GetCurrentProcess() -> isize;
    fn CloseHandle(h: isize) -> i32;
    fn GetModuleHandleW(name: *const u16) -> isize;
    fn K32EmptyWorkingSet(process: isize) -> i32;
    fn CreateMutexW(attr: *const c_void, owner: i32, name: *const u16) -> isize;
    fn GetLastError() -> u32;
}
#[link(name = "psapi")]
extern "system" {
    fn GetPerformanceInfo(info: *mut PerfInfo, cb: u32) -> i32;
}
#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(p: isize, access: u32, tok: *mut isize) -> i32;
    fn LookupPrivilegeValueW(sys: *const u16, name: *const u16, luid: *mut Luid) -> i32;
    fn RegOpenKeyExW(k: isize, sub: *const u16, opt: u32, sam: u32, out: *mut isize) -> i32;
    fn RegSetValueExW(k: isize, name: *const u16, res: u32, ty: u32, data: *const u8, len: u32) -> i32;
    fn RegDeleteValueW(k: isize, name: *const u16) -> i32;
    fn RegQueryValueExW(k: isize, name: *const u16, res: *const u32, ty: *mut u32, data: *mut u8, len: *mut u32) -> i32;
    fn RegCloseKey(k: isize) -> i32;
    fn AdjustTokenPrivileges(tok: isize, disable: i32, new: *const TokenPrivs, len: u32, prev: *mut c_void, ret: *mut u32) -> i32;
}
#[link(name = "ntdll")]
extern "system" {
    fn NtSetSystemInformation(class: u32, info: *mut c_void, len: u32) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn CreateSolidBrush(color: u32) -> isize;
    fn DeleteObject(o: isize) -> i32;
    fn SelectObject(dc: isize, o: isize) -> isize;
    fn GetStockObject(i: i32) -> isize;
    fn SetBkMode(dc: isize, mode: i32) -> i32;
    fn SetTextColor(dc: isize, c: u32) -> u32;
}
#[link(name = "shell32")]
extern "system" {
    fn IsUserAnAdmin() -> i32;
    fn ShellExecuteW(hwnd: isize, op: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> isize;
    fn Shell_NotifyIconW(msg: u32, data: *mut NotifyIcon) -> i32;
}
#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(vkey: i32) -> i16;
    fn RegisterClassW(c: *const WndClass) -> u16;
    fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: isize, menu: isize, inst: isize, param: *const c_void) -> isize;
    fn DefWindowProcW(h: isize, m: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(m: *mut Msg, h: isize, a: u32, b: u32) -> i32;
    fn TranslateMessage(m: *const Msg) -> i32;
    fn DispatchMessageW(m: *const Msg) -> isize;
    fn PostQuitMessage(code: i32);
    fn SetTimer(h: isize, id: usize, ms: u32, f: *const c_void) -> usize;
    fn KillTimer(h: isize, id: usize) -> i32;
    fn ShowWindow(h: isize, cmd: i32) -> i32;
    fn SetForegroundWindow(h: isize) -> i32;
    fn InvalidateRect(h: isize, r: *const Rect, erase: i32) -> i32;
    fn BeginPaint(h: isize, ps: *mut PaintStruct) -> isize;
    fn EndPaint(h: isize, ps: *const PaintStruct) -> i32;
    fn FillRect(dc: isize, r: *const Rect, brush: isize) -> i32;
    fn AdjustWindowRect(r: *mut Rect, style: u32, menu: i32) -> i32;
    fn LoadCursorW(inst: isize, name: *const u16) -> isize;
    fn LoadIconW(inst: isize, name: *const u16) -> isize;
    fn CreateIcon(inst: isize, w: i32, h: i32, planes: u8, bpp: u8, and: *const u8, xor: *const u8) -> isize;
    fn DestroyIcon(i: isize) -> i32;
    fn CreatePopupMenu() -> isize;
    fn AppendMenuW(m: isize, flags: u32, id: usize, s: *const u16) -> i32;
    fn TrackPopupMenu(m: isize, flags: u32, x: i32, y: i32, r: i32, h: isize, rc: *const Rect) -> i32;
    fn DestroyMenu(m: isize) -> i32;
    fn GetCursorPos(p: *mut Point) -> i32;
    fn MessageBoxW(h: isize, text: *const u16, cap: *const u16, flags: u32) -> i32;
    fn RegisterWindowMessageW(s: *const u16) -> u32;
    fn FindWindowW(class: *const u16, title: *const u16) -> isize;
    fn PostMessageW(h: isize, m: u32, w: usize, l: isize) -> i32;
}

const VK_MBUTTON: i32 = 0x04;
const WM_APP_TRAY: u32 = 0x8001;
const ADMIN_MSG: &str = "Required administrator privileges. Please run the program as administrator.";
const CLASS: &str = "MemoryCleanerWnd";

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

// ---------- start with Windows (HKCU Run key; the registry is the source of truth) ----------

fn run_key(f: impl FnOnce(isize) -> bool) -> bool {
    unsafe {
        let mut k = 0;
        if RegOpenKeyExW(0x8000_0001u32 as i32 as isize, w(r"Software\Microsoft\Windows\CurrentVersion\Run").as_ptr(), 0, 3, &mut k) != 0 {
            return false;
        }
        let ok = f(k);
        RegCloseKey(k);
        ok
    }
}

fn autostart_on() -> bool {
    run_key(|k| unsafe { RegQueryValueExW(k, w(CLASS).as_ptr(), null(), null_mut(), null_mut(), null_mut()) == 0 })
}

fn set_autostart(on: bool) {
    run_key(|k| unsafe {
        if !on {
            return RegDeleteValueW(k, w(CLASS).as_ptr()) == 0;
        }
        let Ok(exe) = std::env::current_exe() else { return false };
        let v = w(&format!("\"{}\"", exe.display()));
        RegSetValueExW(k, w(CLASS).as_ptr(), 0, 1, v.as_ptr() as *const u8, v.len() as u32 * 2) == 0
    });
}

// ---------- memory + cleaning ----------

fn mem_status() -> MemStatus {
    let mut s: MemStatus = unsafe { zeroed() };
    s.len = size_of::<MemStatus>() as u32;
    unsafe { GlobalMemoryStatusEx(&mut s) };
    s
}

fn perf_info() -> PerfInfo {
    let mut p = PerfInfo::default();
    let cb = size_of::<PerfInfo>() as u32;
    p.cb = cb;
    unsafe { GetPerformanceInfo(&mut p, cb) };
    p
}

fn memory_percent() -> u32 {
    let m = mem_status();
    if m.total_phys == 0 {
        return 0;
    }
    ((m.total_phys.saturating_sub(m.avail_phys) as f64 / m.total_phys as f64) * 100.0).round() as u32
}

fn enable_privilege(name: &str) {
    unsafe {
        let mut tok = 0isize;
        if OpenProcessToken(GetCurrentProcess(), 0x20, &mut tok) == 0 {
            return;
        }
        let mut luid = Luid { low: 0, high: 0 };
        if LookupPrivilegeValueW(null(), w(name).as_ptr(), &mut luid) != 0 {
            let tp = TokenPrivs { count: 1, privilege: LuidAttr { luid, attr: 2 } };
            AdjustTokenPrivileges(tok, 0, &tp, 0, null_mut(), null_mut());
        }
        CloseHandle(tok);
    }
}

fn memory_list(command: u32) -> bool {
    let mut c = command;
    unsafe { NtSetSystemInformation(80, &mut c as *mut u32 as *mut c_void, 4) == 0 }
}

#[derive(Clone, Copy, PartialEq)]
struct Regions {
    working: bool,
    modified: bool,
    standby: bool,
    low_standby: bool,
}

impl Regions {
    const DEFAULT: Regions = Regions { working: true, modified: true, standby: false, low_standby: false };
    const FULL: Regions = Regions { working: true, modified: true, standby: true, low_standby: true };
}

fn clean(r: Regions) -> Result<(), String> {
    enable_privilege("SeProfileSingleProcessPrivilege");
    enable_privilege("SeIncreaseQuotaPrivilege");
    for (on, cmd) in [(r.working, 2), (r.modified, 3), (r.standby, 4), (r.low_standby, 5)] {
        if on && !memory_list(cmd) {
            return Err(ADMIN_MSG.into());
        }
    }
    Ok(())
}

// ---------- settings ----------

#[derive(Clone, PartialEq)]
struct Settings {
    interval: u32,
    auto_on: bool,
    auto_standby: bool,
    hotkey_on: bool,
    manual: Regions,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { interval: 30, auto_on: false, auto_standby: false, hotkey_on: true, manual: Regions::DEFAULT }
    }
}

fn settings_path() -> PathBuf {
    PathBuf::from(std::env::var("APPDATA").unwrap_or_else(|_| ".".into())).join("memreduct-rs").join("settings.txt")
}

fn load_settings() -> Settings {
    let mut s = Settings::default();
    let Ok(text) = fs::read_to_string(settings_path()) else { return s };
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let b = v == "1";
        match k {
            "interval" => s.interval = v.parse::<u32>().unwrap_or(30).clamp(1, 1440),
            "auto_on" => s.auto_on = b,
            "auto_standby" => s.auto_standby = b,
            "hotkey_on" => s.hotkey_on = b,
            "m_working" => s.manual.working = b,
            "m_modified" => s.manual.modified = b,
            "m_standby" => s.manual.standby = b,
            "m_low" => s.manual.low_standby = b,
            _ => {}
        }
    }
    s
}

fn save_settings(s: &Settings) {
    let p = settings_path();
    if let Some(dir) = p.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let b = |x: bool| if x { "1" } else { "0" };
    let _ = fs::write(
        p,
        format!(
            "interval={}\nauto_on={}\nauto_standby={}\nhotkey_on={}\nm_working={}\nm_modified={}\nm_standby={}\nm_low={}\n",
            s.interval, b(s.auto_on), b(s.auto_standby), b(s.hotkey_on),
            b(s.manual.working), b(s.manual.modified), b(s.manual.standby), b(s.manual.low_standby),
        ),
    );
}

// ---------- tray icon ----------

// 3x5 pixel digits, one row per entry (bit 2 = left column).
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];
const ICON_N: usize = 32;

// Memory percentage as solid white digits on a dark square, as a 32x32 BGRA icon.
fn make_icon(percent: u32) -> isize {
    let n = ICON_N;
    let mut px = vec![0u8; n * n * 4];
    for p in px.chunks_exact_mut(4) {
        p.copy_from_slice(&[26, 24, 24, 255]);
    }
    let p = percent.min(100);
    let text: Vec<u8> = if p >= 100 { vec![1, 0, 0] } else if p >= 10 { vec![(p / 10) as u8, (p % 10) as u8] } else { vec![p as u8] };
    let sc = if text.len() == 3 { 2 } else { 3 };
    let (gw, gh) = (3 * sc, 5 * sc);
    let width = text.len() * gw + (text.len() - 1) * sc;
    let (x0, y0) = ((n - width) / 2, (n - gh) / 2);
    for (k, d) in text.iter().enumerate() {
        for (row, bits) in DIGITS[*d as usize].iter().enumerate() {
            for col in 0..3 {
                if bits & (0b100 >> col) != 0 {
                    for dy in 0..sc {
                        for dx in 0..sc {
                            let i = ((y0 + row * sc + dy) * n + x0 + k * (gw + sc) + col * sc + dx) * 4;
                            px[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
                        }
                    }
                }
            }
        }
    }
    let and = vec![0u8; n * n / 8];
    unsafe { CreateIcon(GetModuleHandleW(null()), n as i32, n as i32, 1, 32, and.as_ptr(), px.as_ptr()) }
}

fn tray(op: u32, percent: u32) {
    let s = st();
    let mut nd: NotifyIcon = unsafe { zeroed() };
    nd.cb = size_of::<NotifyIcon>() as u32;
    nd.hwnd = s.hidden;
    nd.id = 1;
    if op != 2 {
        let icon = make_icon(percent);
        nd.flags = 7;
        nd.cb_msg = WM_APP_TRAY;
        nd.icon = icon;
        for (d, c) in nd.tip.iter_mut().take(127).zip(format!("Memory in use: {}%", percent).encode_utf16()) {
            *d = c;
        }
        unsafe { Shell_NotifyIconW(op, &mut nd) };
        if s.icon != 0 {
            unsafe { DestroyIcon(s.icon) };
        }
        s.icon = icon;
    } else {
        unsafe { Shell_NotifyIconW(op, &mut nd) };
    }
}

// ---------- state ----------

struct State {
    s: Settings,
    status: String,
    status_err: bool,
    last_auto: Instant,
    mid_down: bool,
    tray_percent: u32,
    hidden: isize,
    main: isize,
    icon: isize,
    taskbar_msg: u32,
    fonts: [isize; 3],
    hover: usize,
    tracking: bool,
    sc: f32,
}

static mut ST: Option<State> = None;

// ponytail: single UI thread owns all state; a plain static is enough.
fn st() -> &'static mut State {
    unsafe { (*std::ptr::addr_of_mut!(ST)).as_mut().unwrap() }
}

fn trim() {
    unsafe { K32EmptyWorkingSet(GetCurrentProcess()) };
}

fn run_clean(r: Regions) {
    let before = mem_status().avail_phys;
    let s = st();
    match clean(r) {
        Ok(()) => {
            let freed = mem_status().avail_phys.saturating_sub(before);
            s.status = format!("Memory was released: {:.0} MB freed", freed as f64 / 1_048_576.0);
            s.status_err = false;
        }
        Err(e) => {
            s.status = e;
            s.status_err = true;
        }
    }
    s.last_auto = Instant::now();
    if s.main != 0 {
        unsafe { InvalidateRect(s.main, null(), 0) };
    }
}

fn tick() {
    let s = st();
    let down = unsafe { GetAsyncKeyState(VK_MBUTTON) } as u16 & 0x8000 != 0;
    if down && !s.mid_down && s.s.hotkey_on {
        run_clean(Regions::DEFAULT);
    }
    s.mid_down = down;
    if s.s.auto_on && s.last_auto.elapsed() >= Duration::from_secs(s.s.interval as u64 * 60) {
        let a = s.s.auto_standby;
        run_clean(Regions { working: true, modified: a, standby: a, low_standby: a });
    }
    let p = memory_percent();
    if p != s.tray_percent {
        s.tray_percent = p;
        tray(1, p);
    }
    trim();
}

// ---------- main window (owner-drawn, created on demand, destroyed on close) ----------

#[repr(C)]
struct TrackMouse {
    cb: u32,
    flags: u32,
    hwnd: isize,
    hover: u32,
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(dc: isize) -> isize;
    fn CreateCompatibleBitmap(dc: isize, w: i32, h: i32) -> isize;
    fn BitBlt(dst: isize, x: i32, y: i32, w: i32, h: i32, src: isize, sx: i32, sy: i32, rop: u32) -> i32;
    fn DeleteDC(dc: isize) -> i32;
    fn RoundRect(dc: isize, l: i32, t: i32, r: i32, b: i32, rw: i32, rh: i32) -> i32;
    fn Ellipse(dc: isize, l: i32, t: i32, r: i32, b: i32) -> i32;
    fn CreateFontW(h: i32, w: i32, esc: i32, ori: i32, weight: i32, it: u32, ul: u32, so: u32, cs: u32, op: u32, cp: u32, q: u32, pf: u32, face: *const u16) -> isize;
}
#[link(name = "user32")]
extern "system" {
    fn GetClientRect(h: isize, r: *mut Rect) -> i32;
    fn DrawTextW(dc: isize, s: *const u16, n: i32, r: *mut Rect, flags: u32) -> i32;
    fn SetCursor(c: isize) -> isize;
    fn TrackMouseEvent(t: *mut TrackMouse) -> i32;
    fn SetProcessDPIAware() -> i32;
    fn GetDpiForSystem() -> u32;
}
#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(h: isize, attr: u32, v: *const c_void, n: u32) -> i32;
}

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | g << 8 | b << 16
}
const C_BG: u32 = rgb(30, 30, 32);
const C_CARD: u32 = rgb(44, 46, 52);
const C_HOVER: u32 = rgb(54, 57, 65);
const C_TRACK: u32 = rgb(74, 76, 86);
const C_TEXT: u32 = rgb(230, 230, 230);
const C_MUTED: u32 = rgb(150, 150, 155);
const C_ACCENT: u32 = rgb(90, 180, 230);

// Clickable rows: (id, top, height) in 96-dpi units; all span x 12..332.
const ITEMS: [(usize, i32, i32); 10] = [
    (1, 262, 36),
    (2, 346, 26),
    (3, 372, 26),
    (4, 398, 26),
    (5, 424, 26),
    (6, 478, 26),
    (7, 504, 26),
    (8, 530, 26),
    (9, 556, 26),
    (10, 582, 26),
];

fn label(id: usize) -> &'static str {
    match id {
        2 => "Working sets",
        3 => "Modified page list",
        4 => "Standby list",
        5 => "Standby list (low priority)",
        6 => "Clean automatically",
        7 => "Clean every",
        8 => "Allow standby lists on auto clean",
        10 => "Start with Windows",
        _ => "Middle-click to clean",
    }
}

fn checked(s: &Settings, id: usize) -> bool {
    match id {
        2 => s.manual.working,
        3 => s.manual.modified,
        4 => s.manual.standby,
        5 => s.manual.low_standby,
        6 => s.auto_on,
        8 => s.auto_standby,
        10 => autostart_on(),
        _ => s.hotkey_on,
    }
}

fn set_flag(s: &mut Settings, id: usize, v: bool) {
    match id {
        2 => s.manual.working = v,
        3 => s.manual.modified = v,
        4 => s.manual.standby = v,
        5 => s.manual.low_standby = v,
        6 => s.auto_on = v,
        8 => s.auto_standby = v,
        _ => s.hotkey_on = v,
    }
}

// Scales 96-dpi layout units to device pixels.
fn d(x: i32) -> i32 {
    (x as f32 * st().sc).round() as i32
}

unsafe fn rrect(dc: isize, l: i32, t: i32, r: i32, b: i32, rad: i32, col: u32) {
    let br = CreateSolidBrush(col);
    let (ob, op) = (SelectObject(dc, br), SelectObject(dc, GetStockObject(8)));
    RoundRect(dc, d(l), d(t), d(r), d(b), d(rad) * 2, d(rad) * 2);
    SelectObject(dc, op);
    SelectObject(dc, ob);
    DeleteObject(br);
}

unsafe fn circle(dc: isize, l: i32, t: i32, r: i32, b: i32, col: u32) {
    let br = CreateSolidBrush(col);
    let (ob, op) = (SelectObject(dc, br), SelectObject(dc, GetStockObject(8)));
    Ellipse(dc, d(l), d(t), d(r), d(b));
    SelectObject(dc, op);
    SelectObject(dc, ob);
    DeleteObject(br);
}

// align: 0 left, 1 center, 2 right. Single line, vertically centred, ellipsis when too long.
unsafe fn txt(dc: isize, font: isize, col: u32, l: i32, t: i32, r: i32, b: i32, align: u32, s: &str) {
    SelectObject(dc, font);
    SetTextColor(dc, col);
    let v: Vec<u16> = s.encode_utf16().collect();
    let mut rc = Rect { l: d(l), t: d(t), r: d(r), b: d(b) };
    DrawTextW(dc, v.as_ptr(), v.len() as i32, &mut rc, align | 0x24 | 0x800 | 0x8000);
}

fn gb(b: u64) -> f64 {
    b as f64 / 1_073_741_824.0
}

fn paint(hwnd: isize) {
    unsafe {
        let s = st();
        let [reg, bold, small] = s.fonts;
        let mut ps: PaintStruct = zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut rc = Rect { l: 0, t: 0, r: 0, b: 0 };
        GetClientRect(hwnd, &mut rc);
        // Draw off-screen, then copy once: no flicker.
        let dc = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, rc.r, rc.b);
        let old = SelectObject(dc, bmp);
        SetBkMode(dc, 1);
        let bg = CreateSolidBrush(C_BG);
        FillRect(dc, &rc, bg);
        DeleteObject(bg);

        let m = mem_status();
        let perf = perf_info();
        let total = m.total_phys.max(1);
        let ptotal = m.total_page.max(1);
        let sys = (perf.system_cache as u64).saturating_mul(perf.page_size as u64).min(total);
        let cards = [
            ("Physical memory", total.saturating_sub(m.avail_phys), total),
            ("Virtual memory", ptotal.saturating_sub(m.avail_page), ptotal),
            ("System working set", sys, total),
        ];
        for (i, (title, used, tot)) in cards.iter().enumerate() {
            let y = 12 + i as i32 * 82;
            let frac = (*used as f64 / *tot as f64).clamp(0.0, 1.0);
            let col = if frac > 0.85 { rgb(232, 105, 105) } else if frac > 0.70 { rgb(236, 182, 84) } else { C_ACCENT };
            rrect(dc, 12, y, 332, y + 76, 8, C_CARD);
            txt(dc, bold, C_TEXT, 26, y + 8, 220, y + 30, 0, title);
            txt(dc, bold, col, 220, y + 8, 318, y + 30, 2, &format!("{:.0}%", frac * 100.0));
            rrect(dc, 26, y + 36, 318, y + 44, 4, C_TRACK);
            let fw = ((292.0 * frac) as i32).max(if frac > 0.0 { 8 } else { 0 });
            if fw > 0 {
                rrect(dc, 26, y + 36, 26 + fw, y + 44, 4, col);
            }
            txt(dc, small, C_MUTED, 26, y + 50, 318, y + 68, 0,
                &format!("Used {:.1} GB   ·   Free {:.1} GB   ·   Total {:.1} GB", gb(*used), gb(tot - used), gb(*tot)));
        }

        // Clean button.
        rrect(dc, 12, 262, 332, 298, 8, if s.hover == 1 { rgb(125, 203, 246) } else { C_ACCENT });
        txt(dc, bold, rgb(18, 24, 32), 12, 262, 332, 298, 1, "Clean memory");
        if !s.status.is_empty() {
            txt(dc, small, if s.status_err { rgb(240, 120, 120) } else { rgb(130, 214, 140) }, 14, 302, 330, 322, 0, &s.status);
        }

        txt(dc, small, C_MUTED, 14, 326, 330, 344, 0, "CLEAN REGIONS");
        txt(dc, small, C_MUTED, 14, 456, 330, 474, 0, "AUTOMATION");
        for &(id, y, h) in &ITEMS[1..] {
            if s.hover == id {
                rrect(dc, 12, y, 332, y + h, 6, C_HOVER);
            }
            txt(dc, reg, C_TEXT, 24, y, 250, y + h, 0, label(id));
            if id == 7 {
                txt(dc, bold, C_ACCENT, 200, y, 320, y + h, 2, &format!("{} min", s.s.interval));
            } else {
                let on = checked(&s.s, id);
                rrect(dc, 284, y + 5, 320, y + 21, 8, if on { C_ACCENT } else { C_TRACK });
                let kx = if on { 306 } else { 286 };
                circle(dc, kx, y + 7, kx + 12, y + 19, rgb(255, 255, 255));
            }
        }

        BitBlt(hdc, 0, 0, rc.r, rc.b, dc, 0, 0, 0x00CC_0020);
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        EndPaint(hwnd, &ps);
    }
}

fn hit(lp: isize) -> usize {
    let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
    for &(id, t, h) in &ITEMS {
        if x >= d(12) && x < d(332) && y >= d(t) && y < d(t + h) {
            return id;
        }
    }
    0
}

fn click(id: usize, hwnd: isize) {
    let s = st();
    match id {
        1 => {
            let r = s.s.manual;
            run_clean(r);
            return;
        }
        7 => {
            const STEPS: [u32; 9] = [1, 5, 10, 15, 30, 60, 120, 360, 1440];
            s.s.interval = *STEPS.iter().find(|&&v| v > s.s.interval).unwrap_or(&1);
        }
        10 => {
            set_autostart(!autostart_on());
            unsafe { InvalidateRect(hwnd, null(), 0) };
            return;
        }
        2..=6 | 8 | 9 => {
            let on = !checked(&s.s, id);
            let had = s.s.manual.standby || s.s.manual.low_standby || s.s.auto_standby;
            set_flag(&mut s.s, id, on);
            if on && !had && matches!(id, 4 | 5 | 8) {
                let ask = w("Cleaning the standby and modified lists can freeze the computer for about a minute. Keep it on?");
                if unsafe { MessageBoxW(hwnd, ask.as_ptr(), w("Standby list").as_ptr(), 0x34) } != 6 {
                    set_flag(&mut s.s, id, false);
                }
            }
        }
        _ => return,
    }
    save_settings(&s.s);
    unsafe { InvalidateRect(hwnd, null(), 0) };
}

fn font(px: i32, weight: i32) -> isize {
    unsafe { CreateFontW(-d(px), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, w("Segoe UI").as_ptr()) }
}

fn show_main() {
    let s = st();
    unsafe {
        if s.main != 0 {
            ShowWindow(s.main, 9);
            SetForegroundWindow(s.main);
            return;
        }
        let style = 0x00C0_0000 | 0x8_0000 | 0x2_0000; // caption, system menu, minimize button
        let mut rc = Rect { l: 0, t: 0, r: d(344), b: d(616) };
        AdjustWindowRect(&mut rc, style, 0);
        let hw = CreateWindowExW(0, w(CLASS).as_ptr(), w("Memory Cleaner").as_ptr(), style, 0x8000_0000u32 as i32, 0x8000_0000u32 as i32, rc.r - rc.l, rc.b - rc.t, 0, 0, GetModuleHandleW(null()), null());
        s.main = hw;
        s.fonts = [font(14, 400), font(14, 700), font(12, 400)];
        // Dark title bar (attr 20) in the window's background colour (attr 35, Windows 11).
        DwmSetWindowAttribute(hw, 20, &1i32 as *const i32 as *const c_void, 4);
        DwmSetWindowAttribute(hw, 35, &C_BG as *const u32 as *const c_void, 4);
        SetTimer(hw, 2, 1000, null());
        ShowWindow(hw, 5);
        SetForegroundWindow(hw);
    }
}

// ---------- window procedure (shared by the hidden tray window and the main window) ----------

unsafe extern "system" fn wndproc(hwnd: isize, msg: u32, wp: usize, lp: isize) -> isize {
    let s = match (*std::ptr::addr_of!(ST)).as_ref() {
        Some(_) => st(),
        None => return DefWindowProcW(hwnd, msg, wp, lp),
    };
    if hwnd == s.hidden {
        match msg {
            0x113 => tick(), // WM_TIMER
            WM_APP_TRAY => match (lp as u32) & 0xFFFF {
                0x202 => {
                    show_main();
                    trim();
                }
                0x205 => {
                    let menu = CreatePopupMenu();
                    for (id, t) in [(101, "Show"), (102, "Clean memory"), (104, "Start with Windows"), (103, "Exit")] {
                        AppendMenuW(menu, if id == 104 && autostart_on() { 8 } else { 0 }, id, w(t).as_ptr()); // 8 = MF_CHECKED
                    }
                    let mut p = Point { x: 0, y: 0 };
                    GetCursorPos(&mut p);
                    SetForegroundWindow(hwnd);
                    let cmd = TrackPopupMenu(menu, 0x180, p.x, p.y, 0, hwnd, null()); // TPM_RETURNCMD | TPM_RIGHTBUTTON
                    DestroyMenu(menu);
                    match cmd {
                        101 => show_main(),
                        102 => {
                            let r = s.s.manual;
                            run_clean(r);
                        }
                        104 => set_autostart(!autostart_on()),
                        103 => {
                            tray(2, 0);
                            PostQuitMessage(0);
                        }
                        _ => {}
                    }
                    trim();
                }
                _ => {}
            },
            _ if msg == s.taskbar_msg => tray(0, s.tray_percent), // explorer restarted
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        return 0;
    }
    match msg {
        0x0F => paint(hwnd),   // WM_PAINT
        0x14 => return 1,      // WM_ERASEBKGND: the paint covers everything
        0x113 => {
            InvalidateRect(hwnd, null(), 0);
        }
        0x200 => {
            // WM_MOUSEMOVE: hover highlight
            let id = hit(lp);
            if id != s.hover {
                s.hover = id;
                InvalidateRect(hwnd, null(), 0);
            }
            if !s.tracking {
                let mut t = TrackMouse { cb: size_of::<TrackMouse>() as u32, flags: 2, hwnd, hover: 0 };
                s.tracking = TrackMouseEvent(&mut t) != 0;
            }
        }
        0x2A3 => {
            // WM_MOUSELEAVE
            s.tracking = false;
            s.hover = 0;
            InvalidateRect(hwnd, null(), 0);
        }
        0x20 if s.hover != 0 && (lp as u32 & 0xFFFF) == 1 => {
            SetCursor(LoadCursorW(0, 32649 as *const u16)); // hand over clickable rows
            return 1;
        }
        0x201 => click(hit(lp), hwnd), // WM_LBUTTONDOWN
        2 => {
            // WM_DESTROY: closing just destroys the window; the tray keeps running.
            KillTimer(hwnd, 2);
            for f in s.fonts {
                DeleteObject(f);
            }
            s.main = 0;
            s.hover = 0;
            s.tracking = false;
            trim();
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

// ---------- startup ----------

// Normal start: if not elevated, relaunch as administrator (UAC prompt). Returns true when a copy was started.
fn relaunch_elevated(args: &[String]) -> bool {
    if unsafe { IsUserAnAdmin() } != 0 {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    let r = unsafe { ShellExecuteW(0, w("runas").as_ptr(), w(&exe.to_string_lossy()).as_ptr(), w(&args[1..].join(" ")).as_ptr(), null(), 1) };
    r > 32
}

fn main() {
    let args: Vec<String> = std::env::args().collect();

    // Command line, like the original: -clean (default regions) and -clean:full (all regions).
    if args.iter().any(|a| a == "-clean" || a == "-clean:full") {
        let _ = clean(if args.iter().any(|a| a == "-clean:full") { Regions::FULL } else { Regions::DEFAULT });
        return;
    }
    if relaunch_elevated(&args) {
        return;
    }
    drop(args);

    unsafe {
        // Single instance: the mutex lives until the process exits. A second copy just asks the first to show its window.
        CreateMutexW(null(), 0, w("MemoryCleanerSingleInstance").as_ptr());
        if GetLastError() == 183 {
            // ERROR_ALREADY_EXISTS; 0x202 = WM_LBUTTONUP, same as a tray click
            let other = FindWindowW(w(CLASS).as_ptr(), w("Memory Cleaner tray").as_ptr());
            PostMessageW(other, WM_APP_TRAY, 0, 0x202);
            return;
        }
        SetProcessDPIAware();
        let inst = GetModuleHandleW(null());
        let class = w(CLASS);
        let wc = WndClass {
            style: 0,
            proc_: wndproc,
            cls_extra: 0,
            wnd_extra: 0,
            instance: inst,
            icon: LoadIconW(inst, 1 as *const u16),
            cursor: LoadCursorW(0, 32512 as *const u16),
            brush: 6,
            menu: null(),
            class: class.as_ptr(),
        };
        RegisterClassW(&wc);
        ST = Some(State {
            s: load_settings(),
            status: String::new(),
            status_err: false,
            last_auto: Instant::now(),
            mid_down: false,
            tray_percent: memory_percent(),
            hidden: 0,
            main: 0,
            icon: LoadIconW(inst, 1 as *const u16),
            taskbar_msg: RegisterWindowMessageW(w("TaskbarCreated").as_ptr()),
            fonts: [0; 3],
            hover: 0,
            tracking: false,
            sc: GetDpiForSystem() as f32 / 96.0,
        });
        let hidden = CreateWindowExW(0, class.as_ptr(), w("Memory Cleaner tray").as_ptr(), 0, 0, 0, 0, 0, 0, 0, inst, null());
        st().hidden = hidden;
        tray(0, st().tray_percent);
        SetTimer(hidden, 1, 1000, null());
        trim();
        let mut m: Msg = zeroed();
        while GetMessageW(&mut m, 0, 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}
