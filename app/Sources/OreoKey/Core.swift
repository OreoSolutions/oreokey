// Wrapper Swift quanh C ABI của oreokey-core. Rust là chủ sở hữu config;
// Swift chỉ đọc/ghi qua JSON.

import Foundation
import COreoKey

struct CoreHotkey: Codable, Equatable {
    var ctrl: Bool
    var shift: Bool
    var alt: Bool
    var cmd: Bool
    var keycode: UInt16?

    // Mặc định Swift bỏ qua key khi nil → Rust (#[serde(default)]) tự điền
    // Space(49). Mã hóa null tường minh để "chỉ modifier" được giữ nguyên.
    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(ctrl, forKey: .ctrl)
        try c.encode(shift, forKey: .shift)
        try c.encode(alt, forKey: .alt)
        try c.encode(cmd, forKey: .cmd)
        try c.encode(keycode, forKey: .keycode)
    }
}

extension CoreHotkey {
    /// Tên phím theo virtual keycode ANSI của macOS (bàn phím US).
    private static let keyNames: [UInt16: String] = [
        0: "A", 1: "S", 2: "D", 3: "F", 4: "H", 5: "G", 6: "Z", 7: "X",
        8: "C", 9: "V", 11: "B", 12: "Q", 13: "W", 14: "E", 15: "R",
        16: "Y", 17: "T", 18: "1", 19: "2", 20: "3", 21: "4", 22: "6",
        23: "5", 24: "=", 25: "9", 26: "7", 27: "-", 28: "8", 29: "0",
        30: "]", 31: "O", 32: "U", 33: "[", 34: "I", 35: "P", 37: "L",
        38: "J", 39: "'", 40: "K", 41: ";", 42: "\\", 43: ",", 44: "/",
        45: "N", 46: "M", 47: ".", 50: "`",
        36: "↩", 48: "Tab", 49: "Space", 51: "⌫", 53: "⎋", 76: "⌤",
        96: "F5", 97: "F6", 98: "F7", 99: "F3", 100: "F8", 101: "F9",
        103: "F11", 109: "F10", 111: "F12", 118: "F4", 120: "F2", 122: "F1",
        115: "↖", 116: "⇞", 117: "⌦", 119: "↘", 121: "⇟",
        123: "←", 124: "→", 125: "↓", 126: "↑",
    ]

    /// Chuỗi hiển thị dạng "⌃⌥Space" — dùng chung cho menu bar và Cài đặt.
    var display: String {
        var parts = ""
        if ctrl { parts += "⌃" }
        if alt { parts += "⌥" }
        if shift { parts += "⇧" }
        if cmd { parts += "⌘" }
        if let code = keycode {
            parts += Self.keyNames[code] ?? "#\(code)"
        }
        return parts
    }
}

struct CoreMacro: Codable, Equatable, Identifiable {
    var from: String
    var to: String
    var id: String { from }
}

struct CoreSettings: Codable, Equatable {
    var method: String
    var enabled: Bool
    var spell_mode: String
    var modern_tone: Bool
    var macros_enabled: Bool
    var flexible_marks: Bool
    var censor_enabled: Bool
    var auto_capitalize: Bool
    var esc_revert: Bool
    var hotkey: CoreHotkey
    var macros: [CoreMacro]
    var excluded_apps: [String]
    var per_app_mode: [String: String]
    var remember_per_app: Bool
}

struct MenuSettings: Decodable {
    let method: String
    let hotkey: CoreHotkey
}

enum Core {
    static func menuSettings() -> MenuSettings? {
        guard let raw = ok_menu_json_get() else { return nil }
        defer { ok_str_free(raw) }
        return try? JSONDecoder().decode(MenuSettings.self, from: Data(String(cString: raw).utf8))
    }

    static func takeLatinRequest() -> Bool { ok_take_latin_request() }
    static func setSaveErrorCallback(_ cb: @escaping @convention(c) () -> Void) {
        ok_set_save_error_callback(cb)
    }

    static func start() -> Bool { ok_start() }
    static func stop() { ok_stop() }
    static func axTrusted() -> Bool { ok_ax_trusted() }
    static func vnEnabled() -> Bool { ok_get_enabled() }
    static func setVnEnabled(_ on: Bool) { ok_set_enabled(on) }
    static func setSuspended(_ on: Bool) { ok_set_suspended(on) }

    static func loadSettings() -> CoreSettings? {
        guard let raw = ok_settings_json_get() else { return nil }
        defer { ok_str_free(raw) }
        let json = String(cString: raw)
        return try? JSONDecoder().decode(CoreSettings.self, from: Data(json.utf8))
    }

    /// Posted after every successful save, wherever it came from (menu bar
    /// or Settings window), so open views can reload the fields they show.
    static let settingsSaved = Notification.Name("OreoKeySettingsSaved")

    @discardableResult
    static func save(_ settings: CoreSettings, keepMacros: Bool = false) -> Bool {
        var snapshot = settings
        if keepMacros { snapshot.macros = [] }
        guard let data = try? JSONEncoder().encode(snapshot),
              let json = String(data: data, encoding: .utf8) else { return false }
        let ok = json.withCString { keepMacros ? ok_options_json_set($0) : ok_settings_json_set($0) }
        if ok { NotificationCenter.default.post(name: settingsSaved, object: settings) }
        return ok
    }

    enum Encoding: Int32, CaseIterable, Identifiable {
        case unicode = 0, vniWindows = 1, tcvn3 = 2
        var id: Int32 { rawValue }
        var title: String {
            switch self {
            case .unicode: return "Unicode"
            case .vniWindows: return "VNI-Windows"
            case .tcvn3: return "TCVN3 (ABC)"
            }
        }
    }

    /// Chuyển mã văn bản giữa các bảng mã tiếng Việt (thuần, không đụng engine gõ).
    static func convert(_ text: String, from: Encoding, to: Encoding) -> String {
        guard from != to else { return text }
        // All Vietnamese combining tone and vowel marks are U+0300…U+036F.
        // Avoid an expensive normalization pass on already composed text.
        var source = text
        let (combining, hasNull) = source.withUTF8 { bytes -> (Bool, Bool) in
            guard let start = bytes.baseAddress else { return (false, false) }
            let marks = from == .unicode && (memchr(start, 0xCC, bytes.count) != nil
                || memchr(start, 0xCD, bytes.count) != nil)
            return (marks, memchr(start, 0, bytes.count) != nil)
        }
        if combining { source = source.precomposedStringWithCanonicalMapping }
        // Preserve embedded NULs across the NUL-terminated C ABI.
        if hasNull {
            return source.components(separatedBy: "\0")
                .map { convertSegment($0, from: from, to: to) }.joined(separator: "\0")
        }
        return convertSegment(source, from: from, to: to)
    }

    private static func convertSegment(_ text: String, from: Encoding, to: Encoding) -> String {
        guard let raw = text.withCString({ ok_convert($0, from.rawValue, to.rawValue) }) else {
            return text
        }
        defer { ok_str_free(raw) }
        return String(cString: raw)
    }

    static func notifyFrontmostApp(_ bundleId: String) {
        bundleId.withCString { ok_notify_frontmost_app($0) }
    }

    static func setStatusCallback(_ cb: @escaping @convention(c) (Bool) -> Void) {
        ok_set_status_callback(cb)
    }
}
