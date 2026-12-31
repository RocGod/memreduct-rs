#![windows_subsystem = "windows"]

// Memory Cleaner: a Rust rebuild of the memory-list cleaning features, on raw Win32 (no GUI crates)
// so the idle footprint stays tiny. Numbers and rules come from app/MECHANICS.md.
// ponytail: tray icon transparency/antialiasing options from the original are not implemented; tooltip refreshes only when the % changes.

mod lang;
use lang::{f, tr};

use std::{
    ffi::c_void,
    fs,
    io::Write,
    mem::{size_of, zeroed},
    path::PathBuf,
    ptr::{null, null_mut},
    sync::Mutex,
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
    fn FindFirstVolumeW(buf: *mut u16, len: u32) -> isize;
    fn FindNextVolumeW(h: isize, buf: *mut u16, len: u32) -> i32;
    fn FindVolumeClose(h: isize) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, sec: *const c_void, disp: u32, flags: u32, tmpl: isize) -> isize;
    fn FlushFileBuffers(h: isize) -> i32;
    fn GetLocalTime(t: *mut [u16; 8]);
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
    fn RegisterHotKey(h: isize, id: i32, mods: u32, vk: u32) -> i32;
    fn UnregisterHotKey(h: isize, id: i32) -> i32;
    fn SetWindowPos(h: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
}

#[link(name = "winhttp")]
extern "system" {
    fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> isize;
    fn WinHttpConnect(ses: isize, server: *const u16, port: u16, reserved: u32) -> isize;
    fn WinHttpOpenRequest(conn: isize, verb: *const u16, path: *const u16, version: *const u16, referrer: *const u16, accept: *const *const u16, flags: u32) -> isize;
    fn WinHttpSendRequest(req: isize, headers: *const u16, hlen: u32, optional: *const c_void, olen: u32, total: u32, ctx: usize) -> i32;
    fn WinHttpReceiveResponse(req: isize, reserved: *const c_void) -> i32;
    fn WinHttpQueryHeaders(req: isize, level: u32, name: *const u16, buf: *mut c_void, len: *mut u32, index: *mut u32) -> i32;
    fn WinHttpReadData(req: isize, buf: *mut c_void, n: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(h: isize) -> i32;
}

const VK_MBUTTON: i32 = 0x04;
const WM_APP_TRAY: u32 = 0x8001;
const WM_APP_UPDATE: u32 = 0x8002;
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

// (title, used, total) for physical memory, page file and system cache.
fn usage() -> [(&'static str, u64, u64); 3] {
    let (m, perf) = (mem_status(), perf_info());
    let (total, ptotal) = (m.total_phys.max(1), m.total_page.max(1));
    let sys = (perf.system_cache as u64).saturating_mul(perf.page_size as u64).min(total);
    [
        (tr("Physical memory"), total.saturating_sub(m.avail_phys), total),
        (tr("Page file"), ptotal.saturating_sub(m.avail_page), ptotal),
        (tr("System cache"), sys, total),
    ]
}

fn pct(used: u64, total: u64) -> u32 {
    (used as f64 / total.max(1) as f64 * 100.0).round() as u32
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

fn nt(class: u32, p: *mut c_void, len: u32) -> bool {
    unsafe { NtSetSystemInformation(class, p, len) == 0 }
}

fn memory_list(command: u32) -> bool {
    let mut c = command;
    nt(80, &mut c as *mut u32 as *mut c_void, 4)
}

// Flushes every volume's write cache (the original does this through the mount manager; this enumerates the same volumes).
fn flush_volumes() {
    unsafe {
        let mut name = [0u16; 64];
        let h = FindFirstVolumeW(name.as_mut_ptr(), 64);
        if h == -1 {
            return;
        }
        loop {
            let n = name.iter().position(|&c| c == 0).unwrap_or(1);
            name[n - 1] = 0; // "\\?\Volume{..}\" -> "\\?\Volume{..}": open the volume, not its root directory
            let v = CreateFileW(name.as_ptr(), 0x4000_0000, 3, null(), 3, 0, 0);
            if v != -1 {
                FlushFileBuffers(v);
                CloseHandle(v);
            }
            if FindNextVolumeW(h, name.as_mut_ptr(), 64) == 0 {
                break;
            }
        }
        FindVolumeClose(h);
    }
}

// Region bits are the original's REDUCT_* values (1 << index into this list).
const REGIONS: [&str; 8] = ["Working set", "System file cache", "Standby list (priority 0)", "Standby list", "Modified page list", "Combine memory lists", "Registry cache", "Modified file cache"];
const MASK_FREEZES: u32 = 0b0001_1000; // standby + modified lists

fn region_names(mask: u32) -> String {
    (0..8).filter(|i| mask & 1 << i != 0).map(|i| tr(REGIONS[i])).collect::<Vec<_>>().join(", ")
}

// Runs the selected regions in the original's order. Ok = names of regions Windows refused (e.g. unsupported on this version).
fn clean(mask: u32) -> Result<Vec<&'static str>, String> {
    if unsafe { IsUserAnAdmin() } == 0 {
        return Err(tr("Required administrator privileges. Please run the program as administrator.").into());
    }
    enable_privilege("SeProfileSingleProcessPrivilege");
    enable_privilege("SeIncreaseQuotaPrivilege");
    let mut file_cache = [0usize; 8]; // SYSTEM_FILECACHE_INFORMATION: min/max working set = MAXSIZE_T drops the cache
    file_cache[3] = usize::MAX;
    file_cache[4] = usize::MAX;
    let mut combine = [0usize; 3]; // MEMORY_COMBINE_INFORMATION_EX, zeroed
    let mut failed = vec![];
    for i in [0, 1, 7, 4, 3, 2, 6, 5] {
        if mask & 1 << i == 0 {
            continue;
        }
        let ok = match i {
            0 => memory_list(2),
            1 => nt(81, file_cache.as_mut_ptr() as *mut c_void, 64),
            7 => {
                flush_volumes();
                true
            }
            4 => memory_list(3),
            3 => memory_list(4),
            2 => memory_list(5),
            6 => nt(155, null_mut(), 0),
            _ => nt(130, combine.as_mut_ptr() as *mut c_void, 24),
        };
        if !ok {
            failed.push(REGIONS[i]);
        }
    }
    Ok(failed)
}

// ---------- settings ----------

// Booleans live in one array so loading, saving and the UI toggles share one code path.
// Indices 0..8 are the cleaning regions (bit i of the mask).
const B_STB: usize = 3;
const B_MOD: usize = 4;
const B_ATHRESH: usize = 8;
const B_ATIMER: usize = 9;
const B_ASTB: usize = 10;
const B_BALLOON: usize = 11;
const B_SOUND: usize = 12;
const B_LOG: usize = 13;
const B_CONFIRM: usize = 14;
const B_TOP: usize = 15;
const B_MIN: usize = 16;
const B_HOTKEY: usize = 17;
const B_MID: usize = 18;
const B_TRAYBG: usize = 19;
const B_AUTOSTART: usize = 20; // virtual: the registry is the source of truth
const B_AUTOUPD: usize = 21;
const NB: usize = 22;
const BNAMES: [&str; NB] = [
    "r_ws", "r_sfc", "r_low", "r_stb", "r_mod", "r_comb", "r_reg", "r_mfc", "a_thresh", "a_timer", "a_standby", "balloon", "sound", "log",
    "confirm", "ontop", "minimized", "hotkey", "midclick", "traybg", "", "autoupdate",
];
const BDEFAULT: [bool; NB] = [
    true, true, true, false, false, true, true, true, false, false, false, true, true, false, true, false, false, false, true, true, false, true,
];

// Numbers: timer minutes, threshold %, warning %, danger %, hotkey F-key index (Ctrl+F1..F12).
const N_INT: usize = 0;
const N_THR: usize = 1;
const N_WARN: usize = 2;
const N_DANGER: usize = 3;
const N_HK: usize = 4;
const N_LANG: usize = 5; // 0 = follow Windows, 1.. = lang::NAMES
const NN: usize = 6;
const NNAMES: [&str; NN] = ["interval", "threshold", "warn", "danger", "hotkey_fn", "lang"];
const NDEFAULT: [u32; NN] = [30, 90, 70, 90, 0, 0];
const STEPS: [&[u32]; NN] = [
    &[1, 5, 10, 15, 30, 60, 120, 360, 1440],
    &[50, 60, 70, 80, 85, 90, 95],
    &[50, 60, 65, 70, 75, 80],
    &[80, 85, 90, 95, 98],
    &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
    &[0, 1, 2, 3, 4],
];

#[derive(Clone, PartialEq)]
struct Settings {
    b: [bool; NB],
    n: [u32; NN],
    skip: String, // release tag the user declined; automatic checks do not ask about it again
}

impl Default for Settings {
    fn default() -> Self {
        Settings { b: BDEFAULT, n: NDEFAULT, skip: String::new() }
    }
}

fn mask(s: &Settings) -> u32 {
    (0..8).filter(|&i| s.b[i]).fold(0, |m, i| m | 1 << i)
}

// The original's two triggers: memory-use threshold (30 s cooldown) and a timer measured from the last clean.
fn auto_due(s: &Settings, percent: u32, since_last_clean: u64) -> bool {
    (s.b[B_ATHRESH] && percent >= s.n[N_THR] && since_last_clean >= 30) || (s.b[B_ATIMER] && since_last_clean >= s.n[N_INT] as u64 * 60)
}

fn settings_path() -> PathBuf {
    PathBuf::from(std::env::var("APPDATA").unwrap_or_else(|_| ".".into())).join("memreduct-rs").join("settings.txt")
}

fn load_settings() -> Settings {
    let mut s = Settings::default();
    let Ok(text) = fs::read_to_string(settings_path()) else { return s };
    for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
        if let Some(i) = BNAMES.iter().position(|&n| n == k && !n.is_empty()) {
            s.b[i] = v == "1";
        } else if let Some(i) = NNAMES.iter().position(|&n| n == k) {
            s.n[i] = v.parse().unwrap_or(NDEFAULT[i]);
        } else if k == "skip" {
            s.skip = v.to_string();
        }
    }
    s
}

fn save_settings(s: &Settings) {
    let p = settings_path();
    if let Some(dir) = p.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let mut out = String::new();
    for (n, v) in BNAMES.iter().zip(s.b).filter(|(n, _)| !n.is_empty()) {
        out += &format!("{n}={}\n", v as u8);
    }
    for (n, v) in NNAMES.iter().zip(s.n) {
        out += &format!("{n}={v}\n");
    }
    out += &format!("skip={}\n", s.skip);
    let _ = fs::write(p, out);
}

fn log(line: &str) {
    let mut t = [0u16; 8]; // SYSTEMTIME: year, month, weekday, day, hour, minute, second, ms
    unsafe { GetLocalTime(&mut t) };
    let p = settings_path().with_file_name("clean.log");
    let _ = p.parent().map(fs::create_dir_all);
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{:04}-{:02}-{:02} {:02}:{:02}:{:02}  {line}", t[0], t[1], t[3], t[4], t[5], t[6]);
    }
}

