//! Running-application discovery and activation for the dock.
//!
//! The dock needs to answer three questions: which apps own a visible top-level
//! window, which window belongs to a given executable, and how to bring that
//! window to the front from a non-foreground process.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, Thread32First, Thread32Next,
    PROCESSENTRY32W, TH32CS_SNAPPROCESS, TH32CS_SNAPTHREAD, THREADENTRY32,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumThreadWindows, EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowLongW,
    GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    PostMessageW, SetForegroundWindow, ShowWindow, GWL_EXSTYLE, SW_MINIMIZE, SW_RESTORE, SW_SHOW,
    SW_SHOWNORMAL,
    WM_CLOSE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

/// Windows smaller than this are not application windows: hidden single-instance
/// helpers are 16x16 and suspended Electron/UWP windows report a 160x28 ghost.
/// Minimized windows are exempt - Windows reports the shrunk rect for them.
const MIN_WINDOW_W: i32 = 200;
const MIN_WINDOW_H: i32 = 120;

/// Top-level windows that belong to the shell itself rather than to an app.
const SHELL_CLASSES: [&str; 5] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
];

#[derive(Debug, Clone)]
pub struct AppWindow {
    pub hwnd: isize,
    pub path: String,
    pub title: String,
    pub minimized: bool,
}

/// Every visible top-level window that looks like a real application window,
/// excluding our own process.
pub fn list() -> Vec<AppWindow> {
    let own = std::env::current_exe()
        .ok()
        .map(|path| path.to_string_lossy().to_lowercase());

    let mut found: Vec<AppWindow> = Vec::new();
    let collector = &mut found as *mut Vec<AppWindow>;

    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(collector as isize));
    }

    found.retain(|window| {
        // UWP apps surface as ApplicationFrameHost; without the child CoreWindow
        // lookup we would show a meaningless entry, so skip them for now.
        match &own {
            Some(own_path) if window.path.to_lowercase() == *own_path => false,
            _ => !window.path.to_lowercase().ends_with("applicationframehost.exe"),
        }
    });

    found
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
    let collector = &mut *(lparam.0 as *mut Vec<AppWindow>);

    if !IsWindowVisible(hwnd).as_bool() {
        return true.into();
    }
    if GetWindowTextLengthW(hwnd) == 0 {
        return true.into();
    }

    // Tool windows (palettes, hidden helpers) and anything DWM has cloaked
    // (suspended UWP apps, other virtual desktops) are not "running apps".
    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if ex_style & WS_EX_TOOLWINDOW.0 != 0 && ex_style & WS_EX_APPWINDOW.0 == 0 {
        return true.into();
    }

    let mut cloaked = 0u32;
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut _,
        std::mem::size_of::<u32>() as u32,
    )
    .is_ok()
        && cloaked != 0
    {
        return true.into();
    }

    let class = class_name(hwnd);
    if SHELL_CLASSES.contains(&class.as_str()) {
        return true.into();
    }
    // Tauri/Electron single-instance helpers register a "<app>-sic" class and a
    // 16x16 window; they are plumbing, not applications.
    if class.ends_with("-sic") {
        return true.into();
    }

    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err() {
        return true.into();
    }
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    let minimized = IsIconic(hwnd).as_bool();
    if !minimized && (width < MIN_WINDOW_W || height < MIN_WINDOW_H) {
        return true.into();
    }

    let Some(path) = exe_of(hwnd) else {
        return true.into();
    };

    collector.push(AppWindow {
        hwnd: hwnd.0 as isize,
        path,
        title: window_title(hwnd),
        minimized,
    });
    true.into()
}

unsafe fn class_name(hwnd: HWND) -> String {
    let mut buffer = [0u16; 256];
    let len = GetClassNameW(hwnd, &mut buffer);
    String::from_utf16_lossy(&buffer[..len.max(0) as usize])
}

unsafe fn window_title(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return String::new();
    }
    let mut buffer = vec![0u16; len as usize + 1];
    let written = GetWindowTextW(hwnd, &mut buffer);
    String::from_utf16_lossy(&buffer[..written.max(0) as usize])
}

