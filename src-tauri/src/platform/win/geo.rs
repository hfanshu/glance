//! Windows location for the weather widget.
//!
//! Uses the OS geolocation stack (`Windows.Devices.Geolocation`): it is the only
//! source that does not send the user's address to a third party, and it already
//! respects the system-wide location consent. It commonly fails on desktops -
//! location services off, or no positioning hardware - so every failure returns a
//! message the UI can show instead of silently falling back to a default city.

use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
use windows_future::{AsyncStatus, IAsyncOperation};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

/// WinRT operations must not block forever: a desktop with location turned off
/// can sit in `Started` for a long time.
const LOCATION_TIMEOUT: Duration = Duration::from_secs(6);

/// Blocks on the WinRT operations, so callers must not be on the UI thread.
pub fn current_coordinates() -> Result<(f64, f64)> {
    unsafe {
        // WinRT needs an apartment; MTA is fine for a one-shot blocking call.
        let initialized = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let result = read_position();
        if initialized {
            CoUninitialize();
        }
        result
    }
}

/// Polls a WinRT operation until it finishes.
///
/// `windows` 0.62 does not expose a blocking `get()` on `IAsyncOperation`, and
/// awaiting it would need the future to be `Send`, which WinRT types are not.
fn wait_for<T: windows::core::RuntimeType>(operation: &IAsyncOperation<T>) -> Result<T> {
    let deadline = Instant::now() + LOCATION_TIMEOUT;
    loop {
        match operation.Status().context("cannot read operation status")? {
            AsyncStatus::Completed => {
                return operation.GetResults().context("operation failed");
            }
            AsyncStatus::Canceled => return Err(anyhow!("location request was canceled")),
            AsyncStatus::Error => return Err(anyhow!("location request failed")),
            _ => {
                if Instant::now() >= deadline {
                    return Err(anyhow!(
                        "定位超时：系统定位服务可能已关闭（设置 → 隐私 → 位置）"
                    ));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    }
}

unsafe fn read_position() -> Result<(f64, f64)> {
    let access = wait_for(
        &Geolocator::RequestAccessAsync().context("geolocation is unavailable on this system")?,
    )
    .context("location permission request failed")?;

    if access != GeolocationAccessStatus::Allowed {
        return Err(anyhow!(
            "系统未授予定位权限，请在「设置 → 隐私 → 位置」中打开定位"
        ));
    }

    let locator = Geolocator::new().context("cannot create geolocator")?;
    let position = wait_for(
        &locator
            .GetGeopositionAsync()
            .context("location request failed")?,
    )
    .context("no location reading (no Wi-Fi positioning or GPS available)")?;

    let coordinate = position.Coordinate().context("position has no coordinate")?;
    let point = coordinate.Point().context("coordinate has no point")?;
    let geo = point.Position().context("geopoint has no position")?;

    if geo.Latitude == 0.0 && geo.Longitude == 0.0 {
        return Err(anyhow!("系统返回了空坐标，定位可能被关闭"));
    }
    Ok((geo.Latitude, geo.Longitude))
}
