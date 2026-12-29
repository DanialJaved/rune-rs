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

pub fn open_web(url: &str) -> bool {
    let wide: Vec<_> = url.encode_utf16().chain([0]).collect();
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            windows_sys::core::w!("open"),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        ) as isize
            > 32
    }
}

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
        // Borderless full screen has no caption or resize strip.
        if (msg == WM_NCHITTEST || msg == WM_NCCALCSIZE)
            && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION == 0
        {
            return DefSubclassProc(hwnd, msg, w, l);
        }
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
    choose_file(owner, "PDF documents\0*.pdf\0\0")
}
pub fn choose_picture(owner: Option<HWND>) -> Option<PathBuf> {
    choose_file(owner, "PNG pictures\0*.png\0\0")
}
fn choose_file(owner: Option<HWND>, filter: &str) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32768];
    let filter: Vec<u16> = filter.encode_utf16().collect();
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

pub fn save_as(owner: Option<HWND>, source: &std::path::Path) -> Option<PathBuf> {
    let suggested = format!("{} - annotated.pdf", source.file_stem()?.to_string_lossy());
    destination(
        owner,
        suggested,
        "PDF documents\0*.pdf\0\0",
        "pdf",
        "Save a new PDF copy (unused filename required)",
    )
}

pub fn extract_as(owner: Option<HWND>, source: &std::path::Path, pages: &[i32]) -> Option<PathBuf> {
    let label = if pages.len() == 1 {
        format!("page {}", pages[0] + 1)
    } else {
        format!("{} selected pages", pages.len())
    };
    destination(
        owner,
        format!("{} - {label}.pdf", source.file_stem()?.to_string_lossy()),
        "PDF documents\0*.pdf\0\0",
        "pdf",
        &format!("Extract {label} to a new PDF"),
    )
}

pub fn export_as(owner: Option<HWND>, source: &std::path::Path, page: i32) -> Option<PathBuf> {
    let suggested = format!(
        "{} - page {}.png",
        source.file_stem()?.to_string_lossy(),
        page + 1
    );
    destination(
        owner,
        suggested,
        "PNG images\0*.png\0\0",
        "png",
        "Export page as PNG (unused filename required)",
    )
}

fn destination(
    owner: Option<HWND>,
    suggested: String,
    filter: &str,
    extension: &str,
    title: &str,
) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32768];
    for (to, ch) in buf.iter_mut().take(32767).zip(suggested.encode_utf16()) {
        *to = ch
    }
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let ext: Vec<u16> = extension.encode_utf16().chain([0]).collect();
    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    let mut options = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner.unwrap_or_default(),
        lpstrFilter: filter.as_ptr(),
        lpstrTitle: title.as_ptr(),
        lpstrDefExt: ext.as_ptr(),
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        Flags: OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_NOREADONLYRETURN,
        ..Default::default()
    };
    if unsafe { GetSaveFileNameW(&mut options) } == 0 {
        return None;
    }
    Some(OsString::from_wide(&buf[..buf.iter().position(|v| *v == 0)?]).into())
}
