import SwiftUI
import ServiceManagement

struct GeneralPane: View {
    @ObservedObject var model: SettingsModel
    @State private var launchAtLogin = SMAppService.mainApp.status == .enabled

    private let hotkeyPresets: [(String, CoreHotkey)] = [
        ("⌃⇧Space", CoreHotkey(ctrl: true, shift: true, alt: false, cmd: false, keycode: 49)),
        ("⌃Space", CoreHotkey(ctrl: true, shift: false, alt: false, cmd: false, keycode: 49)),
        ("⌃⌥Space", CoreHotkey(ctrl: true, shift: false, alt: true, cmd: false, keycode: 49)),
        ("⌘⇧Space", CoreHotkey(ctrl: false, shift: true, alt: false, cmd: true, keycode: 49)),
        ("⌥Z", CoreHotkey(ctrl: false, shift: false, alt: true, cmd: false, keycode: 6)),
    ]

    var body: some View {
        if let binding = Binding($model.settings) {
            Form {
                Section("Kiểu gõ") {
                    Picker("Kiểu gõ", selection: binding.method) {
                        Text("Telex").tag("telex")
                        Text("VNI").tag("vni")
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()

                    LabeledContent("Phím tắt bật / tắt tiếng Việt") {
                        HotkeyControl(hotkey: binding.hotkey, presets: hotkeyPresets)
                    }
                }

                Section("Hành vi gõ") {
                    VStack(alignment: .leading, spacing: 6) {
                        HStack(spacing: 10) {
                            Text("Kiểm tra chính tả")
                            Spacer()
                            Text(spellModeName(binding.wrappedValue.spell_mode))
                                .foregroundStyle(.secondary)
                            StepSlider(index: spellIndexBinding(binding), steps: 3)
                                .frame(width: 150)
                        }
                        Text(spellModeDetail(binding.wrappedValue.spell_mode))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    ToggleRow(
                        title: "Gõ dấu mũ linh hoạt",
                        detail: "nanag → nâng, viete → viêt",
                        isOn: binding.flexible_marks)
                    ToggleRow(
                        title: "Đặt dấu kiểu mới",
                        detail: "hoà, thuý thay vì hòa, thúy",
                        isOn: binding.modern_tone)
                    ToggleRow(
                        title: "Gõ tắt",
                        detail: "Mở rộng cụm tắt định nghĩa trong mục Gõ tắt",
                        isOn: binding.macros_enabled)
                    ToggleRow(
                        title: "Che từ tục tĩu",
                        detail: "Từ nhạy cảm tự thay bằng dấu * khi chốt từ",
                        isOn: binding.censor_enabled)
                    ToggleRow(
                        title: "Viết hoa đầu câu",
                        detail: "Tự viết hoa chữ đầu sau dấu chấm, chấm hỏi, chấm than hoặc Enter",
                        isOn: binding.auto_capitalize)
                    ToggleRow(
                        title: "Esc hoàn về phím gốc",
                        detail: "Nhấn Esc khi đang gõ dở để trả từ về đúng các phím đã bấm (việt → vieejt). Không hợp với vim.",
                        isOn: binding.esc_revert)
                }

                Section("Hệ thống") {
                    ToggleRow(
                        title: "Khởi động cùng máy",
                        detail: "Tự chạy OreoKey khi đăng nhập",
                        isOn: $launchAtLogin)
                }
            }
            .formStyle(.grouped)
            .navigationTitle("Chung")
            .onChange(of: launchAtLogin) { on in
                let service = SMAppService.mainApp
                guard on != (service.status == .enabled) else { return }
                do {
                    if on {
                        try service.register()
                    } else {
                        try service.unregister()
                    }
                } catch {
                    NSLog("OreoKey: launch-at-login error: \(error)")
                    launchAtLogin = service.status == .enabled
                }
            }
        }
    }

    /// Thứ tự nấc slider: mức độ kiểm tra tăng dần — full là chặt nhất.
    private static let spellModes = ["loose", "standard", "strict"]

    private func spellIndexBinding(_ binding: Binding<CoreSettings>) -> Binding<Int> {
        Binding<Int>(
            get: {
                Self.spellModes.firstIndex(of: binding.wrappedValue.spell_mode) ?? 0
            },
            set: { index in
                let clamped = min(max(index, 0), Self.spellModes.count - 1)
                binding.wrappedValue.spell_mode = Self.spellModes[clamped]
            })
    }

    private func spellModeName(_ mode: String) -> String {
        switch mode {
        case "loose": return "Thoải mái"
        case "standard": return "Thường"
        default: return "Chặt"
        }
    }

    private func spellModeDetail(_ mode: String) -> String {
        switch mode {
        case "loose":
            return "Luôn đặt dấu, không khôi phục từ tiếng Anh."
        case "standard":
            return "Cho gõ tắt (đc, nèk), vẫn nhận diện tiếng Anh có cụm bất khả (clear, sound)."
        default:
            return "Bảo vệ tối đa từ tiếng Anh (mask, class)."
        }
    }
}

/// Control chọn phím tắt: menu các preset + mục "Ghi tổ hợp phím mới…"
/// bắt trực tiếp tổ hợp người dùng nhấn qua NSEvent monitor cục bộ.
private struct HotkeyControl: View {
    @Binding var hotkey: CoreHotkey
    let presets: [(String, CoreHotkey)]

    @State private var isRecording = false
    @State private var monitor: Any?
    @State private var hint: String?

    var body: some View {
        Group {
            if isRecording {
                HStack(spacing: 8) {
                    Text(hint ?? "Nhấn tổ hợp phím… (⎋ để hủy)")
                        .foregroundStyle(hint == nil ? Color.secondary : Color.orange)
                    Button("Hủy") { stopRecording() }
                }
            } else {
                Menu {
                    ForEach(presets, id: \.0) { name, hk in
                        Toggle(name, isOn: presetBinding(hk))
                    }
                    Divider()
                    Button("Ghi tổ hợp phím mới…") { startRecording() }
                } label: {
                    Text(hotkey.display)
                }
                .fixedSize()
            }
        }
        .onDisappear { stopRecording() }
    }

    private func presetBinding(_ hk: CoreHotkey) -> Binding<Bool> {
        Binding(
            get: { hotkey == hk },
            set: { if $0 { hotkey = hk } })
    }

    private func startRecording() {
        guard monitor == nil else { return }
        hint = nil
        isRecording = true
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            record(event)
            return nil  // nuốt event, không để lọt xuống UI bên dưới
        }
    }

    private func record(_ event: NSEvent) {
        if event.keyCode == 53 {  // Esc = hủy ghi
            stopRecording()
            return
        }
        let flags = event.modifierFlags
        let ctrl = flags.contains(.control)
        let alt = flags.contains(.option)
        let cmd = flags.contains(.command)
        let shift = flags.contains(.shift)
        // Bắt buộc có ⌃/⌥: phím trần hay ⇧+phím là gõ chữ thường,
        // dùng làm hotkey toàn cục sẽ nuốt mất phím khi gõ văn bản.
        // ⌘ đứng một mình (⌘C, ⌘V, ⌘Q…) là phím tắt của app, không dùng được.
        guard ctrl || alt else {
            NSSound.beep()
            hint = "Cần có ⌃ hoặc ⌥ (không chỉ ⌘ hay ⇧)."
            return
        }
        hint = nil
        hotkey = CoreHotkey(ctrl: ctrl, shift: shift, alt: alt, cmd: cmd, keycode: event.keyCode)
        stopRecording()
    }

    private func stopRecording() {
        if let m = monitor { NSEvent.removeMonitor(m) }
        monitor = nil
        isRecording = false
    }
}

/// Slider nấc rời tự vẽ: track dày, chấm đánh dấu từng nấc, núm tròn màu
/// accent — Slider hệ thống không cho chỉnh độ dày track.
private struct StepSlider: View {
    @Binding var index: Int
    let steps: Int

