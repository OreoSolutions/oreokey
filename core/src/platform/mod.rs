//! Tầng platform macOS: trạng thái runtime dùng chung giữa event tap,
//! FFI và thông báo từ Swift.

pub mod ax;
pub mod event_tap;
pub mod ghost;
pub mod inject;
pub(crate) mod persistence;
pub mod profiles;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::config::{self, Settings};
use crate::engine::Engine;

/// Callback Swift đăng ký để cập nhật icon menu bar khi trạng thái
/// VN/EN đổi (do hotkey hoặc đổi app).
pub type StatusCallback = Option<extern "C" fn(bool)>;

pub struct Runtime {
    /// Immutable options snapshot. Use snapshot() for the live switch.
    pub settings: Arc<Settings>,
    pub engine: Engine,
    /// Công tắc tiếng Việt toàn cục.
    pub enabled: bool,
    /// Override trạng thái theo bundle ID (hotkey bấm trong app cụ thể
    /// khi bật "nhớ theo app", hoặc bật tạm trong app bị loại trừ).
    pub per_app_enabled: HashMap<String, bool>,
    /// Treo tạm vì hệ thống đang ở input method khác (Nhật/Hàn/Trung…):
    /// tiếng Việt coi như tắt nhưng trạng thái người dùng không đổi.
    pub suspended: bool,
    pub latin_requested: bool,
    pub current_bundle: String,
    pub generation: u64,
    pub profiles: profiles::Profiles,
    /// Bundle ID → lúc AX bị coi là không dùng được. Hết hạn sau
    /// [`inject::AX_RETRY`] để một lỗi AX thoáng qua không tắt AX cả phiên.
    pub ax_failed: HashMap<String, std::time::Instant>,
    /// Bundle ID → when an AX read timed out (app busy or hung). While
    /// fresh the tap makes no AX calls at all for it, not even reads.
    pub ax_hung: HashMap<String, std::time::Instant>,
    pub status_cb: StatusCallback,
    /// Lọc phím bóng ma (bản sao keydown do WindowServer giao lại khi
    /// callback chậm vì Replace). Xem [`ghost`].
    pub ghost: ghost::GhostGuard,
}

pub static RUNTIME: Mutex<Option<Runtime>> = Mutex::new(None);

impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}

impl Runtime {
    pub fn new() -> Runtime {
        Self::from_settings(config::load())
    }

    fn from_settings(settings: Settings) -> Runtime {
        let engine = Engine::new(settings.engine_config());
        let mut rt = Runtime {
            enabled: settings.enabled,
            engine,
            settings: Arc::new(settings),
            per_app_enabled: HashMap::new(),
            suspended: false,
            latin_requested: false,
            generation: 0,
            current_bundle: String::new(),
            profiles: profiles::Profiles::load_default(),
            ax_failed: HashMap::new(),
            ax_hung: HashMap::new(),
            status_cb: None,
            ghost: ghost::GhostGuard::new(ghost::window_ticks()),
        };
        rt.engine.set_macros(rt.settings.macro_table());
        rt
    }

    pub fn snapshot(&self) -> (Arc<Settings>, bool) {
        (Arc::clone(&self.settings), self.enabled)
    }

    /// Apply a settings snapshot from Swift. `enabled` is runtime-owned
    /// (hotkey, menu and per-app toggles change it behind the snapshot's
    /// back), so a possibly stale snapshot must not flip it: the live value
    /// wins. `method` is applied as sent — the menu and the Settings picker
    /// both change it only through this setter.
    pub fn apply_settings(&mut self, settings: Settings) {
        let table = (self.settings.macros != settings.macros).then(|| settings.macro_table());
        self.install(settings, table);
    }

    fn install(
        &mut self,
        mut settings: Settings,
        table: Option<crate::engine::macros::MacroTable>,
    ) {
        settings.enabled = self.enabled;
        // Overrides belong to one policy. An exclusion must not inherit
        // the normal remembered switch, and vice versa.
        self.per_app_enabled.retain(|bundle, _| {
            let excluded = settings.excluded_apps.contains(bundle);
            excluded == self.settings.excluded_apps.contains(bundle)
                && (excluded || settings.remember_per_app)
        });
        let cfg = settings.engine_config();
        if self.engine.config() != &cfg {
            self.engine.set_config(cfg);
        }
        if let Some(table) = table {
            self.engine.set_macros(table);
        }
        self.reset_context();
        self.settings = Arc::new(settings);
        self.notify_status();
    }

    /// Trạng thái tiếng Việt thực tế cho app đang focus.
    pub fn effective_enabled(&self) -> bool {
        if self.suspended {
            return false;
        }
        if let Some(&on) = self.per_app_enabled.get(&self.current_bundle) {
            return on;
        }
        self.enabled && !self.settings.excluded_apps.contains(&self.current_bundle)
    }