fn size_text(bytes: u64) -> String {
    if bytes >= 1 << 30 {
        format!("{:.2} GB", bytes as f64 / (1u64 << 30) as f64)
    } else {
        format!("{} MB", bytes >> 20)
    }
}

// ---------- self update (GitHub releases over WinHTTP) ----------

const REPO: &str = "RocGod/memreduct-rs";
static UPD_MSG: Mutex<String> = Mutex::new(String::new());
static mut MUTEX: isize = 0;

// GET an https URL (redirects are followed by WinHTTP). Err = HTTP status, or 0 when the request itself failed.
fn http_get(url: &str) -> Result<Vec<u8>, u32> {
    let (host, path) = url.strip_prefix("https://").and_then(|r| r.split_once('/')).ok_or(0u32)?;
    let mut handles = vec![];
    let out = unsafe {
        (|| {
            let ses = WinHttpOpen(w("memreduct-rs").as_ptr(), 0, null(), null(), 0);
            handles.push(ses);
            let con = WinHttpConnect(ses, w(host).as_ptr(), 443, 0);
            handles.push(con);
            let req = WinHttpOpenRequest(con, w("GET").as_ptr(), w(&format!("/{path}")).as_ptr(), null(), null(), null(), 0x80_0000); // WINHTTP_FLAG_SECURE
            handles.push(req);
            if req == 0 || WinHttpSendRequest(req, null(), 0, null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(req, null()) == 0 {
                return Err(0);
            }
            let (mut status, mut n) = (0u32, 4u32);
            WinHttpQueryHeaders(req, 19 | 0x2000_0000, null(), &mut status as *mut u32 as *mut c_void, &mut n, null_mut()); // STATUS_CODE | FLAG_NUMBER
            if status != 200 {
                return Err(status);
            }
            let (mut body, mut buf) = (vec![], vec![0u8; 65536]);
            loop {
                let mut got = 0u32;
                if WinHttpReadData(req, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut got) == 0 {
                    return Err(0);
                }
                if got == 0 {
                    return Ok(body);
                }
                body.extend_from_slice(&buf[..got as usize]);
            }
        })()
    };
    for h in handles.into_iter().filter(|&h| h != 0) {
        unsafe { WinHttpCloseHandle(h) };
    }
    out
}

// Every string value of `"key": "..."` in a JSON text. ponytail: not a JSON parser; fine for GitHub's release payload (no escapes in these fields).
fn json_strs<'a>(j: &'a str, key: &str) -> Vec<&'a str> {
    let (pat, mut rest, mut out) = (format!("\"{key}\""), j, vec![]);
    while let Some(i) = rest.find(&pat) {
        rest = &rest[i + pat.len()..];
        let v = rest.trim_start().strip_prefix(':').map(str::trim_start).and_then(|t| t.strip_prefix('"'));
        if let Some(e) = v.and_then(|t| t.find('"').map(|e| &v.unwrap()[..e])) {
            out.push(e);
        }
    }
    out
}

fn newer(tag: &str, current: &str) -> bool {
    let parse = |v: &str| {
        let mut n = [0u32; 3];
        for (i, p) in v.trim_start_matches('v').split('.').take(3).enumerate() {
            n[i] = p.parse().unwrap_or(0);
        }
        n
    };
    parse(tag) > parse(current)
}

// A newer release found by the last check: (tag, download url of memreduct-rs.exe).
static FOUND: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));

// Job result codes posted to the tray window: 0 up to date, 1 installed, 2 failed, 3 update available (message = tag).
fn check_job() -> (usize, String) {
    let body = match http_get(&format!("https://api.github.com/repos/{REPO}/releases/latest")) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(404) => return (0, tr("No releases published yet").into()),
        Err(_) => return (2, tr("Update check failed (no connection?)").into()),
    };
    let cur = env!("CARGO_PKG_VERSION");
    let Some(tag) = json_strs(&body, "tag_name").first().copied() else { return (2, tr("Unexpected reply from GitHub").into()) };
    if !newer(tag, cur) {
        return (0, f(tr("Up to date (v{0})"), &[cur]));
    }
    let Some(url) = json_strs(&body, "browser_download_url").into_iter().find(|u| u.ends_with("/memreduct-rs.exe")) else {
        return (2, f(tr("{0} has no memreduct-rs.exe attached"), &[tag]));
    };
    *FOUND.lock().unwrap() = (tag.to_string(), url.to_string());
    (3, tag.to_string())
}

fn install_job() -> (usize, String) {
    let (tag, url) = FOUND.lock().unwrap().clone();
    let Ok(bytes) = http_get(&url) else { return (2, tr("Download failed").into()) };
    if bytes.len() < 100_000 || !bytes.starts_with(b"MZ") {
        return (2, tr("Downloaded file is not a valid program").into());
    }
    let Ok(exe) = std::env::current_exe() else { return (2, tr("Cannot locate the running program").into()) };
    let (new, old) = (exe.with_extension("exe.new"), exe.with_extension("exe.old"));
    // A running exe can be renamed but not overwritten: move it aside, put the new one in its place.
    let _ = fs::remove_file(&old);
    let done = fs::write(&new, &bytes).is_ok() && fs::rename(&exe, &old).is_ok() && {
        let ok = fs::rename(&new, &exe).is_ok();
        if !ok {
            let _ = fs::rename(&old, &exe);
        }
        ok
    };
    let _ = fs::remove_file(&new);
    if done { (1, f(tr("Updated to {0}"), &[&tag])) } else { (2, tr("Could not replace the program file").into()) }
}

