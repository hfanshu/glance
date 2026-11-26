//! App icon extraction for the dock.
//!
//! Uses `IShellItemImageFactory`, which is what Explorer itself uses: it handles
//! `.exe`, `.lnk`, UWP packages and even `.url` files, and returns a bitmap the
//! size we ask for. The results are cached per (path, mtime) because extracting
//! an icon costs a few milliseconds and the dock refreshes every couple seconds.

use std::collections::HashMap;
use std::sync::Mutex;

use base64::Engine as _;
use image::{ImageFormat, RgbaImage};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{SIZE, TRUE};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY,
};

static CACHE: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

/// Cached `data:image/png;base64,...` for `path`, or None when the shell cannot
/// produce an image (missing file, unsupported type).
pub fn data_url(path: &str, size: u32) -> Option<String> {
    let key = format!("{path}|{size}|{}", mtime(path));

    if let Some(hit) = cache_get(&key) {
        return hit;
    }
    let value = render(path, size);
    cache_put(&key, value.clone());
    value
}

fn cache_get(key: &str) -> Option<Option<String>> {
    let guard = CACHE.lock().unwrap_or_else(|err| err.into_inner());
    guard.as_ref().and_then(|map| map.get(key).cloned())
}

fn cache_put(key: &str, value: Option<String>) {
    let mut guard = CACHE.lock().unwrap_or_else(|err| err.into_inner());
    guard.get_or_insert_with(HashMap::new).insert(key.to_string(), value);
}

fn mtime(path: &str) -> u64 {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn render(path: &str, size: u32) -> Option<String> {
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();

    let hbitmap = unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        factory
            .GetImage(
                SIZE {
                    cx: size as i32,
                    cy: size as i32,
                },
                SIIGBF_ICONONLY,
            )
            .ok()?
    };

    let image = unsafe { bitmap_to_rgba(hbitmap) };
    unsafe {
        let _ = DeleteObject(HGDIOBJ(hbitmap.0));
    }

    let image = image?;
    encode_png(&image)
}

unsafe fn bitmap_to_rgba(hbitmap: HBITMAP) -> Option<RgbaImage> {
    let mut bitmap = BITMAP::default();
    let read = GetObjectW(
        HGDIOBJ(hbitmap.0),
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bitmap as *mut BITMAP as *mut core::ffi::c_void),
    );
    if read == 0 || bitmap.bmWidth <= 0 || bitmap.bmHeight <= 0 {
        return None;
    }

    let (width, height) = (bitmap.bmWidth, bitmap.bmHeight);
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Negative height asks for a top-down buffer, matching PNG row order.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut buffer = vec![0u8; (width * height * 4) as usize];
    let hdc = GetDC(None);
    let lines = GetDIBits(
        hdc,
        hbitmap,
        0,
        height as u32,
        Some(buffer.as_mut_ptr() as *mut core::ffi::c_void),
        &mut info,
        DIB_RGB_COLORS,
    );
    ReleaseDC(None, hdc);
    if lines == 0 {
        return None;
    }

    // Shell bitmaps are BGRA and premultiplied; PNG wants straight alpha.
    let mut opaque_pixels = 0usize;
    for pixel in buffer.chunks_exact_mut(4) {
        let (b, g, r, a) = (pixel[0], pixel[1], pixel[2], pixel[3]);
        if a == 0 && (b | g | r) != 0 {
            // Some providers hand back zeroed alpha for a fully opaque icon.
            pixel.copy_from_slice(&[r, g, b, 255]);
            opaque_pixels += 1;
            continue;
        }
        if a == 0 {
            pixel.copy_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let un = |channel: u8| ((channel as u32 * 255) / a as u32).min(255) as u8;
        pixel.copy_from_slice(&[un(r), un(g), un(b), a]);
    }

    let image = RgbaImage::from_raw(width as u32, height as u32, buffer)?;
    if opaque_pixels == 0 && image.pixels().all(|p| p[3] == 0) {
        // Fully transparent result means the extraction failed silently.
        return None;
    }
    Some(image)
}

fn encode_png(image: &RgbaImage) -> Option<String> {
    let mut png: Vec<u8> = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut png);
    image::write_buffer_with_format(
        &mut cursor,
        image.as_raw(),
        image.width(),
        image.height(),
        image::ColorType::Rgba8,
        ImageFormat::Png,
    )
    .ok()?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&png);
    Some(format!("data:image/png;base64,{encoded}"))
}

/// Trims a path to its file name without extension, used when no better title
/// is available.
pub fn display_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string())
}

#[allow(dead_code)]
fn _assert_true() -> bool {
    TRUE.as_bool()
}
