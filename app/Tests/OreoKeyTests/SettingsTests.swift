import XCTest
@testable import OreoKey

final class SettingsTests: XCTestCase {
    private let initial = CoreSettings(
        method: "telex", enabled: true, spell_mode: "strict", modern_tone: false,
        macros_enabled: true, flexible_marks: true, censor_enabled: false,
        auto_capitalize: false, esc_revert: false,
        hotkey: CoreHotkey(ctrl: true, shift: true, alt: false, cmd: false, keycode: 49),
        macros: [CoreMacro(from: "vn", to: "old")], excluded_apps: [],
        per_app_mode: [:], remember_per_app: false)

    func testMacroReplacementIsOneTransaction() {
        for succeeds in [true, false] {
            var saves = [[CoreMacro]]()
            let model = SettingsModel(initial: initial) { saves.append($0.macros); return succeeds }
            XCTAssertFalse(model.upsertMacro(from: " ", to: "invalid"))
            XCTAssertEqual(model.upsertMacro(from: " VN ", to: "new"), succeeds)
            let expected = [CoreMacro(from: "VN", to: "new")]
            XCTAssertEqual(saves, [expected])
            XCTAssertEqual(model.settings?.macros, succeeds ? expected : initial.macros)
            XCTAssertEqual(model.saveError == nil, succeeds)
        }
    }

    func testConvertUnicodeAndEmbeddedNulls() {
        let input = "Việt"
        let nfd = input.decomposedStringWithCanonicalMapping
        let legacy = Core.convert(nfd, from: .unicode, to: .vniWindows)
        XCTAssertEqual(legacy, "Vieät")
        XCTAssertEqual(Core.convert(input, from: .unicode, to: .vniWindows), legacy)
        let multi = "\0" + nfd + "\0\0Nam😃\0"
        let result = Core.convert(multi, from: .unicode, to: .vniWindows)
        XCTAssertEqual(result, "\0Vieät\0\0Nam😃\0")
        XCTAssertEqual(Core.convert(result, from: .vniWindows, to: .unicode), multi)
    }
}
