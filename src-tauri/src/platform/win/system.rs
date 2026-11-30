//! System indicators for the dock: volume, network, battery and IME state.
//!
//! These are the pieces of the taskbar's notification area that make sense inside
//! a dock. Third-party tray icons (PowerToys and friends) belong to other
//! processes and Windows 11 draws them with XAML islands, so they cannot be
//! mirrored reliably; this module reports the system state itself instead.

use serde::Serialize;
use windows::core::Interface;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_INCLUDE_PREFIX, GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::AF_UNSPEC;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::Input::Ime::{
    IME_CHOTKEY_IME_NONIME_TOGGLE, IME_CMODE_NATIVE, IME_CONVERSION_MODE, IME_SENTENCE_MODE,
    ImmGetContext, ImmGetConversionStatus, ImmReleaseContext, ImmSimulateHotKey,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemStatus {
    /// 0-100, the master output volume.
    pub volume: u8,
    pub muted: bool,
    /// `wifi`, `ethernet` or `offline`.
    pub network: String,
    pub has_battery: bool,
    /// 0-100 when a battery is present.
    pub battery: Option<u8>,
    pub charging: bool,
    /// `中` while a Chinese IME is in native mode, `英` for direct input.
    pub ime: String,
}

pub(super) struct ComApartment(bool);

pub(super) fn com_apartment() -> ComApartment {
    ComApartment::new()

}

impl ComApartment {
    fn new() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        // RPC_E_CHANGED_MODE: already initialised with another model, still usable.
        Self(hr.is_ok())
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn with_endpoint_volume<T>(f: impl FnOnce(&IAudioEndpointVolume) -> T) -> Option<T> {
    let _com = ComApartment::new();
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let endpoint = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()?;
        Some(f(&endpoint))
    }
}

pub fn volume() -> (u8, bool) {
    with_endpoint_volume(|endpoint| unsafe {
        let level = endpoint.GetMasterVolumeLevelScalar().unwrap_or(0.0);
        let muted = endpoint.GetMute().map(|value| value.as_bool()).unwrap_or(false);
        ((level * 100.0).round().clamp(0.0, 100.0) as u8, muted)
    })
    .unwrap_or((0, false))
}

pub fn set_volume(level: u8) {
    with_endpoint_volume(|endpoint| unsafe {
        let scalar = (level.min(100) as f32) / 100.0;
        let _ = endpoint.SetMasterVolumeLevelScalar(scalar, std::ptr::null());
        if level > 0 {
            let _ = endpoint.SetMute(false, std::ptr::null());
        }
    });
}

pub fn toggle_mute() -> bool {
    with_endpoint_volume(|endpoint| unsafe {
        let muted = endpoint.GetMute().map(|value| value.as_bool()).unwrap_or(false);
        let _ = endpoint.SetMute(!muted, std::ptr::null());
        !muted
    })
    .unwrap_or(false)
}

pub fn power() -> (bool, Option<u8>, bool) {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe {
        if GetSystemPowerStatus(&mut status).is_err() {
            return (false, None, false);
        }
    }
    // 255 means "unknown"; 128 means "no battery".
    let has_battery = status.BatteryFlag != 128 && status.BatteryLifePercent != 255;
    let battery = if status.BatteryLifePercent <= 100 {
        Some(status.BatteryLifePercent)
    } else {
        None
    };
    // ACLineStatus: 1 = plugged in.
    (has_battery, battery, status.ACLineStatus == 1)
}

pub fn network() -> String {
    unsafe {
        let mut size: u32 = 16 * 1024;
        let mut buffer = vec![0u8; size as usize];
        let mut result = GetAdaptersAddresses(
            AF_UNSPEC.0 as u32,
            GAA_FLAG_INCLUDE_PREFIX,
            None,
            Some(buffer.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
            &mut size,
        );
        if result == windows::Win32::Foundation::ERROR_BUFFER_OVERFLOW.0 {
            buffer.resize(size as usize, 0);
            result = GetAdaptersAddresses(
                AF_UNSPEC.0 as u32,
                GAA_FLAG_INCLUDE_PREFIX,
                None,
                Some(buffer.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut size,
            );
        }
        if result != 0 {
            return "offline".to_string();
        }

        let mut current = buffer.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        let mut kind = "offline";
        while !current.is_null() {
            let adapter = &*current;
            let up = adapter.OperStatus == IfOperStatusUp;
            // IF_TYPE_IEEE80211 = 71, IF_TYPE_ETHERNET_CSMACD = 6.
            if up {
                match adapter.IfType {
                    71 => {
                        kind = "wifi";
                        break;
                    }
                    6 => kind = "ethernet",
                    _ => {}
                }
            }
            current = adapter.Next;
        }
        kind.to_string()
    }
}

/// `中` when the focused context is in native (Chinese) input mode, `英` otherwise.
pub fn ime() -> String {
    if let Some(native) = super::tsf::native_mode() {
        return if native { "中".to_string() } else { "英".to_string() };
    }
    ime_imm()
}

fn ime_imm() -> String {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.0.is_null() {
            return String::new();
        }
        let thread = GetWindowThreadProcessId(foreground, None);
        let layout = GetKeyboardLayout(thread);
        let lang = ((layout.0 as usize) & 0xFFFF) as u16;
        // 0x0804 is Chinese (simplified); anything else is treated as direct input.
        if lang != 0x0804 {
            return "英".to_string();
        }
        let context = ImmGetContext(foreground);
        if context.0.is_null() {
            return "英".to_string();
        }
        let mut conversion = IME_CONVERSION_MODE(0);
        let mut sentence = IME_SENTENCE_MODE(0);
        let ok = ImmGetConversionStatus(context, Some(&mut conversion), Some(&mut sentence)).as_bool();
        let _ = ImmReleaseContext(foreground, context);
        if ok && (conversion & IME_CMODE_NATIVE).0 != 0 {
            "中".to_string()
        } else {
            "英".to_string()
        }
    }
}

/// Flips the Chinese IME between native and direct input.
pub fn toggle_ime() -> bool {
    if let Some(native) = super::tsf::toggle() {
        return native;
    }
    toggle_ime_imm()
}

fn toggle_ime_imm() -> bool {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.0.is_null() {
            return false;
        }
        // The hotkey is delivered to the focused window, exactly like pressing the
        // user's own IME switch key.
        ImmSimulateHotKey(foreground, IME_CHOTKEY_IME_NONIME_TOGGLE).as_bool()
    }
}

/// Re-focus helper used by the front end after a toggle click.
pub fn noop_focus(_hwnd: HWND) {
    let _: WPARAM = WPARAM(0);
    let _: LPARAM = LPARAM(0);
}

pub fn status() -> SystemStatus {
    let (volume, muted) = volume();
    let (has_battery, battery, charging) = power();
    SystemStatus {
        volume,
        muted,
        network: network(),
        has_battery,
        battery,
        charging,
        ime: ime(),
    }
}

/// Opens the Windows notification centre (`Win+N` equivalent).
pub fn open_action_center() -> bool {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = "ms-actioncenter:\0".encode_utf16().collect();
    unsafe {
        let result = ShellExecuteW(
            None,
            windows::core::PCWSTR(verb.as_ptr()),
            windows::core::PCWSTR(target.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
        // ShellExecuteW returns a value greater than 32 on success.
        result.0 as isize > 32
    }
}
/// Cycles the input method with the shell's own switcher (Win+Space).
///
/// Both installed input methods report the same keyboard layout id, so there is no
/// reliable way to observe the switch from outside; the shell handles it exactly as
/// it would for a real key press.
pub fn switch_input_method() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
        SendInput, VIRTUAL_KEY, VK_LWIN, VK_SPACE,
    };

    fn key(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    let inputs = [
        key(VK_LWIN, KEYBD_EVENT_FLAGS(0)),
        key(VK_SPACE, KEYBD_EVENT_FLAGS(0)),
        key(VK_SPACE, KEYEVENTF_KEYUP),
        key(VK_LWIN, KEYEVENTF_KEYUP),
    ];
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    sent == inputs.len() as u32
}

/// Opens the Windows network flyout.
pub fn open_network_flyout() -> bool {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = "ms-availablenetworks:\0".encode_utf16().collect();
    unsafe {
        let result = ShellExecuteW(
            None,
            windows::core::PCWSTR(verb.as_ptr()),
            windows::core::PCWSTR(target.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
        result.0 as isize > 32
    }
}
#[derive(Debug, Clone, serde::Serialize)]
pub struct ForegroundApp {
    pub title: String,
    pub app: String,
}

/// The window the user is working in, for the menu bar's title.
pub fn foreground_app() -> ForegroundApp {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};

    let mut title = String::new();
    let mut app = String::new();

    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return ForegroundApp { title, app };
        }
        let mut buffer = [0u16; 512];
        let length = GetWindowTextW(hwnd, &mut buffer);
        if length > 0 {
            title = String::from_utf16_lossy(&buffer[..length as usize]);
        }

        let mut pid = 0u32;
        windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != 0 {
            if let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                let mut path = [0u16; 512];
                let mut size = path.len() as u32;
                if QueryFullProcessImageNameW(
                    process,
                    PROCESS_NAME_WIN32,
                    windows::core::PWSTR(path.as_mut_ptr()),
                    &mut size,
                )
                .is_ok()
                {
                    let full = String::from_utf16_lossy(&path[..size as usize]);
                    app = full
                        .rsplit(['\\', '/'])
                        .next()
                        .unwrap_or(&full)
                        .trim_end_matches(".exe")
                        .to_string();
                }
                let _ = CloseHandle(process);
            }
        }
    }

    ForegroundApp { title, app }
}