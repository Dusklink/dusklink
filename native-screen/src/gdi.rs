use super::{Source, Target};
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT},
    Graphics::{Dwm::*, Gdi::*},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

fn monitor_info(id: usize) -> Option<MONITORINFO> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // Handles come from EnumDisplayMonitors and may since have disappeared.
    (unsafe { GetMonitorInfoW(id as HMONITOR, &mut info) } != 0).then_some(info)
}

fn window_pid(hwnd: HWND) -> Option<u32> {
    let mut pid = 0;
    unsafe {
        if IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || GetWindowThreadProcessId(hwnd, &mut pid) == 0
        {
            return None;
        }
    }
    Some(pid)
}

pub(super) fn valid(source: Source) -> bool {
    match source {
        Source::Window { id, pid } => id != 0 && window_pid(id as HWND) == Some(pid),
        Source::Display(id) => id != 0 && monitor_info(id).is_some(),
        #[cfg(test)]
        Source::Pattern => true,
    }
}

// WGC may stop producing frames for an unchanged window. Request an
// asynchronous repaint without activating it or waiting on its UI thread.
pub(super) fn request_frame(id: usize) {
    if id != 0 {
        unsafe {
            let pixel = RECT {
                left: 0,
                top: 0,
                right: 1,
                bottom: 1,
            };
            InvalidateRect(id as HWND, &pixel, 1);
        }
    }
}

pub(super) fn primary() -> Source {
    Source::Display(
        unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) } as usize,
    )
}

pub(super) fn targets() -> Result<Vec<Target>, String> {
    // Both enumerators call back synchronously. The context only borrows the
    // vector for the duration of that callback and is never retained.
    unsafe extern "system" fn monitor(handle: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
        if let Some(info) = monitor_info(handle as usize) {
            let targets = unsafe { &mut *(data as *mut Vec<Target>) };
            let r = info.rcMonitor;
            let label = if info.dwFlags & MONITORINFOF_PRIMARY != 0 {
                "主屏幕"
            } else {
                "显示器"
            };
            targets.push(Target {
                source: Source::Display(handle as usize),
                label: format!(
                    "{label} {}  ·  {} × {}",
                    targets.len() + 1,
                    r.right - r.left,
                    r.bottom - r.top
                ),
            });
        }
        1
    }
    unsafe extern "system" fn window(hwnd: HWND, data: LPARAM) -> i32 {
        let Some(pid) = window_pid(hwnd) else {
            return 1;
        };
        if pid == std::process::id() {
            return 1;
        }
        let mut title = [0u16; 512];
        let mut cloaked = 0u32;
        let len = unsafe {
            DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
            GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32)
        };
        if len > 0 && cloaked == 0 {
            let targets = unsafe { &mut *(data as *mut Vec<Target>) };
            targets.push(Target {
                source: Source::Window {
                    id: hwnd as usize,
                    pid,
                },
                label: String::from_utf16_lossy(&title[..len as usize]),
            });
        }
        1
    }
    let mut targets = Vec::<Target>::new();
    unsafe {
        let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let data = (&raw mut targets) as LPARAM;
        EnumDisplayMonitors(null_mut(), std::ptr::null(), Some(monitor), data);
        EnumWindows(Some(window), data);
        if !old.is_null() {
            SetThreadDpiAwarenessContext(old);
        }
    }
    Ok(targets)
}
