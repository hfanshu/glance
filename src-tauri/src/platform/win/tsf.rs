//! IME state for the dock, via TSF.
//!
//! Windows 11 input methods are TSF based: a WebView2 or UWP window has no IMM
//! context at all, so `ImmGetContext` returns null and `ImmSimulateHotKey` does
//! nothing. The TSF compartment "keyboard open/close" is the real 中/英 switch.

use windows::core::Interface;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::TextServices::{
    CLSID_TF_ThreadMgr, GUID_COMPARTMENT_KEYBOARD_OPENCLOSE, ITfCompartment, ITfCompartmentMgr,
    ITfContext, ITfDocumentMgr, ITfThreadMgr,
};

struct ThreadMgr {
    manager: ITfThreadMgr,
    client_id: u32,
}

impl ThreadMgr {
    fn attach() -> Option<Self> {
        unsafe {
            let manager: ITfThreadMgr =
                CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER).ok()?;
            let client_id = manager.Activate().ok()?;
            Some(Self { manager, client_id })
        }
    }

    fn compartment(&self) -> Option<ITfCompartment> {
        unsafe {
            let document: ITfDocumentMgr = self.manager.GetFocus().ok()?;
            let context: ITfContext = document.GetTop().ok()?;
            let manager: ITfCompartmentMgr = context.cast().ok()?;
            manager
                .GetCompartment(&GUID_COMPARTMENT_KEYBOARD_OPENCLOSE)
                .ok()
        }
    }
}

impl Drop for ThreadMgr {
    fn drop(&mut self) {
        unsafe {
            let _ = self.manager.Deactivate();
        }
    }
}

fn value_to_i32(value: &VARIANT) -> i32 {
    // The compartment stores a VT_I4; anything else is treated as "off".
    unsafe { value.Anonymous.Anonymous.Anonymous.lVal }
}

/// `Some(true)` when the focused context is in native (Chinese) input mode.
pub fn native_mode() -> Option<bool> {
    let _com = super::system::com_apartment();
    let thread = ThreadMgr::attach()?;
    let compartment = thread.compartment()?;
    let value = unsafe { compartment.GetValue().ok()? };
    Some(value_to_i32(&value) != 0)
}

/// Flips 中/英. Returns the new mode when the switch was accepted.
pub fn toggle() -> Option<bool> {
    let _com = super::system::com_apartment();
    let thread = ThreadMgr::attach()?;
    let compartment = thread.compartment()?;
    let current = unsafe { compartment.GetValue().ok()? };
    let next = value_to_i32(&current) == 0;
    let target = VARIANT::from(if next { 1i32 } else { 0i32 });
    unsafe {
        compartment.SetValue(0, &target).ok()?;
    }
    Some(next)
}
