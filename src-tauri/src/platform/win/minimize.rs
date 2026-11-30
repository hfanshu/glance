//! macOS-style minimize animation: a snapshot of the window shrinks into the dock.
//!
//! A global `EVENT_SYSTEM_MINIMIZESTART` hook captures the window just before it
//! turns into a taskbar button, then a borderless layered popup replays that bitmap
//! shrinking towards the dock, fading out as it lands.

use std::sync::atomic::{AtomicIsize, AtomicI32, Ordering};
use std::sync::Once;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, StretchBlt, SRCCOPY,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::EVENT_SYSTEM_MINIMIZESTART;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetWindowRect,
    IsWindowVisible, LWA_ALPHA, MSG, MoveWindow, OBJID_WINDOW, RegisterClassW, SetLayeredWindowAttributes,
    ShowWindow, TranslateMessage, WINEVENT_OUTOFCONTEXT, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, SW_SHOWNOACTIVATE, SW_HIDE,
};

/// Source bitmap of the window being minimized, shared with the ghost's wndproc.
static SOURCE_DC: AtomicIsize = AtomicIsize::new(0);
static SOURCE_W: AtomicI32 = AtomicI32::new(0);
static SOURCE_H: AtomicI32 = AtomicI32::new(0);
/// Frames of the animation, played by the ghost window procedure.
static FRAME: AtomicI32 = AtomicI32::new(0);
static FRAME_TOTAL: AtomicI32 = AtomicI32::new(0);
static FROM: AtomicIsize = AtomicIsize::new(0);
static TO: AtomicIsize = AtomicIsize::new(0);
static GHOST: AtomicIsize = AtomicIsize::new(0);

/// Most recent snapshot of the foreground window. Capturing on demand is too late
/// (the window has already collapsed by the time the event reaches this thread), so
/// the image is kept warm in the background.
struct Snapshot {
    hwnd: isize,
    dc: isize,
    bitmap: isize,
    width: i32,
    height: i32,
}

static SNAPSHOT: std::sync::Mutex<Option<Snapshot>> = std::sync::Mutex::new(None);
/// Set while the ghost is replaying the snapshot, so the capture thread leaves it alone.
static SNAPSHOT_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const SNAPSHOT_MAX_WIDTH: i32 = 720;
/// Snapshot attached to the animation currently playing (0 = none).
static GHOST_DC: AtomicIsize = AtomicIsize::new(0);
static GHOST_SRC_W: AtomicI32 = AtomicI32::new(0);
static GHOST_SRC_H: AtomicI32 = AtomicI32::new(0);
const SNAPSHOT_INTERVAL_MS: u64 = 350;

const CLASS_NAME: &str = "GlanceMinimizeGhost";
const FRAMES: i32 = 18;
const FRAME_MS: u64 = 16;

static STARTED: Once = Once::new();

