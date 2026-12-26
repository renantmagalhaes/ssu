use super::{BgraFrame, bitmap_info};
use anyhow::{Result, ensure};
use std::ptr::null_mut;
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

fn selection(start: POINT, end: POINT, w: i32, h: i32) -> Option<RECT> {
    let area = RECT {
        left: start.x.min(end.x).clamp(0, w),
        top: start.y.min(end.y).clamp(0, h),
        right: start.x.max(end.x).clamp(0, w),
        bottom: start.y.max(end.y).clamp(0, h),
    };
    (area.right > area.left && area.bottom > area.top).then_some(area)
}

// WM_CLOSE and focus changes can be sent synchronously, outside GetMessage.
// Wake our own loop without posting WM_QUIT into the subsequent editor loop.
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_CLOSE | WM_KILLFOCUS | WM_DISPLAYCHANGE => {
                PostMessageW(hwnd, WM_CANCELMODE, 0, 0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

pub(super) fn select(bounds: RECT, frame: &BgraFrame) -> Result<Option<RECT>> {
    let w = bounds.right - bounds.left;
    let h = bounds.bottom - bounds.top;
    let mut dim = frame.0.clone();
    for byte in dim.as_mut() {
        *byte = (*byte as u16 * 3 / 5) as u8;
    }

    // Only this thread owns the overlay and both fixed-size image buffers.
    unsafe {
        let class = WNDCLASSW {
            hInstance: GetModuleHandleW(null_mut()),
            lpszClassName: w!("SSU.Region"),
            lpfnWndProc: Some(procedure),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        ensure!(
            RegisterClassW(&class) != 0,
            "Cannot register region selector"
        );
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.lpszClassName,
            w!("SSU · Select a region"),
            WS_POPUP,
            bounds.left,
            bounds.top,
            w,
            h,
            null_mut(),
            null_mut(),
            class.hInstance,
            null_mut(),
        );
        ensure!(!hwnd.is_null(), "Cannot open region selector");
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetCapture(hwnd);
        // Mouse capture can prevent WM_SETCURSOR from replacing the launch cursor.
        SetCursor(class.hCursor);
        InvalidateRect(hwnd, null_mut(), 0);

        let mut start = None;
        let mut area = None;
        let mut msg = MSG::default();
        let result = loop {
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                -1 => break Err(std::io::Error::last_os_error().into()),
                0 => break Ok(None),
                _ => {}
            }
            match msg.message {
                WM_CANCELMODE | WM_RBUTTONDOWN => break Ok(None),
                WM_KEYDOWN if msg.wParam == VK_ESCAPE as usize => break Ok(None),
                WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP => {
                    // Mouse lParam holds signed client coordinates. Very wide
                    // desktops can exceed the 16-bit range of these fields.
                    let p = if w > i16::MAX as i32 || h > i16::MAX as i32 {
                        POINT {
                            x: msg.pt.x - bounds.left,
                            y: msg.pt.y - bounds.top,
                        }
                    } else {
                        POINT {
                            x: msg.lParam as i16 as i32,
                            y: (msg.lParam >> 16) as i16 as i32,
                        }
                    };
                    if msg.message == WM_LBUTTONDOWN {
                        start = Some(p);
                    }
                    if let Some(anchor) = start {
                        area = selection(anchor, p, w, h);
                        if msg.message == WM_LBUTTONUP {
                            if area.is_some() {
                                break Ok(area);
                            }
                            start = None;
                        }
                        InvalidateRect(hwnd, null_mut(), 0);
                    }
                }
                WM_PAINT if msg.hwnd == hwnd => {
                    let mut paint = PAINTSTRUCT::default();
                    let dc = BeginPaint(hwnd, &mut paint);
                    let draw = |pixels: &[u8]| {
                        StretchDIBits(
                            dc,
                            0,
                            0,
                            w,
                            h,
                            0,
                            0,
                            w,
                            h,
                            pixels.as_ptr().cast(),
                            &bitmap_info(w, h),
                            DIB_RGB_COLORS,
                            SRCCOPY,
                        );
                    };
                    if let Some(rect) = area {
                        let saved = SaveDC(dc);
                        ExcludeClipRect(dc, rect.left, rect.top, rect.right, rect.bottom);
                        draw(&dim);
                        RestoreDC(dc, saved);
                        IntersectClipRect(dc, rect.left, rect.top, rect.right, rect.bottom);
                        draw(&frame.0);
                        FrameRect(dc, &rect, GetStockObject(WHITE_BRUSH));
                    } else {
                        draw(&dim);
                    }
                    EndPaint(hwnd, &paint);
                }
                _ => {
                    DispatchMessageW(&msg);
                }
            }
        };
        ReleaseCapture();
        DestroyWindow(hwnd);
        UnregisterClassW(class.lpszClassName, class.hInstance);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_is_bidirectional_and_clamped_to_the_frame() {
        let a = POINT { x: 188, y: 17 };
        let b = POINT { x: -50, y: 400 };
        for (start, end) in [(a, b), (b, a)] {
            let r = selection(start, end, 300, 240).unwrap();
            assert_eq!((r.left, r.top, r.right, r.bottom), (0, 17, 188, 240));
        }
        assert!(selection(a, a, 300, 240).is_none());
    }
}
