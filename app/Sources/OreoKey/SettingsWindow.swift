import AppKit
import Sparkle
import SwiftUI

final class SettingsWindowController {
    private var window: NSWindow?

    func show() {
        if window == nil {
            let win = NSWindow(
                contentRect: NSRect(x: 0, y: 0, width: 760, height: 500),
                styleMask: [.titled, .closable, .miniaturizable],
                backing: .buffered, defer: false)
            win.title = "Cài đặt OreoKey"
            win.isReleasedWhenClosed = false
            win.contentViewController = NSHostingController(rootView: SettingsView())
            window = win
        }
        NSApp.activate(ignoringOtherApps: true)
        window?.center()
        window?.makeKeyAndOrderFront(nil)
    }
}

// Nguồn sự thật là Rust: đọc khi mở, ghi ngay mỗi lần đổi.
final class SettingsModel: ObservableObject {
    @Published var saveError: String?
    private let persist: ((CoreSettings) -> Bool)?
    @Published private var saved: CoreSettings?
    var settings: CoreSettings? {
        get { saved }
        set {
            guard let next = newValue, next != saved else { return }
            let ok = persist?(next) ?? Core.save(next, keepMacros: next.macros == saved?.macros)
            guard ok else {
                saveError = "Không thể lưu cài đặt. Hãy kiểm tra quyền ghi và thử lại."
                return
            }
            saved = next
            saveError = nil
        }
    }

    init(initial: CoreSettings? = Core.loadSettings(), persist: ((CoreSettings) -> Bool)? = nil) {
        self.persist = persist
        saved = initial
    }

    func upsertMacro(from: String, to: String) -> Bool {
        let key = from.trimmingCharacters(in: .whitespacesAndNewlines)
        guard var next = settings, !key.isEmpty, !to.isEmpty else { return false }
        let normalized = key.lowercased()
        next.macros.removeAll { $0.from.lowercased() == normalized }
        next.macros.append(CoreMacro(from: key, to: to))
        settings = next
        return settings == next
    }

    /// Đọc lại từ Rust (menu bar/hotkey có thể đã đổi enabled/method) —
    /// không ghi ngược, để lần sửa kế tiếp không đẩy snapshot cũ về core.
    func reload() {
        guard let fresh = Core.loadSettings(), fresh != settings else { return }
        saved = fresh
    }
}

private enum Pane: String, CaseIterable, Identifiable {
    case general, macros, convert, apps, about
    var id: String { rawValue }

    var title: String {
        switch self {
        case .general: return "Chung"
        case .macros: return "Gõ tắt"
        case .convert: return "Chuyển mã"
        case .apps: return "Ứng dụng"
        case .about: return "Giới thiệu"
        }
    }

    var symbol: String {
        switch self {
        case .general: return "keyboard.fill"
        case .macros: return "bolt.fill"
        case .convert: return "arrow.left.arrow.right"
        case .apps: return "square.grid.2x2.fill"
        case .about: return "info"
        }
    }

    var color: Color {
        switch self {
        case .general: return .blue
        case .macros: return .orange
        case .convert: return .teal
        case .apps: return .purple
        case .about: return .gray
        }
    }
}

struct SettingsView: View {
    @StateObject private var model = SettingsModel()
    @State private var pane: Pane = .general

    // Sidebar tự dựng thay vì NavigationSplitView: split view tự sinh
    // NSToolbar (nút thu sidebar + tiêu đề trồi lên titlebar) gây lệch,
    // và .toolbar(.hidden) không gỡ được khi host trong NSWindow thường.
    var body: some View {
        HStack(spacing: 0) {
            List(Pane.allCases, selection: $pane) { p in
                Label {
                    Text(p.title)
                } icon: {
                    Image(systemName: p.symbol)
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(.white)
                        .frame(width: 22, height: 22)
                        .background(
                            RoundedRectangle(cornerRadius: 6).fill(p.color.gradient))
                }
                .tag(p)
            }
            .listStyle(.sidebar)
            .safeAreaInset(edge: .bottom, spacing: 0) {
                UpdateFooter()
            }
            .frame(width: 190)

            Divider()

            Group {
                if model.settings != nil {
                    switch pane {
                    case .general: GeneralPane(model: model)
                    case .macros: MacrosPane(model: model)
                    case .convert: ConvertPane()
                    case .apps: AppsPane(model: model)
                    case .about: AboutPane()
                    }
                } else {
                    ContentUnavailableCompat()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .frame(minWidth: 760, minHeight: 500)
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.didBecomeKeyNotification)) {
            // Chỉ cửa sổ Cài đặt (alert/sheet khác không cần nạp lại).
            if ($0.object as? NSWindow)?.title == "Cài đặt OreoKey" { model.reload() }
        }
        // The menu bar can change the method while this window stays key;
        // without this the next edit here would write the stale one back.
        // Deferred: save posts before the local model is updated.
        .onReceive(
            NotificationCenter.default.publisher(for: Core.settingsSaved)
                .receive(on: DispatchQueue.main)
        ) { note in
            if let next = note.object as? CoreSettings, next == model.settings { return }
            model.reload()
        }
        .alert("Không thể lưu cài đặt", isPresented: Binding(
            get: { model.saveError != nil },
            set: { if !$0 { model.saveError = nil } }
        )) {
            Button("Đóng", role: .cancel) { model.saveError = nil }
        } message: {
            Text(model.saveError ?? "")
        }
    }
}

/// Chân sidebar: tên app + dòng "v… ✓ Mới nhất" căn giữa. Cả dòng bấm
/// được để kiểm tra/cài bản mới; đổi thành cảnh báo cam khi có update
/// (dò lại im lặng mỗi lần mở cửa sổ).
private struct UpdateFooter: View {
    @ObservedObject private var status = Updater.shared.status
    @State private var hovering = false

    private var version: String {
        Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "dev"
    }

    var body: some View {
        VStack(spacing: 5) {
            Text("OreoKey")
                .font(.system(size: 14, weight: .bold))
            statusLine
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 12)
        .onAppear { Updater.shared.probeQuietly() }
    }

    private var statusLine: some View {
        Button {
            Updater.shared.controller.checkForUpdates(nil)
        } label: {
            HStack(spacing: 5) {
                Text("v\(version)")
                    .foregroundStyle(.secondary)
                switch status.state {
                case .available(let newVersion):
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(.orange)
                    Text("Bản \(newVersion)")
                        .fontWeight(.semibold)
                        .foregroundStyle(.orange)
                case .upToDate:
                    Image(systemName: "checkmark.circle.fill")
                        .foregroundStyle(.green)
                    Text("Mới nhất")
                        .foregroundStyle(.secondary)
                case .unknown:
                    Image(systemName: "arrow.triangle.2.circlepath")
                        .foregroundStyle(.secondary)
                    Text("Kiểm tra")
                        .foregroundStyle(.secondary)
                }
            }
            .font(.caption)
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .background(
                RoundedRectangle(cornerRadius: 6)
                    .fill(Color.primary.opacity(hovering ? 0.08 : 0)))
            .contentShape(RoundedRectangle(cornerRadius: 6))
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
    }
}

private struct ContentUnavailableCompat: View {
    var body: some View {
        VStack(spacing: 8) {
            Image(systemName: "exclamationmark.triangle")
                .font(.largeTitle)
                .foregroundStyle(.secondary)
            Text("Không đọc được cài đặt").foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