// Runs a job on a thread and posts its result to the tray window. `upd_busy` stays set until the whole check/ask/install cycle ends.
fn spawn_job(job: fn() -> (usize, String)) {
    let hidden = st().hidden;
    std::thread::spawn(move || {
        let (code, msg) = job();
        *UPD_MSG.lock().unwrap() = msg;
        unsafe { PostMessageW(hidden, WM_APP_UPDATE, code, 0) };
    });
}

// manual = the Check for updates button (always asks); automatic checks stay quiet about versions the user already declined.
fn start_update(manual: bool) {
    let s = st();
    if s.upd_busy {
        return;
    }
    s.upd_busy = true;
    s.upd_manual = manual;
    s.last_upd = Some(Instant::now());
    s.upd_status = tr("Checking for updates…").into();
    spawn_job(check_job);
}

// Result of the check job. Asks before downloading anything.
fn update_result(code: usize, msg: String) {
    let s = st();
    s.upd_status = msg.clone();
    if code == 3 {
        if !s.upd_manual && s.s.skip == msg {
            s.upd_busy = false;
            s.upd_status = f(tr("Update {0} is available (skipped)"), &[&msg]);
        } else {
            let q = w(&f(tr("Version {0} is available (you have v{1}).\n\nUpdate now? The program will restart."), &[&msg, env!("CARGO_PKG_VERSION")]));
            // MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND | MB_TOPMOST: shown even when only the tray icon is visible
            if unsafe { MessageBoxW(0, q.as_ptr(), w("Memory Cleaner").as_ptr(), 0x24 | 0x1_0000 | 0x4_0000) } == 6 {
                s.upd_status = tr("Downloading the update…").into();
                spawn_job(install_job);
            } else {
                s.upd_busy = false;
                s.upd_status = f(tr("Update {0} is available; not installed"), &[&msg]);
                if !s.upd_manual {
                    s.s.skip = msg;
                    save_settings(&s.s);
                }
            }
        }
    } else {
        s.upd_busy = false;
        if code == 2 {
            s.last_upd = Instant::now().checked_sub(Duration::from_secs(82_800)); // retry in an hour
        }
    }
    if s.main != 0 {
        unsafe { InvalidateRect(s.main, null(), 0) };
    }
    if code == 1 {
        restart();
    }
}

// The new exe is already in place: start it (it is elevated like us, so no UAC) after releasing the single-instance mutex.
fn restart() {
    if let Ok(exe) = std::env::current_exe() {
        tray(2, [0; 3]);
        unsafe { CloseHandle(MUTEX) };
        if std::process::Command::new(exe).arg("-minimized").spawn().is_ok() {
            unsafe { PostQuitMessage(0) };
        }
    }
}

// ---------- tray icon ----------

// Tray colours: green normally, orange at the warning level, red at the danger level. Dark grey when colouring is off.
fn level_color(s: &Settings, percent: u32) -> u32 {
    if !s.b[B_TRAYBG] {
        rgb(96, 96, 128)
    } else if percent >= s.n[N_DANGER] {
        rgb(0xE5, 0x48, 0x4D)
    } else if percent >= s.n[N_WARN] {
        rgb(0xF5, 0xA5, 0x24)
    } else {
        rgb(0x2F, 0xB6, 0x7C)
    }
}

// A dark tile that fills from the bottom with the level colour, with the percentage on top. Drawn at the exact tray size (no scaling)
// with the fill edge snapped to whole pixels and grid-fitted text, so it stays crisp at 16/20/24/32 px.
fn icon_bitmap(percent: u32, fill: u32, n: i32) -> isize {
    let p = percent.min(100);
    unsafe {
        let (mut bmp, mut g, mut br) = (0isize, 0isize, 0isize);
        GdipCreateBitmapFromScan0(n, n, 0, 0x0026_200A, null_mut(), &mut bmp); // 32bpp ARGB
        GdipGetImageGraphicsContext(bmp, &mut g);
        GdipSetSmoothingMode(g, 4);
        GdipSetTextRenderingHint(g, 3); // anti-aliased + grid-fitted: sharp stems at small sizes
        let nf = n as f32;
        let tile = rr_path(0.5, 0.5, nf - 0.5, nf - 0.5, (nf * 0.4).round());
        GdipCreateSolidFill(argb(rgb(29, 29, 46), 255), &mut br);
        GdipFillPath(g, br, tile);
        GdipDeleteBrush(br);
        let h = (nf * p as f32 / 100.0).round();
        if h > 0.0 {
            GdipSetClipPath(g, tile, 0);
            for (col, a, y, hh) in [(fill, 255, nf - h, h), (rgb(255, 255, 255), 90, nf - h, 1.0)] {
                GdipCreateSolidFill(argb(col, a), &mut br); // fill, then a light line on its top edge
                GdipFillRectangle(g, br, 0.0, y, nf, hh);
                GdipDeleteBrush(br);
            }
            GdipResetClip(g);
        }
        let (mut fam, mut font, mut fmt, mut pen) = (0isize, 0isize, 0isize, 0isize);
        GdipCreateFontFamilyFromName(w("Segoe UI").as_ptr(), 0, &mut fam);
        GdipCreateFont(fam, (nf * if p >= 100 { 0.44 } else { 0.62 }).round(), 1, 2, &mut font); // bold, pixels
        GdipCreateStringFormat(0, 0, &mut fmt);
        GdipSetStringFormatAlign(fmt, 1);
        GdipSetStringFormatLineAlign(fmt, 1);
        let text = w(&p.to_string());
        let shadow = if n >= 24 { vec![(1.0, rgb(0, 0, 0), 140)] } else { vec![] }; // too small for a shadow at 16-20 px
        for (dy, col, a) in shadow.into_iter().chain([(0.0, rgb(255, 255, 255), 255)]) {
            GdipCreateSolidFill(argb(col, a), &mut br);
            GdipDrawString(g, text.as_ptr(), text.len() as i32 - 1, font, &RectF { x: 0.0, y: dy, w: nf, h: nf }, fmt, br);
            GdipDeleteBrush(br);
        }
        GdipCreatePen1(argb(rgb(255, 255, 255), 46), 1.0, 0, &mut pen);
        GdipDrawPath(g, pen, tile);
        GdipDeletePen(pen);
        GdipDeleteStringFormat(fmt);
        GdipDeleteFont(font);
        GdipDeleteFontFamily(fam);
        GdipDeletePath(tile);
        GdipDeleteGraphics(g);
        bmp
    }
}

fn make_icon(percent: u32, fill: u32) -> isize {
    unsafe {
        let (bmp, mut icon) = (icon_bitmap(percent, fill, GetSystemMetrics(49).max(16)), 0isize); // SM_CXSMICON
        GdipCreateHICONFromBitmap(bmp, &mut icon);
        GdipDisposeImage(bmp);
        icon
    }
}

fn put(dst: &mut [u16], s: &str) {
    let n = dst.len() - 1;
    for (d, c) in dst.iter_mut().take(n).zip(s.encode_utf16()) {
        *d = c;
    }
}

fn notify() -> NotifyIcon {
    let mut nd: NotifyIcon = unsafe { zeroed() };
    nd.cb = size_of::<NotifyIcon>() as u32;
    nd.hwnd = st().hidden;
    nd.id = 1;
    nd
}

// op: 0 add, 1 modify, 2 delete. p = physical, page file, system cache percent.
fn tray(op: u32, p: [u32; 3]) {
    let s = st();
    let mut nd = notify();
    if op == 2 {
        unsafe { Shell_NotifyIconW(op, &mut nd) };
        return;
    }
    let icon = make_icon(p[0], level_color(&s.s, p[0]));
    nd.flags = 7;
    nd.cb_msg = WM_APP_TRAY;
    nd.icon = icon;
    put(&mut nd.tip, &f(tr("Physical memory: {0}%\nPage file: {1}%\nSystem cache: {2}%"), &[&p[0].to_string(), &p[1].to_string(), &p[2].to_string()]));
    unsafe { Shell_NotifyIconW(op, &mut nd) };
    if s.icon != 0 {
        unsafe { DestroyIcon(s.icon) };
    }
    s.icon = icon;
}

