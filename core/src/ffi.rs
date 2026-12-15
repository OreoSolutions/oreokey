//! Bề mặt C ABI cho lớp vỏ Swift. Mọi chuỗi trả về phải giải phóng
//! bằng `ok_str_free`.

use std::ffi::{c_char, CStr, CString};

use crate::config;
use crate::engine::encoding::{self, Encoding};
use crate::platform::{ax, event_tap, persistence, with_runtime, StatusCallback};

fn to_c_string(s: String) -> *mut c_char {
    CString::new(s)
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

unsafe fn from_c_str<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        return None;
    }
    CStr::from_ptr(p).to_str().ok()
}

/// Khởi động event tap. false = chưa có quyền Accessibility.
#[no_mangle]
pub extern "C" fn ok_start() -> bool {
    // Chạm runtime trước để nạp settings từ đĩa.
    with_runtime(|_| {});
    event_tap::start()
}

#[no_mangle]
pub extern "C" fn ok_stop() {
    event_tap::stop();
    persistence::flush();
}

#[no_mangle]
pub extern "C" fn ok_is_running() -> bool {
    event_tap::is_running()
}

#[no_mangle]
pub extern "C" fn ok_ax_trusted() -> bool {
    ax::is_trusted()
}

/// Trạng thái tiếng Việt thực tế của app đang focus.
#[no_mangle]
pub extern "C" fn ok_get_enabled() -> bool {
    with_runtime(|rt| rt.effective_enabled())
}

#[no_mangle]
pub extern "C" fn ok_set_enabled(on: bool) {
    if with_runtime(|rt| rt.set_enabled(on)) {
        persistence::schedule();
    }
}

#[no_mangle]
pub extern "C" fn ok_take_latin_request() -> bool {
    with_runtime(|rt| std::mem::take(&mut rt.latin_requested) && rt.effective_enabled())
}

#[no_mangle]
pub extern "C" fn ok_set_save_error_callback(cb: Option<persistence::ErrorCallback>) {
    if let Some(cb) = cb {
        let _ = persistence::ON_ERROR.set(cb);
        with_runtime(|_| {});
        if config::save_blocked() {
            cb();
        }
    }
}

/// Treo/gỡ treo tiếng Việt khi input source hệ thống đổi sang/khỏi một
/// input method khác (Nhật/Hàn/Trung…).
#[no_mangle]
pub extern "C" fn ok_set_suspended(on: bool) {
    with_runtime(|rt| rt.set_suspended(on));
}

#[no_mangle]
pub extern "C" fn ok_menu_json_get() -> *mut c_char {
    let (method, hotkey) =
        with_runtime(|rt| (rt.settings.method.clone(), rt.settings.hotkey.clone()));
    to_c_string(serde_json::json!({"method": method,"hotkey": hotkey}).to_string())
}

/// JSON toàn bộ settings (Swift render UI từ đây).
#[no_mangle]
pub extern "C" fn ok_settings_json_get() -> *mut c_char {
    let json = serde_json::to_string(&crate::platform::current_settings()).unwrap_or_default();
    to_c_string(json)
}

/// Nhận JSON settings từ Swift: áp vào runtime + ghi đĩa.
///
/// # Safety
/// `json` must be NULL or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn ok_settings_json_set(json: *const c_char) -> bool {
    save_json(json, false)
}

/// Save options while retaining the writer's latest macro list.
///
/// # Safety
/// `json` must be NULL or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn ok_options_json_set(json: *const c_char) -> bool {
    save_json(json, true)
}

unsafe fn save_json(json: *const c_char, keep_macros: bool) -> bool {
    let Some(json) = from_c_str(json) else {
        return false;
    };
    let Ok(settings) = serde_json::from_str::<config::Settings>(json) else {
        return false;
    };
    persistence::apply(settings, keep_macros)
}

/// Đăng ký callback cập nhật icon menu bar khi trạng thái VN/EN đổi.
#[no_mangle]
pub extern "C" fn ok_set_status_callback(cb: StatusCallback) {
    with_runtime(|rt| {
        rt.status_cb = cb; // None (NULL from C) unregisters
        rt.notify_status();
    });
}

/// Swift báo app đang focus đổi (NSWorkspace notification).
///
/// # Safety
/// `bundle_id` must be NULL or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn ok_notify_frontmost_app(bundle_id: *const c_char) {
    let bundle = from_c_str(bundle_id).unwrap_or("").to_string();
    with_runtime(|rt| rt.app_changed(bundle));
}

/// Chuyển mã văn bản. from/to: 0 = Unicode, 1 = VNI-Windows, 2 = TCVN3.
///
/// # Safety
/// `text` must be NULL or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn ok_convert(text: *const c_char, from: i32, to: i32) -> *mut c_char {
    let Some(text) = from_c_str(text) else {
        return std::ptr::null_mut();
    };
    let enc = |v: i32| match v {
        1 => Encoding::VniWindows,
        2 => Encoding::Tcvn3,
        _ => Encoding::Unicode,
    };
    to_c_string(encoding::convert(text, enc(from), enc(to)))
}

/// Free a string returned by this library.
///
/// # Safety
/// `p` must be NULL or a pointer previously returned by this library and not yet freed.
#[no_mangle]
pub unsafe extern "C" fn ok_str_free(p: *mut c_char) {
    if !p.is_null() {
        drop(CString::from_raw(p));
    }
}
