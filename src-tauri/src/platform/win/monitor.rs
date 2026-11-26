//! Monitor enumeration: physical bounds, work area (taskbar excluded), effective
//! DPI and a stable fingerprint used to persist widget placement (docs/03 §7).

use serde::Serialize;
use windows::core::BOOL;
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

const MONITORINFOF_PRIMARY: u32 = 0x1;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    /// `\\.\DISPLAY1`
    pub device: String,
    /// `\\.\DISPLAY1|1920x1080`
    pub fingerprint: String,
    /// Physical pixels.
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    /// Work area in physical pixels (taskbar excluded).
    pub work_left: i32,
    pub work_top: i32,
    pub work_right: i32,
    pub work_bottom: i32,
    pub scale: f64,
    pub primary: bool,
}

impl MonitorInfo {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }

    /// Work area size converted to logical pixels.
    pub fn work_size_logical(&self) -> (i32, i32) {
        let w = ((self.work_right - self.work_left) as f64 / self.scale).round() as i32;
        let h = ((self.work_bottom - self.work_top) as f64 / self.scale).round() as i32;
        (w, h)
    }
}

pub fn enumerate() -> Vec<MonitorInfo> {
    let mut out: Vec<MonitorInfo> = Vec::new();
    unsafe {
        let lparam = LPARAM(&mut out as *mut Vec<MonitorInfo> as isize);
        let _ = EnumDisplayMonitors(None, None, Some(enum_proc), lparam);
    }
    out.sort_by_key(|m| (!m.primary, m.left, m.top));
    out
}

pub fn primary() -> Option<MonitorInfo> {
    enumerate().into_iter().find(|m| m.primary)
}

pub fn find(fingerprint: Option<&str>) -> Option<MonitorInfo> {
    let all = enumerate();
    if let Some(wanted) = fingerprint {
        if let Some(found) = all.iter().find(|m| m.fingerprint == wanted) {
            return Some(found.clone());
        }
        tracing::warn!(wanted, "configured monitor fingerprint not present");
    }
    all.iter()
        .find(|m| m.primary)
        .cloned()
        .or_else(|| all.first().cloned())
}

unsafe extern "system" fn enum_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let out = unsafe { &mut *(data.0 as *mut Vec<MonitorInfo>) };

    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;

    let ok = unsafe { GetMonitorInfoW(hmonitor, &mut info as *mut _ as *mut MONITORINFO) };
    if ok.as_bool() {
        let device = String::from_utf16_lossy(&info.szDevice)
            .trim_end_matches('\0')
            .to_string();

        let monitor = info.monitorInfo.rcMonitor;
        let work = info.monitorInfo.rcWork;

        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let _ = unsafe { GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
        // A zero DPI from a failed call would produce nonsense coordinates.
        let dpi_x = if dpi_x == 0 { 96 } else { dpi_x };

        out.push(MonitorInfo {
            fingerprint: format!(
                "{}|{}x{}",
                device,
                monitor.right - monitor.left,
                monitor.bottom - monitor.top
            ),
            device,
            left: monitor.left,
            top: monitor.top,
            right: monitor.right,
            bottom: monitor.bottom,
            work_left: work.left,
            work_top: work.top,
            work_right: work.right,
            work_bottom: work.bottom,
            scale: dpi_x as f64 / 96.0,
            primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        });
    }

    BOOL(1) // keep enumerating
}