    /// Returns true if the caller should persist the global switch.
    pub fn set_enabled(&mut self, on: bool) -> bool {
        self.latin_requested = on && self.suspended;
        self.suspended = false;
        let local = self.settings.remember_per_app
            || self.settings.excluded_apps.contains(&self.current_bundle);
        if local {
            self.per_app_enabled.insert(self.current_bundle.clone(), on);
        } else {
            self.enabled = on;
        }
        self.reset_context();
        self.notify_status();
        !local
    }

    pub fn toggle(&mut self) -> bool {
        self.set_enabled(!self.effective_enabled())
    }

    pub fn reset_context(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.engine.reset();
        self.ghost.clear();
    }

    pub fn app_changed(&mut self, bundle: String) {
        if bundle != self.current_bundle {
            if self.latin_requested {
                self.latin_requested = false;
                self.suspended = true;
            }
            self.current_bundle = bundle;
            self.reset_context();
            self.notify_status();
        }
    }

    /// Input source hệ thống đổi sang/khỏi input method khác. Không ghi
    /// settings, không đụng bộ nhớ theo app: về ABC là trạng thái cũ hiện lại.
    pub fn set_suspended(&mut self, on: bool) {
        if self.suspended == on {
            return;
        }
        self.latin_requested = false;
        self.suspended = on;
        self.reset_context();
        self.notify_status();
    }

    pub fn notify_status(&self) {
        // Invoked with the runtime lock held: the callback must not call
        // back into OreoKey synchronously.
        if let Some(cb) = self.status_cb {
            cb(self.effective_enabled());
        }
    }
}

/// Clone large macro lists outside the tap mutex.
pub(crate) fn current_settings() -> Settings {
    let (options, enabled) = with_runtime(|rt| rt.snapshot());
    let mut snapshot = (*options).clone();
    snapshot.enabled = enabled;
    snapshot
}

/// Chạy closure với runtime (khởi tạo lười ở lần chạm đầu tiên).
pub fn with_runtime<R>(f: impl FnOnce(&mut Runtime) -> R) -> R {
    let mut guard = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
    let rt = guard.get_or_insert_with(Runtime::new);
    f(rt)
}

mod diagnostics;
pub use diagnostics::{debug_enabled, dlog};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_toggle_in_excluded_app_leaves_global_switch_alone() {
        let mut rt = Runtime::from_settings(Settings {
            enabled: false,
            excluded_apps: vec!["excluded".into()],
            ..Settings::default()
        });
        rt.app_changed("excluded".into());
        rt.set_enabled(true);
        assert!(rt.effective_enabled(), "on in this app");
        assert!(!rt.enabled, "global switch untouched");
        rt.app_changed("other".into());
        assert!(!rt.effective_enabled(), "still off elsewhere");
    }

    #[test]
    fn suspension_hides_vietnamese_without_touching_user_state() {
        let mut rt = Runtime::from_settings(Settings::default());
        rt.app_changed("app".into());
        rt.set_suspended(true);
        assert!(!rt.effective_enabled(), "off while another IME is selected");
        assert!(rt.enabled, "user's switch untouched");
        rt.set_suspended(false);
        assert!(
            rt.effective_enabled(),
            "back on when returning to a Latin layout"
        );
        // Hotkey lúc đang treo = "tôi muốn gõ tiếng Việt": gỡ treo và bật
        // (Swift sẽ ép input source về ABC như mọi lần bật).
        rt.set_suspended(true);
        rt.toggle();
        assert!(!rt.suspended);
        assert!(rt.effective_enabled());
    }
}

#[cfg(test)]
mod switching {
    use super::*;

    fn sample() -> Runtime {
        let mut rt = Runtime::from_settings(Settings {
            remember_per_app: true,
            ..Default::default()
        });
        rt.app_changed("A".into());
        rt
    }

    #[test]
    fn switching_apps_cancels_queued_ime_change() {
        let mut rt = sample();
        rt.set_suspended(true);
        rt.toggle();
        assert!(rt.latin_requested);
        rt.app_changed("B".into());
        assert!(!rt.latin_requested);
        assert!(!rt.effective_enabled());
        rt.set_suspended(false);
        assert!(rt.effective_enabled());
    }

    #[test]
    fn disabling_memory_removes_stale_overrides() {
        let mut rt = sample();
        rt.toggle();
        assert!(!rt.effective_enabled());
        rt.apply_settings(Settings::default());
        assert!(rt.effective_enabled());
        rt.toggle();
        assert!(!rt.effective_enabled());
        rt.toggle();
        assert!(rt.effective_enabled());
    }

    #[test]
    fn menu_and_hotkey_share_scope() {
        let mut rt = sample();
        rt.set_enabled(false);
        rt.app_changed("B".into());
        assert!(rt.effective_enabled());
        rt.app_changed("A".into());
        assert!(!rt.effective_enabled());
        rt.toggle();
        assert!(rt.effective_enabled());
        let mut s = (*rt.settings).clone();
        s.excluded_apps.push("A".into());
        rt.apply_settings(s);
        assert!(!rt.effective_enabled());
        rt.toggle();
        assert!(rt.effective_enabled());
        rt.toggle();
        rt.apply_settings(Settings::default());
        assert!(rt.effective_enabled());
    }
}