fn balloon(text: &str) {
    let mut nd = notify();
    nd.flags = 0x10; // NIF_INFO
    put(&mut nd.info, text);
    put(&mut nd.info_title, "Memory Cleaner");
    nd.info_flags = 1 | if st().s.b[B_SOUND] { 0 } else { 0x10 }; // NIIF_INFO | NIIF_NOSOUND
    unsafe { Shell_NotifyIconW(1, &mut nd) };
}

// ---------- state ----------

struct State {
    s: Settings,
    status: String,
    status_err: bool,
    last_clean: Instant,
    mid_down: bool,
    pcts: [u32; 3],
    hidden: isize,
    main: isize,
    icon: isize,
    taskbar_msg: u32,
    fonts: [isize; 4],
    hover: usize,
    tracking: bool,
    sc: f32,
    page: usize,
    accent: u32,
    upd_busy: bool,
    upd_manual: bool,
    open: Option<usize>, // number row whose dropdown is showing
    dd_hover: usize,
    upd_status: String,
    last_upd: Option<Instant>,
}

static mut ST: Option<State> = None;

// ponytail: single UI thread owns all state; a plain static is enough.
fn st() -> &'static mut State {
    unsafe { (*std::ptr::addr_of_mut!(ST)).as_mut().unwrap() }
}

fn trim() {
    unsafe { K32EmptyWorkingSet(GetCurrentProcess()) };
}

fn tray_dirty() {
    st().pcts = [u32::MAX; 3]; // next tick re-draws the icon
}

fn apply_hotkey() {
    let s = st();
    unsafe {
        UnregisterHotKey(s.hidden, 1);
        if s.s.b[B_HOTKEY] {
            RegisterHotKey(s.hidden, 1, 0x4002, 0x70 + s.s.n[N_HK]); // MOD_CONTROL | MOD_NOREPEAT, VK_F1 + n
        }
    }
}

fn apply_top() {
    let s = st();
    if s.main != 0 {
        unsafe { SetWindowPos(s.main, if s.s.b[B_TOP] { -1 } else { -2 }, 0, 0, 0, 0, 0x13) }; // NOMOVE | NOSIZE | NOACTIVATE
    }
}

// src: "manual", "hotkey", "middle-click" or "auto" (auto skips the freezing lists unless allowed, like the original).
fn run_clean(mut m: u32, src: &str) {
    let s = st();
    if src == "auto" && !s.s.b[B_ASTB] {
        m &= !MASK_FREEZES;
    }
    let before = mem_status().avail_phys;
    let res = clean(m);
    let freed = mem_status().avail_phys.saturating_sub(before);
    s.last_clean = Instant::now();
    s.status_err = res.is_err();
    s.status = match &res {
        Ok(failed) if failed.is_empty() => f(tr("Memory was released: {0} freed"), &[&size_text(freed)]),
        Ok(failed) => f(tr("{0} freed; not supported here: {1}"), &[&size_text(freed), &failed.iter().map(|r| tr(r)).collect::<Vec<_>>().join(", ")]),
        Err(e) => e.clone(),
    };
    if res.is_ok() {
        if s.s.b[B_BALLOON] {
            balloon(&format!("{}\n\n{}", s.status, region_names(m)));
        }
        if s.s.b[B_LOG] {
            log(&format!("{src}: {} [{}]", s.status, region_names(m)));
        }
    }
    if s.main != 0 {
        unsafe { InvalidateRect(s.main, null(), 0) };
    }
}

// Button and tray menu: ask first when "confirm" is on, like the original.
fn manual_clean(owner: isize) {
    let s = st();
    let m = mask(&s.s);
    if m == 0 {
        s.status = tr("Select at least one region first").into();
        s.status_err = true;
        unsafe { InvalidateRect(s.main, null(), 0) };
        return;
    }
    if s.s.b[B_CONFIRM] {
        let q = w(&f(tr("Clean these memory regions?\n\n{0}"), &[&region_names(m).replace(", ", "\n")]));
        if unsafe { MessageBoxW(owner, q.as_ptr(), w("Memory Cleaner").as_ptr(), 0x24) } != 6 {
            return;
        }
    }
    run_clean(m, "manual");
}

fn tick() {
    let s = st();
    let down = unsafe { GetAsyncKeyState(VK_MBUTTON) } as u16 & 0x8000 != 0;
    if down && !s.mid_down && s.s.b[B_MID] {
        run_clean(mask(&s.s), "middle-click");
    }
    s.mid_down = down;
    let p = usage().map(|(_, used, total)| pct(used, total));
    if auto_due(&s.s, p[0], s.last_clean.elapsed().as_secs()) {
        run_clean(mask(&s.s), "auto");
    }
    if s.s.b[B_AUTOUPD] && !s.upd_busy && s.last_upd.map_or(true, |t| t.elapsed().as_secs() >= 86_400) {
        start_update(false);
    }
    if p != s.pcts {
        s.pcts = p;
        tray(1, p);
    }
    trim();
}

// ---------- main window: sidebar + pages (owner-drawn, created on demand, destroyed on close) ----------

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
    fn CreateFontW(h: i32, w: i32, esc: i32, ori: i32, weight: i32, it: u32, ul: u32, so: u32, cs: u32, op: u32, cp: u32, q: u32, pf: u32, face: *const u16) -> isize;
}
#[link(name = "user32")]
extern "system" {
    fn GetClientRect(h: isize, r: *mut Rect) -> i32;
    fn GetSystemMetrics(i: i32) -> i32;
    fn DrawTextW(dc: isize, s: *const u16, n: i32, r: *mut Rect, flags: u32) -> i32;
    fn SetCursor(c: isize) -> isize;
    fn TrackMouseEvent(t: *mut TrackMouse) -> i32;
    fn SetProcessDPIAware() -> i32;
    fn GetDpiForSystem() -> u32;
}
#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(h: isize, attr: u32, v: *const c_void, n: u32) -> i32;
    fn DwmGetColorizationColor(c: *mut u32, opaque: *mut i32) -> i32;
}

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | g << 8 | b << 16
}

// ponytail: opaque palette. An acrylic backdrop made GDI content blur/vanish on some setups (GDI writes zero alpha).
const C_BG: u32 = rgb(20, 20, 30);
const C_CARD: u32 = rgb(38, 40, 62);
const C_HOVER: u32 = rgb(52, 55, 84);
const C_TRACK: u32 = rgb(70, 72, 100);
const C_EDGE: u32 = rgb(66, 70, 104);
const C_DD: u32 = rgb(30, 32, 52);
const C_DD_EDGE: u32 = rgb(74, 78, 120);
const C_DD_HOT: u32 = rgb(44, 47, 76);
const C_TEXT: u32 = rgb(238, 238, 244);
const C_MUTED: u32 = rgb(160, 160, 176);

fn mix(c: u32, white: u32) -> u32 {
    let f = |v: u32| v + (255 - v) * white / 255;
    rgb(f(c & 255), f(c >> 8 & 255), f(c >> 16 & 255))
}

// Dark or light text for a given fill.
fn on(c: u32) -> u32 {
    if (c & 255) * 3 + (c >> 8 & 255) * 6 + (c >> 16 & 255) > 1400 { rgb(16, 18, 26) } else { rgb(255, 255, 255) }
}

// Row ids: toggles are the boolean index, steppers ID_N + number index.
const ID_N: usize = 32;
const ID_CLEAN: usize = 64;
const ID_UPD: usize = 65;
const ID_NAV: usize = 100;
pub const PAGES: [&str; 6] = ["Dashboard", "Regions", "Auto clean", "Tray icon", "General", "About"];
const PAGE_ROWS: [&[usize]; 6] = [
    &[ID_CLEAN],
    &[0, 1, 7, 4, 3, 2, 6, 5],
    &[B_ATHRESH, ID_N + N_THR, B_ATIMER, ID_N + N_INT, B_ASTB],
    &[B_TRAYBG, ID_N + N_WARN, ID_N + N_DANGER],
    &[B_AUTOSTART, B_AUTOUPD, B_MIN, B_TOP, B_CONFIRM, B_BALLOON, B_SOUND, B_LOG, B_MID, B_HOTKEY, ID_N + N_HK, ID_N + N_LANG],
    &[ID_UPD],
];
const X0: i32 = 156; // content area, 96-dpi units
const X1: i32 = 524;