pub fn start() {
    STARTED.call_once(|| {
        std::thread::spawn(|| unsafe {
            let hook: HWINEVENTHOOK = SetWinEventHook(
                EVENT_SYSTEM_MINIMIZESTART,
                EVENT_SYSTEM_MINIMIZESTART,
                None,
                Some(on_minimize),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            if hook.is_invalid() {
                tracing::warn!("minimize hook unavailable");
                return;
            }
            tracing::info!("minimize animation hook installed");
            warm_snapshots();
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            let _ = UnhookWinEvent(hook);
        });
    });
}

unsafe extern "system" fn on_minimize(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if event != EVENT_SYSTEM_MINIMIZESTART
        || id_object != OBJID_WINDOW.0
        || id_child != 0
    {
        return;
    }

    if hwnd.is_invalid() || !IsWindowVisible(hwnd).as_bool() {
        tracing::debug!("minimize skipped: not visible");
        return;
    }

    // Our own surfaces must not animate into themselves.
    let mut pid = 0u32;
    windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == std::process::id() {
        return;
    }

    // The callback runs after the window has already collapsed, so GetWindowRect
    // reports the 160x28 placeholder. The restored rectangle is what we animate.
    let mut placement = windows::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT {
        length: std::mem::size_of::<windows::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    let placed =
        windows::Win32::UI::WindowsAndMessaging::GetWindowPlacement(hwnd, &mut placement).is_ok();
    let mut rect = if placed {
        placement.rcNormalPosition
    } else {
        RECT::default()
    };
    if !placed || rect.right - rect.left < 80 {
        let mut fallback = RECT::default();
        let _ = GetWindowRect(hwnd, &mut fallback);
        if fallback.right - fallback.left >= 80 {
            rect = fallback;
        }
    }
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if width < 80 || height < 60 || width > 4000 || height > 3000 {
        return;
    }

    // The window has already collapsed when the out-of-context callback runs, so a
    // snapshot would be blank. The ghost is a deliberate placeholder instead: a
    // translucent card that shrinks into the dock.
    // Bind the warm snapshot when it belongs to this window.
    {
        let mut attached = (0isize, 0i32, 0i32);
        if let Ok(slot) = SNAPSHOT.lock() {
            if let Some(snapshot) = slot.as_ref() {
                if snapshot.hwnd == hwnd.0 as isize {
                    attached = (snapshot.dc, snapshot.width, snapshot.height);
                    SNAPSHOT_BUSY.store(true, Ordering::Relaxed);
                }
            }
        }
        GHOST_DC.store(attached.0, Ordering::Relaxed);
        GHOST_SRC_W.store(attached.1, Ordering::Relaxed);
        GHOST_SRC_H.store(attached.2, Ordering::Relaxed);
    }

    let (target_x, target_y, target_w, target_h) = target_of();
    FROM.store(pack(rect.left, rect.top, width, height), Ordering::Relaxed);
    TO.store(pack(target_x, target_y, target_w, target_h), Ordering::Relaxed);
    SOURCE_W.store(width, Ordering::Relaxed);
    SOURCE_H.store(height, Ordering::Relaxed);
    FRAME.store(0, Ordering::Relaxed);
    FRAME_TOTAL.store(FRAMES, Ordering::Relaxed);

    let ghost = open_ghost(rect.left, rect.top, width, height);
    if ghost.is_invalid() {
        tracing::warn!("minimize ghost could not be created");
        return;
    }
    tracing::info!(
        "minimize animation from {},{} {}x{}",
        rect.left,
        rect.top,
        width,
        height
    );

    play(ghost);

    let _ = ShowWindow(ghost, SW_HIDE);
    let _ = DestroyWindow(ghost);
    GHOST_DC.store(0, Ordering::Relaxed);
    SNAPSHOT_BUSY.store(false, Ordering::Relaxed);
}

fn cleanup(
    memory: windows::Win32::Graphics::Gdi::HDC,
    bitmap: windows::Win32::Graphics::Gdi::HBITMAP,
    previous: windows::Win32::Graphics::Gdi::HGDIOBJ,
) {
    unsafe {
        SelectObject(memory, previous);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
    }
}

/// Where the ghost lands: the vertical centre of the dock bar, horizontally centred.
fn target_of() -> (i32, i32, i32, i32) {
    use crate::platform::win::monitor;

    let Some(primary) = monitor::enumerate().into_iter().find(|m| m.primary) else {
        return (0, 0, 40, 40);
    };
    let scale = primary.scale.max(0.5);
    let screen_w = ((primary.right - primary.left) as f64 / scale) as i32;
    let bar_bottom = ((primary.bottom - primary.top) as f64 / scale) as i32 - 10;
    let bar_top = bar_bottom - 60;
    let size = 44;
    (
        primary.left + ((screen_w - size) / 2),
        primary.top + bar_top + (60 - size) / 2,
        size,
        size,
    )
}

fn pack(x: i32, y: i32, w: i32, h: i32) -> isize {
    (((x as i64 & 0xFFFF) << 48) | ((y as i64 & 0xFFFF) << 32) | ((w as i64 & 0xFFFF) << 16) | (h as i64 & 0xFFFF))
        as isize
}

fn unpack(value: isize) -> (i32, i32, i32, i32) {
    let v = value as i64;
    (
        (((v >> 48) & 0xFFFF) as i32),
        (((v >> 32) & 0xFFFF) as i32),
        (((v >> 16) & 0xFFFF) as i32),
        ((v & 0xFFFF) as i32),
    )
}

unsafe fn open_ghost(x: i32, y: i32, w: i32, h: i32) -> HWND {
    let class: Vec<u16> = CLASS_NAME.encode_utf16().chain(std::iter::once(0)).collect();
    let instance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
    let mut wc = WNDCLASSW {
        lpfnWndProc: Some(ghost_proc),
        hInstance: instance.into(),
        lpszClassName: windows::core::PCWSTR(class.as_ptr()),
        ..Default::default()
    };
    RegisterClassW(&wc);

    let name = windows::core::PCWSTR(class.as_ptr());
    let empty = windows::core::PCWSTR::null();
    let ghost = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
        name,
        empty,
        WS_POPUP,
        x,
        y,
        w,
        h,
        None,
        None,
        Some(instance.into()),
        None,
    )
    .unwrap_or_default();
    if !ghost.is_invalid() {
        GHOST.store(ghost.0 as isize, Ordering::Relaxed);
        let _ = ShowWindow(ghost, SW_SHOWNOACTIVATE);
    }
    ghost
}

unsafe fn play(ghost: HWND) {
    let (fx, fy, fw, fh) = unpack(FROM.load(Ordering::Relaxed));
    let (tx, ty, tw, th) = unpack(TO.load(Ordering::Relaxed));
    for frame in 1..=FRAMES {
        FRAME.store(frame, Ordering::Relaxed);
        let t = frame as f32 / FRAMES as f32;
        // easeInOutQuad so the ghost accelerates into the dock.
        let eased = if t < 0.5 { 2.0 * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(2) / 2.0 };
        let x = fx + ((tx - fx) as f32 * eased) as i32;
        let y = fy + ((ty - fy) as f32 * eased) as i32;
        let w = (fw as f32 + (tw - fw) as f32 * eased).max(16.0) as i32;
        let h = (fh as f32 + (th - fh) as f32 * eased).max(16.0) as i32;
        let _ = MoveWindow(ghost, x, y, w, h, true);
        let alpha = (220.0 * (1.0 - eased * 0.55)).max(60.0) as u8;
        let _ = SetLayeredWindowAttributes(ghost, COLORREF(0), alpha, LWA_ALPHA);
        std::thread::sleep(std::time::Duration::from_millis(FRAME_MS));
    }
}

unsafe extern "system" fn ghost_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    const WM_PAINT: u32 = 0x000F;
    const WM_ERASEBKGND: u32 = 0x0014;

    match message {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
            let dc = windows::Win32::Graphics::Gdi::BeginPaint(hwnd, &mut ps);
            let mut rect = RECT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rect);
            let source = GHOST_DC.load(Ordering::Relaxed);
            if source != 0 {
                let _ = StretchBlt(
                    dc,
                    0,
                    0,
                    rect.right,
                    rect.bottom,
                    Some(windows::Win32::Graphics::Gdi::HDC(source as *mut core::ffi::c_void)),
                    0,
                    0,
                    GHOST_SRC_W.load(Ordering::Relaxed),
                    GHOST_SRC_H.load(Ordering::Relaxed),
                    SRCCOPY,
                );
                let _ = windows::Win32::Graphics::Gdi::EndPaint(hwnd, &ps);
                return LRESULT(0);
            }
            let brush =
                windows::Win32::Graphics::Gdi::CreateSolidBrush(COLORREF(0x00F0_F0F0));
            let pen = windows::Win32::Graphics::Gdi::CreatePen(
                windows::Win32::Graphics::Gdi::PS_SOLID,
                1,
                COLORREF(0x00D0_D0D0),
            );
            let old_brush = SelectObject(dc, brush.into());
            let old_pen = SelectObject(dc, pen.into());
            let radius = (rect.bottom / 6).max(6);
            let _ = windows::Win32::Graphics::Gdi::RoundRect(
                dc,
                0,
                0,
                rect.right,
                rect.bottom,
                radius,
                radius,
            );
            SelectObject(dc, old_brush);
            SelectObject(dc, old_pen);
            let _ = DeleteObject(brush.into());
            let _ = DeleteObject(pen.into());
            let _ = windows::Win32::Graphics::Gdi::EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

/// Keeps a small bitmap of whatever window is in front, refreshed a few times a
/// second. Cheap because it only runs while the foreground window is stable.
fn warm_snapshots() {
    std::thread::spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_millis(SNAPSHOT_INTERVAL_MS));
        if SNAPSHOT_BUSY.load(Ordering::Relaxed) {
            continue;
        }
        unsafe {
            let hwnd = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
            if hwnd.is_invalid() || !IsWindowVisible(hwnd).as_bool() {
                continue;
            }
            let mut pid = 0u32;
            windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == std::process::id() {
                continue;
            }
            if SNAPSHOT.lock().ok().and_then(|slot| slot.as_ref().map(|s| s.hwnd)) == Some(hwnd.0 as isize) {
                continue;
            }

            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_err() {
                continue;
            }
            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;
            if width < 120 || height < 90 || width > 6000 || height > 4000 {
                continue;
            }
            let factor = (SNAPSHOT_MAX_WIDTH as f32 / width as f32).min(1.0);
            let (tw, th) = ((width as f32 * factor) as i32, (height as f32 * factor) as i32);

            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, tw, th);
            let previous = SelectObject(memory, bitmap.into());
            let captured = windows::Win32::Storage::Xps::PrintWindow(
                hwnd,
                memory,
                windows::Win32::Storage::Xps::PRINT_WINDOW_FLAGS(2),
            )
            .as_bool();
            SelectObject(memory, previous);
            ReleaseDC(None, screen);

            if !captured {
                let _ = DeleteObject(bitmap.into());
                let _ = DeleteDC(memory);
                continue;
            }

            let mut slot = match SNAPSHOT.lock() {
                Ok(slot) => slot,
                Err(_) => continue,
            };
            if let Some(old) = slot.take() {
                let _ = DeleteObject(windows::Win32::Graphics::Gdi::HBITMAP(old.bitmap as *mut core::ffi::c_void).into());
                let _ = DeleteDC(windows::Win32::Graphics::Gdi::HDC(old.dc as *mut core::ffi::c_void));
            }
            *slot = Some(Snapshot {
                hwnd: hwnd.0 as isize,
                dc: memory.0 as isize,
                bitmap: bitmap.0 as isize,
                width: tw,
                height: th,
            });
        }
    });
}