    private let trackHeight: CGFloat = 7
    private let thumbSize: CGFloat = 16

    var body: some View {
        GeometryReader { geo in
            let span = geo.size.width - thumbSize
            let thumbX = span * CGFloat(index) / CGFloat(steps - 1)

            ZStack(alignment: .leading) {
                Capsule()
                    .fill(Color.primary.opacity(0.18))
                    .frame(height: trackHeight)
                Capsule()
                    .fill(Color.accentColor)
                    .frame(width: thumbX + thumbSize / 2, height: trackHeight)
                ForEach(0..<steps, id: \.self) { i in
                    Circle()
                        .fill(.white.opacity(i <= index ? 0.95 : 0.45))
                        .frame(width: 3, height: 3)
                        .offset(x: thumbSize / 2 + span * CGFloat(i) / CGFloat(steps - 1) - 1.5)
                }
                Circle()
                    .fill(Color.accentColor)
                    .frame(width: thumbSize, height: thumbSize)
                    .shadow(color: .black.opacity(0.3), radius: 1.5, y: 1)
                    .offset(x: thumbX)
            }
            .frame(maxHeight: .infinity)
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { value in
                        let t = min(max((value.location.x - thumbSize / 2) / span, 0), 1)
                        index = Int((t * CGFloat(steps - 1)).rounded())
                    })
            .animation(.easeOut(duration: 0.12), value: index)
        }
        .frame(height: 20)
    }
}

struct ToggleRow: View {
    let title: String
    let detail: String
    let isOn: Binding<Bool>

    var body: some View {
        Toggle(isOn: isOn) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                Text(detail).font(.caption).foregroundStyle(.secondary)
            }
        }
        .toggleStyle(.switch)
        .controlSize(.small)
    }
}