// Region rows; the two that can freeze the system carry a * explained under the list.
fn region_label(i: usize) -> String {
    let t = tr(REGIONS[i]);
    if matches!(i, 3 | 4) { format!("{t} *") } else { t.to_string() }
}

fn label(id: usize) -> String {
    match id {
        0..=7 => region_label(id),
        B_ATHRESH => tr("Clean when memory use reaches").into(),
        B_ATIMER => tr("Clean on a timer").into(),
        B_ASTB => tr("Also clean standby/modified lists").into(),
        B_BALLOON => tr("Show result notification").into(),
        B_SOUND => tr("Notification sound").into(),
        B_LOG => tr("Log results to clean.log").into(),
        B_CONFIRM => tr("Ask before cleaning").into(),
        B_TOP => tr("Always on top").into(),
        B_MIN => tr("Start in the tray").into(),
        B_HOTKEY => tr("Global hotkey").into(),
        B_MID => tr("Middle mouse button cleans").into(),
        B_TRAYBG => tr("Colour the icon by memory level").into(),
        B_AUTOSTART => tr("Start with Windows").into(),
        B_AUTOUPD => tr("Check for updates automatically").into(),
        x if x == ID_N + N_INT => tr("Timer interval").into(),
        x if x == ID_N + N_THR => tr("Threshold").into(),
        x if x == ID_N + N_WARN => tr("Warning level").into(),
        x if x == ID_N + N_DANGER => tr("Danger level").into(),
        x if x == ID_N + N_HK => tr("Hotkey").into(),
        x if x == ID_N + N_LANG => tr("Language").into(),
        _ => String::new(),
    }
}

// Text of one value of a number setting (also used for the choices in its dropdown).
fn value_label(i: usize, v: u32) -> String {
    match i {
        N_INT => if v >= 60 { f(tr("{0} h"), &[&(v / 60).to_string()]) } else { f(tr("{0} min"), &[&v.to_string()]) },
        N_HK => format!("Ctrl+F{}", v + 1),
        N_LANG => if v == 0 { tr("Auto").into() } else { lang::NAMES[v as usize].into() },
        _ => format!("{v}%"),
    }
}

fn value_text(s: &Settings, id: usize) -> String {
    value_label(id - ID_N, s.n[id - ID_N])
}

// Dropdown geometry (layout units): list under its row, or above it when it would run past the window bottom.
const DD_W: i32 = 190;
const DD_ITEM: i32 = 28;
const WIN_H: i32 = 478;

fn dd_rect(page: usize, id: usize) -> (i32, i32, i32, i32) {
    let (_, x1, y, h) = rect_of(page, id);
    let total = STEPS[id - ID_N].len() as i32 * DD_ITEM + 10;
    let top = if y + h + 4 + total > WIN_H - 6 { (y - 4 - total).max(6) } else { y + h + 4 };
    (x1 - DD_W, x1, top, top + total)
}

// Which choice (index into STEPS) is at the point, if the list is open.
fn dd_item_at(x: i32, y: i32) -> Option<usize> {
    let s = st();
    let id = s.open?;
    let (l, r, t, b) = dd_rect(s.page, id);
    let (x, y) = (x as f32 / s.sc, y as f32 / s.sc);
    ((l as f32..r as f32).contains(&x) && (y >= (t + 5) as f32 && y < (b - 5) as f32)).then(|| ((y as i32 - t - 5) / DD_ITEM) as usize)
}

fn checked(s: &Settings, id: usize) -> bool {
    if id == B_AUTOSTART { autostart_on() } else { s.b[id] }
}

// Layout rectangle (96-dpi units: x0, x1, y, h) of a clickable id on the current page.
fn rect_of(page: usize, id: usize) -> (i32, i32, i32, i32) {
    if id >= ID_NAV {
        return (8, 132, 72 + (id - ID_NAV) as i32 * 40, 34);
    }
    if id == ID_CLEAN {
        return (X0, X1, 276, 40);
    }
    if id == ID_UPD {
        return (X0, X1, 290, 38);
    }
    let k = PAGE_ROWS[page].iter().position(|&r| r == id).unwrap_or(0) as i32;
    (X0, X1, 56 + k * 34, 30)
}

fn clickables(page: usize) -> impl Iterator<Item = usize> {
    (0..PAGES.len()).map(|i| ID_NAV + i).chain(PAGE_ROWS[page].iter().copied())
}

// Scales 96-dpi layout units to device pixels.
fn d(x: i32) -> i32 {
    (x as f32 * st().sc).round() as i32
}

// Anti-aliased shapes and text through GDI+ (GDI's RoundRect/Ellipse have jagged edges). A Graphics object per call is cheap and
// guarantees the drawing is flushed to the DC.
#[repr(C)]
struct GpInput {
    version: u32,
    callback: usize,
    no_thread: i32,
    no_codecs: i32,
}
#[link(name = "gdiplus")]
extern "system" {
    fn GdiplusStartup(token: *mut usize, input: *const GpInput, output: *mut c_void) -> i32;
    fn GdipCreateFromHDC(dc: isize, g: *mut isize) -> i32;
    fn GdipDeleteGraphics(g: isize) -> i32;
    fn GdipSetSmoothingMode(g: isize, mode: i32) -> i32;
    fn GdipCreateSolidFill(argb: u32, b: *mut isize) -> i32;
    fn GdipDeleteBrush(b: isize) -> i32;
    fn GdipCreatePath(fill: i32, p: *mut isize) -> i32;
    fn GdipDeletePath(p: isize) -> i32;
    fn GdipAddPathArc(p: isize, x: f32, y: f32, w: f32, h: f32, start: f32, sweep: f32) -> i32;
    fn GdipClosePathFigure(p: isize) -> i32;
    fn GdipFillPath(g: isize, b: isize, p: isize) -> i32;
    fn GdipFillRectangle(g: isize, b: isize, x: f32, y: f32, w: f32, h: f32) -> i32;
    fn GdipFillEllipse(g: isize, b: isize, x: f32, y: f32, w: f32, h: f32) -> i32;
    fn GdipCreateBitmapFromScan0(w: i32, h: i32, stride: i32, fmt: i32, scan0: *mut u8, bmp: *mut isize) -> i32;
    fn GdipGetImageGraphicsContext(img: isize, g: *mut isize) -> i32;
    fn GdipCreateHICONFromBitmap(bmp: isize, icon: *mut isize) -> i32;
    fn GdipDisposeImage(img: isize) -> i32;
    fn GdipSetClipPath(g: isize, path: isize, mode: i32) -> i32;
    fn GdipResetClip(g: isize) -> i32;
    fn GdipCreatePen1(argb: u32, width: f32, unit: i32, pen: *mut isize) -> i32;
    fn GdipDeletePen(pen: isize) -> i32;
    fn GdipDrawPath(g: isize, pen: isize, path: isize) -> i32;
    fn GdipSetTextRenderingHint(g: isize, hint: i32) -> i32;
    fn GdipCreateFontFamilyFromName(name: *const u16, coll: isize, fam: *mut isize) -> i32;
    fn GdipDeleteFontFamily(f: isize) -> i32;
    fn GdipCreateFont(fam: isize, size: f32, style: i32, unit: i32, font: *mut isize) -> i32;
    fn GdipDeleteFont(f: isize) -> i32;
    fn GdipCreateStringFormat(flags: i32, lang: u16, fmt: *mut isize) -> i32;
    fn GdipDeleteStringFormat(f: isize) -> i32;
    fn GdipSetStringFormatAlign(f: isize, a: i32) -> i32;
    fn GdipSetStringFormatLineAlign(f: isize, a: i32) -> i32;
    fn GdipDrawString(g: isize, s: *const u16, len: i32, font: isize, rect: *const RectF, fmt: isize, brush: isize) -> i32;
}

