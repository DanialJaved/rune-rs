use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::ScreenToClient,
    UI::{
        Controls::Dialogs::*,
        HiDpi::*,
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

pub const MENU_END: f32 = 268.;
pub const HEIGHT: f32 = 34.;
pub const BUTTON: f32 = 46.;

pub fn attach(window: &impl HasWindowHandle) -> Option<HWND> {
    let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    let hwnd = handle.hwnd.get() as HWND;
    // The subclass is installed on the UI thread and owns no application pointers.
    unsafe {
        if SetWindowSubclass(hwnd, Some(frame), 17, 0) == 0 {
            return None;
        }
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    Some(hwnd)
}

unsafe extern "system" fn frame(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    // Windows supplies NCCALCSIZE_PARAMS for nonzero wParam and signed
    // screen coordinates for hit testing, including on secondary displays.
    unsafe {
        if msg == WM_NCCALCSIZE && w != 0 {
            let params = l as *mut NCCALCSIZE_PARAMS;
            let top = (*params).rgrc[0].top;
            let result = DefSubclassProc(hwnd, msg, w, l);
            let dpi = GetDpiForWindow(hwnd);
            let border = GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi)
                + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
            (*params).rgrc[0].top = top + if IsZoomed(hwnd) != 0 { border } else { 0 };
            return result;
        }
        if msg == WM_NCHITTEST {
            let default = DefSubclassProc(hwnd, msg, w, l);
            if default != HTCLIENT as isize {
                return default;
            }
            let mut pt = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            let mut bounds = RECT::default();
            ScreenToClient(hwnd, &mut pt);
            GetClientRect(hwnd, &mut bounds);
            let scale = GetDpiForWindow(hwnd) as f32 / 96.;
            let y = pt.y as f32 / scale;
            let right = (bounds.right - pt.x) as f32 / scale;
            if y < 4. && IsZoomed(hwnd) == 0 {
                return HTTOP as isize;
            }
            if y < HEIGHT {
                if right > BUTTON && right <= BUTTON * 2. {
                    return HTMAXBUTTON as isize;
                }
                if right > BUTTON * 3. && pt.x as f32 > MENU_END * scale {
                    return HTCAPTION as isize;
                }
            }
            return default;
        }
        if w == HTMAXBUTTON as usize {
            match msg {
                WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => return 0,
                WM_NCLBUTTONUP => {
                    let action = if IsZoomed(hwnd) != 0 {
                        SC_RESTORE
                    } else {
                        SC_MAXIMIZE
                    };
                    PostMessageW(hwnd, WM_SYSCOMMAND, action as usize, 0);
                    return 0;
                }
                _ => {}
            }
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

pub fn choose(owner: Option<HWND>) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32768];
    let filter: Vec<u16> = "PDF documents\0*.pdf\0\0".encode_utf16().collect();
    let mut options = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner.unwrap_or_default(),
        lpstrFilter: filter.as_ptr(),
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    // Buffer and filter remain live throughout the modal call.
    if unsafe { GetOpenFileNameW(&mut options) } == 0 {
        return None;
    }
    Some(OsString::from_wide(&buf[..buf.iter().position(|v| *v == 0)?]).into())
}
