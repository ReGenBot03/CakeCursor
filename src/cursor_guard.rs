use std::ptr::null_mut;

use windows_sys::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, GetCursorInfo, IDC_APPSTARTING, IDC_WAIT, LoadCursorW,
};

/// Checks whether the current global Windows cursor handle is `IDC_WAIT` or `IDC_APPSTARTING`.
/// Pure read-only query; never alters system cursors or opens external processes.
pub fn is_system_busy_cursor() -> bool {
    // SAFETY: `CURSORINFO` has `cbSize` initialized; `LoadCursorW` returns shared system cursor handles.
    unsafe {
        let mut ci: CURSORINFO = std::mem::zeroed();
        ci.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
        if GetCursorInfo(&mut ci) == 0 || (ci.flags & CURSOR_SHOWING) == 0 {
            return false;
        }
        let h_wait = LoadCursorW(null_mut(), IDC_WAIT);
        let h_app = LoadCursorW(null_mut(), IDC_APPSTARTING);
        (!h_wait.is_null() && ci.hCursor == h_wait) || (!h_app.is_null() && ci.hCursor == h_app)
    }
}