#[repr(C)]
struct RectF {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

// COLORREF (0x00BBGGRR) + alpha -> GDI+ ARGB.
fn argb(col: u32, a: u32) -> u32 {
    a << 24 | (col & 255) << 16 | (col >> 8 & 255) << 8 | col >> 16 & 255
}

// Rounded-rectangle path with corner diameter k (caller deletes it).
unsafe fn rr_path(l: f32, t: f32, r: f32, b: f32, k: f32) -> isize {
    let mut path = 0isize;
    GdipCreatePath(0, &mut path);
    for (x, y, start) in [(l, t, 180.0), (r - k, t, 270.0), (r - k, b - k, 0.0), (l, b - k, 90.0)] {
        GdipAddPathArc(path, x, y, k, k, start, 90.0);
    }
    GdipClosePathFigure(path);
    path
}

fn gdip_start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let mut token = 0usize;
        unsafe { GdiplusStartup(&mut token, &GpInput { version: 1, callback: 0, no_thread: 0, no_codecs: 0 }, null_mut()) };
    });
}

// Fills a rounded rectangle (device pixels; rad = corner radius) or, with `ellipse`, the ellipse in the same box.
unsafe fn fill_shape(dc: isize, (l, t, r, b): (f32, f32, f32, f32), rad: f32, col: u32, ellipse: bool) {
    let (mut g, mut br) = (0isize, 0isize);
    GdipCreateFromHDC(dc, &mut g);
    GdipSetSmoothingMode(g, 4); // SmoothingModeAntiAlias
    GdipCreateSolidFill(argb(col, 255), &mut br);
    let (w, h) = (r - l, b - t);
    let k = (rad * 2.0).min(w).min(h);
    if ellipse {
        GdipFillEllipse(g, br, l, t, w, h);
    } else if k < 1.0 {
        GdipFillRectangle(g, br, l, t, w, h);
    } else {
        let path = rr_path(l, t, r, b, k);
        GdipFillPath(g, br, path);
        GdipDeletePath(path);
    }
    GdipDeleteBrush(br);
    GdipDeleteGraphics(g);
}

// Rounded rectangle in layout units; `edge` adds a 1 px border (drawn as an edge-coloured shape with the fill inset by one pixel).
unsafe fn rrect(dc: isize, l: i32, t: i32, r: i32, b: i32, rad: i32, col: u32, edge: Option<u32>) {
    let (l, t, r, b, rad) = (d(l) as f32, d(t) as f32, d(r) as f32, d(b) as f32, d(rad) as f32);
    match edge {
        Some(e) => {
            fill_shape(dc, (l, t, r, b), rad, e, false);
            fill_shape(dc, (l + 1.0, t + 1.0, r - 1.0, b - 1.0), (rad - 1.0).max(0.0), col, false);
        }
        None => fill_shape(dc, (l, t, r, b), rad, col, false),
    }
}

unsafe fn circle(dc: isize, l: i32, t: i32, r: i32, b: i32, col: u32) {
    fill_shape(dc, (d(l) as f32, d(t) as f32, d(r) as f32, d(b) as f32), 0.0, col, true);
}

