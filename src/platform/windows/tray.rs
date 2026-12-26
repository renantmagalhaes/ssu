//! Per-session listener. No OS hotkey preferences are changed, even on a crash.
use anyhow::{Context, Result, ensure};
use std::{
    cell::Cell,
    os::windows::io::{FromRawHandle, OwnedHandle},
    process::Command,
    ptr::null_mut,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const TRAY: u32 = WM_APP + 1;
const CAPTURE: u32 = WM_APP + 2;
const QUIT: usize = 4;
const CLASS: *const u16 = w!("SSU.PrintScreen.Listener");

thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(null_mut()) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static HELD: Cell<bool> = const { Cell::new(false) };
}

#[derive(Debug, PartialEq)]
enum Action {
    Pass,
    Capture,
    Suppress,
}

fn action(held: bool, down: bool, modified: bool) -> Action {
    if held {
        Action::Suppress
    } else if down && !modified {
        Action::Capture
    } else {
        Action::Pass
    }
}

// Windows invokes this on the thread that installed the hook. Never perform
// capture or process creation inside it. All other keys pass straight through.
unsafe extern "system" fn print_screen(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32
            && (*(lp as *const KBDLLHOOKSTRUCT)).vkCode == VK_SNAPSHOT as u32
        {
            let down = matches!(wp as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let modified = [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
                .iter()
                .any(|key| GetAsyncKeyState(*key as i32) < 0);
            match action(HELD.get(), down, modified) {
                Action::Capture if PostMessageW(WINDOW.get(), CAPTURE, 1, 0) != 0 => {
                    HELD.set(true);
                    return 1;
                }
                Action::Suppress => {
                    HELD.set(down);
                    return 1;
                }
                _ => {}
            }
        }
        CallNextHookEx(null_mut(), code, wp, lp)
    }
}

fn menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        AppendMenuW(menu, MF_STRING, 1, w!("Select region\tPrint Screen"));
        AppendMenuW(menu, MF_STRING, 2, w!("Capture full screen"));
        AppendMenuW(menu, MF_STRING, 3, w!("Capture window in 3 seconds"));
        AppendMenuW(menu, MF_SEPARATOR, 0, null_mut());
        AppendMenuW(menu, MF_STRING, QUIT, w!("Quit SSU"));
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor);
        SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            cursor.x,
            cursor.y,
            0,
            hwnd,
            null_mut(),
        );
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        if id > 0 {
            PostMessageW(hwnd, CAPTURE, id as usize, 0);
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_CLOSE => {
                EndMenu();
                PostQuitMessage(0);
            }
            TRAY if lp as u32 == WM_LBUTTONUP => {
                PostMessageW(hwnd, CAPTURE, 1, 0);
            }
            TRAY if lp as u32 == WM_RBUTTONUP => menu(hwnd),
            _ if msg != 0 && msg == TASKBAR_CREATED.get() => {
                PostMessageW(hwnd, WM_APP, 0, 0);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}

pub fn listen() -> Result<()> {
    let exe = std::env::current_exe()?;
    // The listener has a single message thread. Windows drops the hook and
    // releases the mutex if this process terminates unexpectedly.
    unsafe {
        let mutex = CreateMutexW(null_mut(), 0, w!("Local\\SSU.PrintScreen.Listener"));
        ensure!(!mutex.is_null(), "Cannot start SSU listener");
        let _mutex = OwnedHandle::from_raw_handle(mutex);
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }

        let class = WNDCLASSW {
            hInstance: GetModuleHandleW(null_mut()),
            lpszClassName: CLASS,
            lpfnWndProc: Some(procedure),
            ..Default::default()
        };
        ensure!(RegisterClassW(&class) != 0, "Cannot register SSU listener");
        let hwnd = CreateWindowExW(
            0,
            CLASS,
            w!("SSU"),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            class.hInstance,
            null_mut(),
        );
        ensure!(!hwnd.is_null(), "Cannot create SSU listener");
        WINDOW.set(hwnd);
        let mut icon = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: LoadIconW(class.hInstance, 101 as *const u16),
            ..Default::default()
        };
        if icon.hIcon.is_null() {
            icon.hIcon = LoadIconW(null_mut(), IDI_APPLICATION);
        }
        for (dst, src) in icon
            .szTip
            .iter_mut()
            .zip("SSU · Print Screen to capture".encode_utf16())
        {
            *dst = src;
        }
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        Shell_NotifyIconW(NIM_ADD, &icon);
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(print_screen), class.hInstance, 0);
        if hook.is_null() {
            Shell_NotifyIconW(NIM_DELETE, &icon);
            anyhow::bail!("Cannot enable Print Screen");
        }
        let mut msg = MSG::default();
        let result = loop {
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                -1 => break Err(std::io::Error::last_os_error()).context("SSU listener"),
                0 => break Ok(()),
                _ => {}
            }
            if msg.message == CAPTURE {
                let mut cmd = Command::new(&exe);
                match msg.wParam {
                    1 => {
                        if !FindWindowW(w!("SSU.Region"), null_mut()).is_null() {
                            continue;
                        }
                    }
                    2 => {
                        cmd.arg("--fullscreen");
                    }
                    3 => {
                        cmd.args(["--window", "--delay", "3"]);
                    }
                    QUIT => break Ok(()),
                    _ => continue,
                }
                if let Err(e) = cmd.spawn() {
                    break Err(e).context("Starting SSU capture");
                }
            } else if msg.message == WM_APP {
                Shell_NotifyIconW(NIM_ADD, &icon);
            } else {
                DispatchMessageW(&msg);
            }
        };
        UnhookWindowsHookEx(hook);
        Shell_NotifyIconW(NIM_DELETE, &icon);
        DestroyWindow(hwnd);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_fresh_unmodified_press_triggers_capture() {
        assert_eq!(action(false, true, false), Action::Capture);
        assert_eq!(action(false, true, true), Action::Pass);
        assert_eq!(action(false, false, false), Action::Pass);
        assert_eq!(action(true, true, false), Action::Suppress);
        assert_eq!(action(true, false, true), Action::Suppress);
    }
}
