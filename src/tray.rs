//! Keep one notification icon for the lifetime of the main window.
use gpui_kit::{App, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    w,
};

const TRAY_EVENT: u32 = WM_APP + 41;
const ICON_ID: u32 = 1;
const RESTORE: i32 = 1;
const EXIT: i32 = 2;

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    }
}

fn window_handle(window: &Window) -> Option<HWND> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return None;
    };
    Some(handle.hwnd.get() as HWND)
}

pub fn install(window: &Window, cx: &App) {
    let Some(hwnd) = window_handle(window) else {
        return;
    };
    // GPUI can quit without first destroying its native window.
    cx.on_app_quit(move |_| {
        remove(hwnd);
        std::future::ready(())
    })
    .detach();
    ensure_icon(hwnd);
}

pub fn hide(window: &Window) -> bool {
    // Recheck before hiding, in case Explorer is restarting.
    window_handle(window)
        .is_some_and(|hwnd| ensure_icon(hwnd) && unsafe { ShowWindowAsync(hwnd, SW_HIDE) != 0 })
}

fn ensure_icon(hwnd: HWND) -> bool {
    let mut data = icon_data(hwnd);
    // GPUI owns the shared icon loaded from the executable at startup.
    data.hIcon = unsafe { GetClassLongPtrW(hwnd, GCLP_HICON) as HICON };
    if data.hIcon.is_null() {
        return false;
    }
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = TRAY_EVENT;
    for (slot, ch) in data
        .szTip
        .iter_mut()
        .zip("Dusklink · 点击打开，右键退出".encode_utf16())
    {
        *slot = ch;
    }
    // GPUI calls this on the window thread. The subclass stores only a message
    // number, never a pointer into the GPUI view or its borrowed window.
    unsafe {
        let created = RegisterWindowMessageW(w!("TaskbarCreated"));
        if created == 0 || SetWindowSubclass(hwnd, Some(tray_proc), 1, created as usize) == 0 {
            return false;
        }
        Shell_NotifyIconW(NIM_MODIFY, &data) != 0 || Shell_NotifyIconW(NIM_ADD, &data) != 0
    }
}

fn remove(hwnd: HWND) {
    unsafe {
        if RemoveWindowSubclass(hwnd, Some(tray_proc), 1) != 0 {
            Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
        }
    }
}

fn menu(hwnd: HWND) -> i32 {
    unsafe {
        let mut pos = POINT::default();
        if GetCursorPos(&mut pos) == 0 {
            return 0;
        }
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        AppendMenuW(menu, MF_STRING, RESTORE as usize, w!("打开 Dusklink"));
        AppendMenuW(menu, MF_STRING, EXIT as usize, w!("退出 Dusklink"));
        SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            pos.x,
            pos.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        choice
    }
}

unsafe extern "system" fn tray_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    taskbar_created: usize,
) -> LRESULT {
    unsafe {
        if msg == WM_CLOSE && IsWindowVisible(hwnd) == 0 {
            return 0;
        }
        if msg == WM_NCDESTROY {
            remove(hwnd);
        }
        let command = if msg == TRAY_EVENT && wp == ICON_ID as usize {
            match lp as u32 {
                WM_LBUTTONUP => RESTORE,
                WM_RBUTTONUP => menu(hwnd),
                _ => 0,
            }
        } else if msg == taskbar_created as u32 {
            // Restore the icon in place. Only expose a hidden window if that fails.
            if ensure_icon(hwnd) || IsWindowVisible(hwnd) != 0 {
                return 0;
            }
            RESTORE
        } else {
            return DefSubclassProc(hwnd, msg, wp, lp);
        };
        match command {
            RESTORE => {
                ShowWindow(
                    hwnd,
                    if IsIconic(hwnd) != 0 {
                        SW_RESTORE
                    } else {
                        SW_SHOW
                    },
                );
                SetForegroundWindow(hwnd);
            }
            EXIT => {
                remove(hwnd);
                // Same UI-thread quit path as GPUI's Windows platform, bypassing ×.
                PostQuitMessage(0);
            }
            _ => {}
        }
        0
    }
}
