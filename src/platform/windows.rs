//! Windows works in physical pixels throughout, including on mixed-DPI desktops.
use super::{Capture, CaptureMode};
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use std::{io, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::*,
    Storage::Xps::PrintWindow,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

mod selector;
mod tray;
pub use tray::listen;

pub fn copy(image: &RgbaImage) -> Result<()> {
    // arboard publishes both PNG and CF_DIBV5 and transfers ownership to Windows.
    arboard::Clipboard::new()?.set_image(arboard::ImageData {
        width: image.width() as usize,
        height: image.height() as usize,
        bytes: std::borrow::Cow::Borrowed(image.as_raw()),
    })?;
    Ok(())
}

pub fn capture(mode: CaptureMode, allow_window_region: bool) -> Result<Option<Capture>> {
    unsafe {
        // This runs before any HWND is created. winit can also set this for --edit.
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let desktop = desktop_rect();
    let mut bounds = desktop;
    if mode == CaptureMode::Window {
        let mut point = POINT::default();
        let hwnd = unsafe {
            ensure!(GetCursorPos(&mut point) != 0, "Cannot locate the pointer");
            let hwnd = GetAncestor(WindowFromPoint(point), GA_ROOT);
            ensure!(
                !hwnd.is_null() && GetWindowRect(hwnd, &mut bounds) != 0,
                "No window under the pointer"
            );
            hwnd
        };
        match snapshot(bounds, Some(hwnd)) {
            Ok(frame) => return Ok(Some(frame.finish(false))),
            Err(error) if !allow_window_region => return Err(error.context(
                "Cannot isolate this window. Review it in the editor or use --allow-window-region",
            )),
            Err(_) => {
                bounds.left = bounds.left.max(desktop.left);
                bounds.top = bounds.top.max(desktop.top);
                bounds.right = bounds.right.min(desktop.right);
                bounds.bottom = bounds.bottom.min(desktop.bottom);
            }
        }
    }

    let mut frame = snapshot(bounds, None)?;
    if mode == CaptureMode::Region {
        let Some(rect) = selector::select(bounds, &frame)? else {
            return Ok(None);
        };
        frame.0 = image::imageops::crop_imm(
            &frame.0,
            rect.left as u32,
            rect.top as u32,
            (rect.right - rect.left) as u32,
            (rect.bottom - rect.top) as u32,
        )
        .to_image();
    }
    Ok(Some(frame.finish(mode == CaptureMode::Window)))
}

fn desktop_rect() -> RECT {
    unsafe {
        let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        RECT {
            left,
            top,
            right: left + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            bottom: top + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

// Keep GDI's native byte order until after the picker has finished painting.
struct BgraFrame(RgbaImage);

impl BgraFrame {
    fn finish(mut self, window_region: bool) -> Capture {
        for pixel in self.0.pixels_mut() {
            pixel.0.swap(0, 2);
            pixel[3] = 255;
        }
        Capture {
            image: self.0,
            window_region,
        }
    }
}

fn bitmap_info(width: i32, height: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // top down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn snapshot(bounds: RECT, window: Option<HWND>) -> Result<BgraFrame> {
    let w = bounds.right.saturating_sub(bounds.left);
    let h = bounds.bottom.saturating_sub(bounds.top);
    ensure!(
        w > 0 && h > 0 && i64::from(w) * i64::from(h) <= i64::from(i32::MAX) / 4,
        "Invalid capture dimensions {w} × {h}"
    );
    let mut pixels = RgbaImage::new(w as u32, h as u32);
    // SAFETY: all handles are local to this thread. Restore the old bitmap before
    // reading the DDB, and release every acquired resource even on a failed blit.
    unsafe {
        let screen = GetDC(null_mut());
        ensure!(!screen.is_null(), "Cannot access the Windows desktop");
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let result = (|| -> Result<()> {
            ensure!(
                !dc.is_null() && !bitmap.is_null(),
                "Cannot allocate capture bitmap"
            );
            let old = SelectObject(dc, bitmap);
            ensure!(!old.is_null(), "Cannot select capture bitmap");
            let ok = match window {
                Some(hwnd) => PrintWindow(hwnd, dc, PW_RENDERFULLCONTENT),
                None => BitBlt(
                    dc,
                    0,
                    0,
                    w,
                    h,
                    screen,
                    bounds.left,
                    bounds.top,
                    SRCCOPY | CAPTUREBLT,
                ),
            };
            SelectObject(dc, old);
            ensure!(ok != 0, "Windows could not capture this image");
            let lines = GetDIBits(
                dc,
                bitmap,
                0,
                h as u32,
                pixels.as_mut_ptr().cast(),
                &mut bitmap_info(w, h),
                DIB_RGB_COLORS,
            );
            if lines != h {
                return Err(io::Error::last_os_error()).context("Reading Windows capture bitmap");
            }
            Ok(())
        })();
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        if !dc.is_null() {
            DeleteDC(dc);
        }
        ReleaseDC(null_mut(), screen);
        result?;
    }
    Ok(BgraFrame(pixels))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gdi_pixels_are_opaque_and_color_correct() {
        let pixels = RgbaImage::from_raw(2, 1, vec![30, 20, 10, 0, 1, 2, 3, 7]).unwrap();
        let capture = BgraFrame(pixels).finish(true);
        assert_eq!(capture.image.as_raw(), &[10, 20, 30, 255, 3, 2, 1, 255]);
        assert!(capture.window_region);
    }
}
