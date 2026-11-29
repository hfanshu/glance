//! Wi-Fi scanning and connecting for the dock's network panel.
//!
//! The Windows network flyout belongs to Explorer and cannot be anchored anywhere,
//! so the dock draws its own panel and talks to the WLAN API directly.

use serde::Serialize;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WiFi::{
    DOT11_BSS_TYPE, WlanCloseHandle, WlanConnect, WlanEnumInterfaces, WlanFreeMemory,
    WlanGetAvailableNetworkList, WlanGetProfileList, WlanOpenHandle, WLAN_AVAILABLE_NETWORK,
    WLAN_AVAILABLE_NETWORK_CONNECTED, WLAN_AVAILABLE_NETWORK_HAS_PROFILE,
    WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST,
    WLAN_PROFILE_INFO_LIST, dot11_BSS_type_infrastructure, wlan_connection_mode_profile,
};
use windows::core::{GUID, PCWSTR};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WifiNetwork {
    pub ssid: String,
    /// 0-100 signal quality as reported by the driver.
    pub signal: u32,
    pub secured: bool,
    pub connected: bool,
    /// A saved profile exists, so one click can connect without a password.
    pub saved: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkState {
    /// False when Wi-Fi is off or there is no wireless adapter.
    pub wifi_available: bool,
    pub networks: Vec<WifiNetwork>,
}

struct WlanHandle(HANDLE);

impl Drop for WlanHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = WlanCloseHandle(self.0, None);
        }
    }
}

fn open_handle() -> Option<WlanHandle> {
    let mut version = 0u32;
    let mut handle = HANDLE::default();
    let result = unsafe { WlanOpenHandle(2, None, &mut version, &mut handle) };
    if result != 0 || handle.is_invalid() {
        return None;
    }
    Some(WlanHandle(handle))
}

fn utf16_field(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

fn interface_list(handle: &WlanHandle) -> Option<WLAN_INTERFACE_INFO_LIST> {
    let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    if unsafe { WlanEnumInterfaces(handle.0, None, &mut list) } != 0 || list.is_null() {
        return None;
    }
    let state = unsafe { std::ptr::read(list) };
    unsafe { WlanFreeMemory(list as *const core::ffi::c_void) };
    Some(state)
}

fn saved_profiles(handle: &WlanHandle, guid: &GUID) -> Vec<String> {
    let mut list: *mut WLAN_PROFILE_INFO_LIST = std::ptr::null_mut();
    if unsafe { WlanGetProfileList(handle.0, guid, None, &mut list) } != 0 || list.is_null() {
        return Vec::new();
    }
    let mut names = Vec::new();
    unsafe {
        let count = (*list).dwNumberOfItems as usize;
        // The binding declares these arrays with length 1; the real allocation has
        // `count` entries, so index through a pointer instead of the array.
        let base = (*list).ProfileInfo.as_ptr();
        for index in 0..count {
            names.push(utf16_field(&(*base.add(index)).strProfileName));
        }
        WlanFreeMemory(list as *const core::ffi::c_void);
    }
    names
}

fn ssid_of(network: &WLAN_AVAILABLE_NETWORK) -> String {
    let length = network.dot11Ssid.uSSIDLength as usize;
    let bytes = &network.dot11Ssid.ucSSID[..length.min(network.dot11Ssid.ucSSID.len())];
    String::from_utf8_lossy(bytes).to_string()
}

pub fn scan() -> NetworkState {
    let Some(handle) = open_handle() else {
        return NetworkState {
            wifi_available: false,
            networks: Vec::new(),
        };
    };
    let Some(interfaces) = interface_list(&handle) else {
        return NetworkState {
            wifi_available: false,
            networks: Vec::new(),
        };
    };
    if interfaces.dwNumberOfItems == 0 {
        return NetworkState {
            wifi_available: false,
            networks: Vec::new(),
        };
    }
    let guid = unsafe { interfaces.InterfaceInfo[0].InterfaceGuid };
    let saved = saved_profiles(&handle, &guid);

    let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
    // 3 = include hidden networks, so a joined network does not disappear.
    if unsafe { WlanGetAvailableNetworkList(handle.0, &guid, 3, None, &mut list) } != 0
        || list.is_null()
    {
        return NetworkState {
            wifi_available: true,
            networks: Vec::new(),
        };
    }

    let mut networks: Vec<WifiNetwork> = Vec::new();
    unsafe {
        let count = (*list).dwNumberOfItems as usize;
        let base = (*list).Network.as_ptr();
        for index in 0..count {
            let network = &*base.add(index);
            let ssid = ssid_of(network);
            if ssid.is_empty() {
                continue;
            }
            let profile = utf16_field(&network.strProfileName);
            let has_profile = network.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0
                || (!profile.is_empty() && saved.iter().any(|saved| *saved == profile));
            let connected = network.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0;

            if let Some(existing) = networks.iter_mut().find(|item| item.ssid == ssid) {
                existing.signal = existing.signal.max(network.wlanSignalQuality);
                existing.connected |= connected;
                existing.saved |= has_profile;
                continue;
            }
            networks.push(WifiNetwork {
                ssid,
                signal: network.wlanSignalQuality,
                secured: network.bSecurityEnabled.as_bool(),
                connected,
                saved: has_profile,
            });
        }
        WlanFreeMemory(list as *const core::ffi::c_void);
    }

    // Connected first, then strongest signal.
    networks.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.signal.cmp(&a.signal)));
    networks.truncate(12);

    NetworkState {
        wifi_available: true,
        networks,
    }
}

/// Connects to a saved profile. Returns a human readable error otherwise.
pub fn connect(ssid: &str) -> Result<(), String> {
    let handle = open_handle().ok_or_else(|| "WLAN 服务不可用".to_string())?;
    let interfaces = interface_list(&handle).ok_or_else(|| "没有无线网卡".to_string())?;
    if interfaces.dwNumberOfItems == 0 {
        return Err("没有无线网卡".to_string());
    }
    let guid = unsafe { interfaces.InterfaceInfo[0].InterfaceGuid };

    let profiles = saved_profiles(&handle, &guid);
    let profile = profiles
        .iter()
        .find(|profile| profile.as_str() == ssid)
        .ok_or_else(|| format!("没有保存的配置：{ssid}（请先在系统设置里连接一次）"))?;

    let mut wide: Vec<u16> = profile.encode_utf16().collect();
    wide.push(0);
    let parameters = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: wlan_connection_mode_profile,
        strProfile: PCWSTR(wide.as_ptr()),
        pDot11Ssid: std::ptr::null_mut(),
        pDesiredBssidList: std::ptr::null_mut(),
        dot11BssType: DOT11_BSS_TYPE(dot11_BSS_type_infrastructure.0),
        dwFlags: 0,
    };

    let result = unsafe { WlanConnect(handle.0, &guid, &parameters, None) };
    if result == 0 {
        Ok(())
    } else {
        Err(format!("连接失败（错误码 {result}）"))
    }
}