// align: 0 left, 1 center, 2 right. Single line, vertically centred, ellipsis when too long.
unsafe fn txt(dc: isize, font: isize, col: u32, l: i32, t: i32, r: i32, b: i32, align: u32, s: &str) {
    if s.is_empty() {
        return; // DrawTextW on an empty buffer's dangling pointer crashed the About page
    }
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
        let [reg, bold, small, title] = s.fonts;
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

        let accent = s.accent;
        // Sidebar.
        txt(dc, bold, C_TEXT, 20, 18, 136, 40, 0, "Memory Cleaner");
        txt(dc, small, C_MUTED, 20, 38, 136, 56, 0, concat!("v", env!("CARGO_PKG_VERSION")));
        for (i, name) in PAGES.iter().map(|p| tr(p)).enumerate() {
            let (x0, x1, y, h) = rect_of(s.page, ID_NAV + i);
            let sel = i == s.page;
            if sel || s.hover == ID_NAV + i {
                rrect(dc, x0, y, x1, y + h, 8, if sel { C_CARD } else { C_HOVER }, if sel { Some(C_EDGE) } else { None });
            }
            if sel {
                rrect(dc, x0 + 2, y + 8, x0 + 5, y + h - 8, 1, accent, None);
            }
            txt(dc, if sel { bold } else { reg }, if sel { C_TEXT } else { C_MUTED }, 24, y, x1, y + h, 0, name);
        }
        rrect(dc, 140, 16, 141, rc.b * 96 / d(96) - 16, 0, C_EDGE, None);

        // Page.
        let page = s.page;
        if page != 0 {
            txt(dc, title, C_TEXT, X0, 10, X1, 46, 0, tr(PAGES[page]));
        }
        let note = |y: i32, t: &str| txt(dc, small, C_MUTED, X0 + 4, y, X1, y + 18, 0, t);
        match page {
            0 => {
                for (i, (name, used, total)) in usage().iter().enumerate() {
                    let y = 16 + i as i32 * 84;
                    let p = pct(*used, *total);
                    let col = if i != 0 { accent } else if p >= s.s.n[N_DANGER] { rgb(236, 90, 96) } else if p >= s.s.n[N_WARN] { rgb(255, 160, 80) } else { accent };
                    rrect(dc, X0, y, X1, y + 76, 10, C_CARD, Some(C_EDGE));
                    txt(dc, bold, C_TEXT, X0 + 14, y + 8, X0 + 200, y + 30, 0, name);
                    txt(dc, bold, col, X1 - 110, y + 8, X1 - 14, y + 30, 2, &format!("{p}%"));
                    rrect(dc, X0 + 14, y + 36, X1 - 14, y + 44, 4, C_TRACK, None);
                    let fw = ((340.0 * p.min(100) as f32 / 100.0) as i32).max(if p > 0 { 8 } else { 0 });
                    if fw > 0 {
                        rrect(dc, X0 + 14, y + 36, X0 + 14 + fw, y + 44, 4, col, None);
                    }
                    txt(dc, small, C_MUTED, X0 + 14, y + 50, X1 - 14, y + 68, 0, &f(tr("Used {0} GB   ·   Free {1} GB   ·   Total {2} GB"), &[&format!("{:.1}", gb(*used)), &format!("{:.1}", gb(total - used)), &format!("{:.1}", gb(*total))]));
                }
                let (x0, x1, y, h) = rect_of(0, ID_CLEAN);
                let fill = if s.hover == ID_CLEAN { mix(accent, 60) } else { accent };
                rrect(dc, x0, y, x1, y + h, 10, fill, None);
                txt(dc, bold, on(fill), x0, y, x1, y + h, 1, tr("Clean memory"));
                if !s.status.is_empty() {
                    txt(dc, small, if s.status_err { rgb(255, 130, 130) } else { rgb(130, 224, 150) }, X0 + 4, 324, X1, 346, 0, &s.status);
                }
            }
            1 => note(332, tr("* May freeze the system briefly; auto clean skips these.")),
            2 => {
                note(232, tr("Threshold clean waits 30 seconds between runs."));
                note(250, tr("The timer counts from the last clean of any kind."));
            }
            3 => {
                for (i, (name, p)) in [(tr("Normal"), 42), (tr("Warning"), s.s.n[N_WARN]), (tr("Danger"), s.s.n[N_DANGER])].into_iter().enumerate() {
                    let x = X0 + i as i32 * 124;
                    let col = level_color(&s.s, p);
                    rrect(dc, x, 176, x + 120, 236, 10, C_CARD, Some(C_EDGE));
                    rrect(dc, x + 10, 186, x + 50, 226, 6, col, None);
                    txt(dc, bold, rgb(255, 255, 255), x + 10, 186, x + 50, 226, 1, &format!("{p}"));
                    txt(dc, small, C_MUTED, x + 56, 186, x + 118, 226, 0, name);
                }
                note(244, tr("Shows physical memory in use. Hover for page file and cache."));
            }
            5 => {
                let lines = [
                    ("Memory Cleaner", true),
                    (tr("A Rust rebuild of Mem Reduct by Henry++."), false),
                    ("github.com/RocGod/memreduct-rs", false),
                    ("", false),
                    (tr("Command line"), true),
                    (tr("-clean        clean the saved regions"), false),
                    (tr("-clean:full   clean every region"), false),
                    (tr("-minimized    start in the tray"), false),
                    (tr("-help         show this list"), false),
                ];
                for (i, (t, b)) in lines.iter().enumerate() {
                    txt(dc, if *b { bold } else { reg }, if *b { C_TEXT } else { C_MUTED }, X0 + 4, 56 + i as i32 * 24, X1, 78 + i as i32 * 24, 0, t);
                }
                let (x0, x1, y, h) = rect_of(5, ID_UPD);
                let fill = if s.hover == ID_UPD { mix(accent, 60) } else { accent };
                rrect(dc, x0, y, x1, y + h, 10, fill, None);
                txt(dc, bold, on(fill), x0, y, x1, y + h, 1, tr("Check for updates"));
                txt(dc, small, C_MUTED, X0 + 4, y + h + 6, X1, y + h + 28, 0, &s.upd_status);
            }
            _ => {}
        }
        for &id in PAGE_ROWS[page].iter().filter(|&&id| id != ID_CLEAN && id != ID_UPD) {
            let (x0, x1, y, h) = rect_of(page, id);
            rrect(dc, x0, y, x1, y + h, 8, if s.hover == id { C_HOVER } else { C_CARD }, Some(C_EDGE));
            txt(dc, reg, C_TEXT, x0 + 14, y, x1 - 130, y + h, 0, &label(id));
            if id >= ID_N {
                txt(dc, bold, accent, x1 - 130, y, x1 - 28, y + h, 2, &value_text(&s.s, id));
                txt(dc, small, C_MUTED, x1 - 28, y, x1 - 10, y + h, 1, if s.open == Some(id) { "▴" } else { "▾" });
            } else {
                let on = checked(&s.s, id);
                rrect(dc, x1 - 50, y + 7, x1 - 14, y + 23, 8, if on { accent } else { C_TRACK }, None);
                let kx = if on { x1 - 28 } else { x1 - 48 };
                circle(dc, kx, y + 9, kx + 12, y + 21, rgb(255, 255, 255));
            }
        }

        // Open dropdown, drawn last so it covers the rows below it.
        if let Some(id) = s.open {
            let (l, r, t, b) = dd_rect(page, id);
            let i = id - ID_N;
            rrect(dc, l, t, r, b, 10, C_DD, Some(C_DD_EDGE));
            for (k, &v) in STEPS[i].iter().enumerate() {
                let y = t + 5 + k as i32 * DD_ITEM;
                let cur = v == s.s.n[i];
                if cur || s.dd_hover == k {
                    rrect(dc, l + 5, y, r - 5, y + DD_ITEM, 6, if cur { C_HOVER } else { C_DD_HOT }, None);
                }
                txt(dc, if cur { bold } else { reg }, C_TEXT, l + 15, y, r - 36, y + DD_ITEM, 0, &value_label(i, v));
                if cur {
                    txt(dc, bold, accent, r - 34, y, r - 14, y + DD_ITEM, 1, "✓");
                }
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
    let page = st().page;
    clickables(page)
        .find(|&id| {
            let (x0, x1, t, h) = rect_of(page, id);
            x >= d(x0) && x < d(x1) && y >= d(t) && y < d(t + h)
        })
        .unwrap_or(0)
}

// Left click while a dropdown is open: pick the item under the cursor, or just close the list.
fn click_open(lp: isize, hwnd: isize) {
    let s = st();
    let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
    if let (Some(id), Some(k)) = (s.open, dd_item_at(x, y)) {
        s.s.n[id - ID_N] = STEPS[id - ID_N][k];
        s.open = None;
        s.dd_hover = usize::MAX;
        apply_settings(hwnd);
        return;
    }
    s.open = None;
    s.dd_hover = usize::MAX;
    unsafe { InvalidateRect(hwnd, null(), 0) };
}

fn apply_settings(hwnd: isize) {
    let s = st();
    save_settings(&s.s);
    lang::set(s.s.n[N_LANG]);
    tray_dirty();
    apply_hotkey();
    apply_top();
    unsafe { InvalidateRect(hwnd, null(), 0) };
}

fn click(id: usize, hwnd: isize) {
    let s = st();
    match id {
        ID_CLEAN => return manual_clean(hwnd),
        ID_UPD => {
            start_update(true);
            unsafe { InvalidateRect(hwnd, null(), 0) };
            return;
        }
        ID_NAV.. => {
            s.page = id - ID_NAV;
            s.open = None;
            s.hover = 0;
            unsafe { InvalidateRect(hwnd, null(), 0) };
            return;
        }
        B_AUTOSTART => set_autostart(!autostart_on()),
        ID_N.. => {
            s.open = Some(id); // choose from a list instead of cycling
            s.dd_hover = usize::MAX;
            unsafe { InvalidateRect(hwnd, null(), 0) };
            return;
        }
        _ => {
            let on = !s.s.b[id];
            let had = s.s.b[B_STB] || s.s.b[B_MOD] || s.s.b[B_ASTB];
            s.s.b[id] = on;
            if on && !had && matches!(id, B_STB | B_MOD | B_ASTB) {
                let ask = w(tr("Cleaning the standby and modified lists can freeze the computer for about a minute. Keep it on?"));
                if unsafe { MessageBoxW(hwnd, ask.as_ptr(), w(tr("Standby list")).as_ptr(), 0x34) } != 6 {
                    s.s.b[id] = false;
                }
            }
        }
    }
    apply_settings(hwnd);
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
        gdip_start();
        let style = 0x00C0_0000 | 0x8_0000 | 0x2_0000; // caption, system menu, minimize button
        let mut rc = Rect { l: 0, t: 0, r: d(540), b: d(478) };
        AdjustWindowRect(&mut rc, style, 0);
        let hw = CreateWindowExW(0, w(CLASS).as_ptr(), w("Memory Cleaner").as_ptr(), style, 0x8000_0000u32 as i32, 0x8000_0000u32 as i32, rc.r - rc.l, rc.b - rc.t, 0, 0, GetModuleHandleW(null()), null());
        s.main = hw;
        s.fonts = [font(14, 400), font(14, 700), font(12, 400), font(22, 600)];
        DwmSetWindowAttribute(hw, 20, &1i32 as *const i32 as *const c_void, 4); // dark title bar
        DwmSetWindowAttribute(hw, 35, &C_BG as *const u32 as *const c_void, 4); // title bar colour (Windows 11)
        SetTimer(hw, 2, 1000, null());
        ShowWindow(hw, 5);
        SetForegroundWindow(hw);
        apply_top();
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
            0x312 => run_clean(mask(&s.s), "hotkey"), // WM_HOTKEY
            WM_APP_UPDATE => update_result(wp, UPD_MSG.lock().unwrap().clone()),
            WM_APP_TRAY => match (lp as u32) & 0xFFFF {
                0x202 => {
                    show_main();
                    trim();
                }
                0x205 => {
                    let menu = CreatePopupMenu();
                    for (id, t) in [(101, tr("Show")), (102, tr("Clean memory")), (104, tr("Start with Windows")), (103, tr("Exit"))] {
                        AppendMenuW(menu, if id == 104 && autostart_on() { 8 } else { 0 }, id, w(t).as_ptr()); // 8 = MF_CHECKED
                    }
                    let mut p = Point { x: 0, y: 0 };
                    GetCursorPos(&mut p);
                    SetForegroundWindow(hwnd);
                    let cmd = TrackPopupMenu(menu, 0x180, p.x, p.y, 0, hwnd, null()); // TPM_RETURNCMD | TPM_RIGHTBUTTON
                    DestroyMenu(menu);
                    match cmd {
                        101 => show_main(),
                        102 => manual_clean(0),
                        104 => set_autostart(!autostart_on()),
                        103 => {
                            tray(2, [0; 3]);
                            PostQuitMessage(0);
                        }
                        _ => {}
                    }
                    trim();
                }
                _ => {}
            },
            _ if msg == s.taskbar_msg => tray(0, s.pcts), // explorer restarted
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
        0x200 if s.open.is_some() => {
            // WM_MOUSEMOVE with a list open: highlight the item under the cursor
            let k = dd_item_at(lp as i16 as i32, (lp >> 16) as i16 as i32).unwrap_or(usize::MAX);
            if k != s.dd_hover {
                s.dd_hover = k;
                InvalidateRect(hwnd, null(), 0);
            }
            if !s.tracking {
                let mut t = TrackMouse { cb: size_of::<TrackMouse>() as u32, flags: 2, hwnd, hover: 0 };
                s.tracking = TrackMouseEvent(&mut t) != 0;
            }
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
        0x20 if (s.hover != 0 || s.open.is_some()) && (lp as u32 & 0xFFFF) == 1 => {
            SetCursor(LoadCursorW(0, 32649 as *const u16)); // hand over clickable rows
            return 1;
        }
        0x201 if s.open.is_some() => click_open(lp, hwnd), // WM_LBUTTONDOWN with a list open
        0x201 => click(hit(lp), hwnd), // WM_LBUTTONDOWN
        0x100 if wp == 0x1B && s.open.is_some() => {
            // WM_KEYDOWN Esc closes the list
            s.open = None;
            InvalidateRect(hwnd, null(), 0);
        }
        0x08 | 0x1C if s.open.is_some() => {
            // WM_ACTIVATE / WM_ACTIVATEAPP lost: close the list
            if wp == 0 {
                s.open = None;
                InvalidateRect(hwnd, null(), 0);
            }
        }
        2 => {
            // WM_DESTROY: closing just destroys the window; the tray keeps running.
            KillTimer(hwnd, 2);
            for f in s.fonts {
                DeleteObject(f);
            }
            s.main = 0;
            s.open = None;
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
    let has = |f: &str| args.iter().any(|a| a == f);

    if has("-help") || has("-?") || has("/?") {
        lang::set(load_settings().n[N_LANG]);
        let t = w(tr("Memory Cleaner\n\n-clean\tclean the saved regions\n-clean:full\tclean every region\n-minimized\tstart in the tray\n-help\tshow this list"));
        unsafe { MessageBoxW(0, t.as_ptr(), w("Memory Cleaner").as_ptr(), 0x40) };
        return;
    }
    // Headless clean, like the original: -clean (saved regions) and -clean:full (all regions).
    if has("-clean") || has("-clean:full") {
        if relaunch_elevated(&args) {
            return;
        }
        let s = load_settings();
        lang::set(s.n[N_LANG]);
        let m = if has("-clean:full") { 0xFF } else { mask(&s) };
        let out = match clean(m) {
            Ok(list) if list.is_empty() => "ok".to_string(),
            Ok(list) => format!("not supported here: {}", list.join(", ")),
            Err(e) => e,
        };
        if s.b[B_LOG] {
            log(&format!("cli: {out} [{}]", region_names(m)));
        }
        return;
    }
    if relaunch_elevated(&args) {
        return;
    }
    let minimized = has("-minimized");
    drop(args);

    unsafe {
        // Single instance: the mutex lives until the process exits. A second copy just asks the first to show its window.
        MUTEX = CreateMutexW(null(), 0, w("MemoryCleanerSingleInstance").as_ptr());
        if GetLastError() == 183 {
            // ERROR_ALREADY_EXISTS; 0x202 = WM_LBUTTONUP, same as a tray click
            let other = FindWindowW(w(CLASS).as_ptr(), w("Memory Cleaner tray").as_ptr());
            PostMessageW(other, WM_APP_TRAY, 0, 0x202);
            return;
        }
        if let Ok(exe) = std::env::current_exe() {
            let _ = fs::remove_file(exe.with_extension("exe.old")); // left by the previous self-update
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
        let (mut col, mut opaque) = (0u32, 0i32);
        DwmGetColorizationColor(&mut col, &mut opaque);
        let (r, g, b) = (col >> 16 & 255, col >> 8 & 255, col & 255);
        // Windows accent colour, lightened for a dark UI; a neutral (grey) accent falls back to purple.
        let accent = if r.max(g).max(b) - r.min(g).min(b) < 40 { rgb(157, 123, 255) } else { mix(rgb(r, g, b), 70) };
        let settings = load_settings();
        lang::set(settings.n[N_LANG]);
        ST = Some(State {
            s: settings,
            status: String::new(),
            status_err: false,
            last_clean: Instant::now(),
            mid_down: false,
            pcts: usage().map(|(_, used, total)| pct(used, total)),
            hidden: 0,
            main: 0,
            icon: LoadIconW(inst, 1 as *const u16),
            taskbar_msg: RegisterWindowMessageW(w("TaskbarCreated").as_ptr()),
            fonts: [0; 4],
            hover: 0,
            tracking: false,
            sc: GetDpiForSystem() as f32 / 96.0,
            page: 0,
            accent,
            upd_busy: false,
            upd_manual: false,
            open: None,
            dd_hover: usize::MAX,
            upd_status: String::new(),
            last_upd: None,
        });
        let hidden = CreateWindowExW(0, class.as_ptr(), w("Memory Cleaner tray").as_ptr(), 0, 0, 0, 0, 0, 0, 0, inst, null());
        st().hidden = hidden;
        gdip_start();
        tray(0, st().pcts);
        apply_hotkey();
        SetTimer(hidden, 1, 1000, null());
        if !minimized && !st().s.b[B_MIN] {
            show_main();
        }
        trim();
        let mut m: Msg = zeroed();
        while GetMessageW(&mut m, 0, 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_clean_rules() {
        let mut s = Settings::default();
        assert!(!auto_due(&s, 99, 99_999), "both triggers off");
        s.b[B_ATHRESH] = true;
        assert!(auto_due(&s, 90, 30) && !auto_due(&s, 89, 999) && !auto_due(&s, 99, 29), "threshold + 30 s cooldown");
        s.b[B_ATHRESH] = false;
        s.b[B_ATIMER] = true; // default 30 min
        assert!(!auto_due(&s, 0, 1799) && auto_due(&s, 0, 1800), "timer");
    }

    #[test]
    fn update_parsing() {
        assert!(newer("v0.2.0", "0.1.2") && newer("v0.1.10", "0.1.9") && !newer("v0.1.2", "0.1.2") && !newer("v0.1", "0.1.0"));
        let j = r#"{"tag_name": "v0.3.0","assets":[{"browser_download_url":"https://x/setup.exe"},{"browser_download_url": "https://x/memreduct-rs.exe"}]}"#;
        assert_eq!(json_strs(j, "tag_name"), ["v0.3.0"]);
        assert_eq!(json_strs(j, "browser_download_url").len(), 2);
    }

    #[test]
    fn dropdown_stays_inside_the_window() {
        for page in [2, 3, 4] {
            for &id in PAGE_ROWS[page].iter().filter(|&&id| id >= ID_N) {
                let (_, _, t, b) = dd_rect(page, id);
                assert!(t >= 0 && b <= WIN_H, "page {page} id {id}: {t}..{b}");
            }
        }
        assert!(dd_rect(4, ID_N + N_LANG).2 < rect_of(4, ID_N + N_LANG).2, "last row opens upward");
        assert!(dd_rect(2, ID_N + N_THR).2 > rect_of(2, ID_N + N_THR).2, "upper rows open downward");
    }

    #[test]
    fn tray_levels() {
        let s = Settings::default();
        let (green, orange, red) = (rgb(0x2F, 0xB6, 0x7C), rgb(0xF5, 0xA5, 0x24), rgb(0xE5, 0x48, 0x4D));
        assert_eq!((level_color(&s, 69), level_color(&s, 70), level_color(&s, 90)), (green, orange, red));
        gdip_start();
        assert_ne!(make_icon(42, green), 0, "icon renders");
    }

    #[test]
    fn default_regions_match_the_original() {
        assert_eq!(mask(&Settings::default()), 0xE7);
        assert_eq!(region_names(MASK_FREEZES).split(", ").count(), 2); // text depends on the language, which other tests change
    }
}