unsafe fn exe_of(hwnd: HWND) -> Option<String> {
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 {
        return None;
    }

    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let mut buffer = [0u16; 1024];
    let mut len = buffer.len() as u32;
    let ok = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len)
        .is_ok();
    let _ = CloseHandle(handle);
    if !ok || len == 0 {
        return None;
    }
    Some(OsString::from_wide(&buffer[..len as usize]).to_string_lossy().to_string())
}

/// Brings a window to the foreground, restoring it first when minimized.
///
/// Windows refuses `SetForegroundWindow` for processes that are not the current
/// foreground app, so the calling thread briefly attaches to both the foreground
/// thread and the target's thread to borrow their input state.
pub fn activate(hwnd: isize) -> bool {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    unsafe {
        let target = HWND(hwnd as *mut core::ffi::c_void);
        if IsIconic(target).as_bool() {
            let _ = ShowWindow(target, SW_RESTORE);
        }

        let foreground = GetForegroundWindow();
        let foreground_thread = GetWindowThreadProcessId(foreground, None);
        let target_thread = GetWindowThreadProcessId(target, None);
        let current = GetCurrentThreadId();

        let mut attached_foreground = false;
        let mut attached_target = false;
        if foreground_thread != 0 && foreground_thread != current {
            attached_foreground = AttachThreadInput(current, foreground_thread, true).as_bool();
        }
        if target_thread != 0 && target_thread != current {
            attached_target = AttachThreadInput(current, target_thread, true).as_bool();
        }

        let _ = BringWindowToTop(target);
        let raised = SetForegroundWindow(target).as_bool();

        if attached_target {
            let _ = AttachThreadInput(current, target_thread, false);
        }
        if attached_foreground {
            let _ = AttachThreadInput(current, foreground_thread, false);
        }

        // Even when the shell refuses the foreground call the window is restored.
        raised || !IsIconic(target).as_bool()
    }
}

/// Starts an app. `ShellExecuteW` rather than `CreateProcess` so shortcuts and
/// shell URIs work the same way Explorer does.
pub fn launch(path: &str) -> bool {
    let verb: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
    let file: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();

    unsafe {
        let result = ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        // ShellExecute reports success as a value greater than 32.
        result.0 as usize > 32
    }
}

/// Politely asks a window to close; the app may still show a save prompt.
pub fn request_close(hwnd: isize) -> bool {
    unsafe {
        PostMessageW(
            Some(HWND(hwnd as *mut core::ffi::c_void)),
            WM_CLOSE,
            WPARAM(0),
            LPARAM(0),
        )
        .is_ok()
    }
}

// ------------------------------------------------- hidden (tray) windows

/// Classes that belong to plumbing rather than to an app's visible window: IME
/// hosts, Qt/Chromium message windows, power-notification helpers.
fn is_plumbing_class(class: &str) -> bool {
    class.is_empty()
        || class.contains("MessageWindow")
        || class.contains("IME")
        || class.starts_with("Base_")
        || class.starts_with("DisplayICC")
        || class.starts_with("Chrome_System")
        // explorer.exe also owns the desktop and the taskbar; minimising those would
        // hide the shell instead of the folder window the user clicked.
        || matches!(
            class,
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        )
}

struct HiddenCollector {
    best: Option<(i64, isize)>,
}

unsafe extern "system" fn collect_hidden(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
    let collector = &mut *(lparam.0 as *mut HiddenCollector);
    let title = window_title(hwnd);
    if title.is_empty() {
        return true.into();
    }
    if is_plumbing_class(&class_name(hwnd)) {
        return true.into();
    }
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err() {
        return true.into();
    }
    let area = (rect.right - rect.left) as i64 * (rect.bottom - rect.top) as i64;
    // Tray helpers are tiny; a real main window is not.
    if area < 60_000 {
        return true.into();
    }
    if collector.best.map(|(best, _)| area > best).unwrap_or(true) {
        collector.best = Some((area, hwnd.0 as isize));
    }
    true.into()
}

fn process_image(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut size = buffer.len() as u32;
        let result =
            QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut size);
        let _ = CloseHandle(handle);
        result.ok()?;
        Some(String::from_utf16_lossy(&buffer[..size as usize]))
    }
}

pub fn pids_for_path(target: &str) -> Vec<u32> {
    let mut pids = Vec::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return pids;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                if let Some(path) = process_image(entry.th32ProcessID) {
                    if path.eq_ignore_ascii_case(target) {
                        pids.push(entry.th32ProcessID);
                    }
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    pids
}

/// Finds an app's window even when it is not a top-level window any more.
///
/// Apps that minimise to the tray (WeChat among them) re-parent their main window
/// under a message-only window, so `EnumWindows` stops seeing it and a second
/// launch is the only way to "open" them - which spawns a duplicate process. The
/// window is still reachable through its owning thread.
pub fn hidden_window(target: &str) -> Option<isize> {
    let pids = pids_for_path(target);
    if pids.is_empty() {
        return None;
    }
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else {
            return None;
        };
        let mut entry = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut collector = HiddenCollector { best: None };
        if Thread32First(snapshot, &mut entry).is_ok() {
            loop {
                if pids.contains(&entry.th32OwnerProcessID) {
                    let context = LPARAM(&mut collector as *mut HiddenCollector as isize);
                    let _ = EnumThreadWindows(entry.th32ThreadID, Some(collect_hidden), context);
                }
                if Thread32Next(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        collector.best.map(|(_, hwnd)| hwnd)
    }
}

/// Brings a hidden window back and reports whether it actually became visible.
pub fn restore_hidden_window(hwnd: isize) -> bool {
    let window = HWND(hwnd as *mut core::ffi::c_void);
    unsafe {
        let _ = ShowWindow(window, SW_SHOW);
        let _ = ShowWindow(window, SW_RESTORE);
        activate(hwnd);
        IsWindowVisible(window).as_bool()
    }
}
/// Is the foreground window owned by the same process as any of these windows?
///
/// Compared by process id rather than handle because the focused window is often a
/// child (the WebView or a dialog), not the top-level one we track.
pub fn is_foreground_of(hwnds: &[isize]) -> bool {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.0.is_null() {
            return false;
        }
        let mut foreground_pid = 0u32;
        if GetWindowThreadProcessId(foreground, Some(&mut foreground_pid)) == 0 || foreground_pid == 0 {
            return false;
        }
        hwnds.iter().any(|hwnd| {
            let mut pid = 0u32;
            GetWindowThreadProcessId(HWND(*hwnd as *mut core::ffi::c_void), Some(&mut pid));
            pid != 0 && pid == foreground_pid
        })
    }
}

/// Minimises a window (the second click on a dock icon).
pub fn minimize(hwnd: isize) {
    unsafe {
        let _ = ShowWindow(HWND(hwnd as *mut core::ffi::c_void), SW_MINIMIZE);
    }
}
/// Every visible top-level window owned by these processes.
pub fn windows_of_pids(pids: &[u32]) -> Vec<isize> {
    use windows::Win32::UI::WindowsAndMessaging::{GW_OWNER, GetWindow, IsWindowVisible};

    if pids.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut hwnd = unsafe { windows::Win32::UI::WindowsAndMessaging::GetTopWindow(None) };
    while let Ok(current) = hwnd {
        if current.is_invalid() {
            break;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(current, Some(&mut pid));
        }
        if pids.contains(&pid)
            && unsafe { IsWindowVisible(current).as_bool() }
            && unsafe { GetWindow(current, GW_OWNER).unwrap_or_default().is_invalid() }
            && !is_plumbing_class(&unsafe { class_name(current) })
            // Shell hosts and helper windows have no title; only real app windows
            // belong to the toggle.
            && !unsafe { window_title(current) }.is_empty()
        {
            found.push(current.0 as isize);
        }
        match unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindow(current, windows::Win32::UI::WindowsAndMessaging::GW_HWNDNEXT) } {
            Ok(next) if !next.is_invalid() => hwnd = Ok(next),
            _ => break,
        }
    }
    found
}

/// Is the foreground window owned by one of these processes?
pub fn is_foreground_pid(pids: &[u32]) -> bool {
    if pids.is_empty() {
        return false;
    }
    unsafe {
        let foreground = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
        if foreground.is_invalid() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(foreground, Some(&mut pid));
        pid != 0 && pids.contains(&pid) && !is_plumbing_class(&class_name(foreground))
    }
}