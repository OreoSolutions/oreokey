import SwiftUI

struct AppsPane: View {
    @ObservedObject var model: SettingsModel

    @State private var running = NSWorkspace.shared.runningApplications

    private let modes: [(String, String)] = [
        ("auto", "Tự động"),
        ("inject_fast", "Bơm phím nhanh"),
        ("inject_slow", "Bơm phím chậm"),
    ]

    var body: some View {
        if let binding = Binding($model.settings) {
            let byBundle = Dictionary(running.compactMap { app in
                app.bundleIdentifier.map { ($0, app) }
            }, uniquingKeysWith: { first, _ in first })
            let apps = byBundle.values.filter { $0.activationPolicy == .regular }
                .sorted { ($0.localizedName ?? "") < ($1.localizedName ?? "") }
            Form {
                Section {
                    ToggleRow(
                        title: "Nhớ trạng thái theo ứng dụng",
                        detail: "Mỗi app giữ trạng thái VN/EN riêng khi chuyển qua lại",
                        isOn: binding.remember_per_app)
                }

                Section {
                    ForEach(binding.wrappedValue.excluded_apps, id: \.self) { bundle in
                        HStack {
                            AppLabel(bundle: bundle, app: byBundle[bundle])
                            Spacer()
                            Button {
                                binding.wrappedValue.excluded_apps.removeAll { $0 == bundle }
                            } label: {
                                Image(systemName: "minus.circle.fill")
                                    .foregroundStyle(.secondary)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    RunningAppPicker(apps: apps, title: "Thêm ứng dụng…") { bundle in
                        if !binding.wrappedValue.excluded_apps.contains(bundle) {
                            binding.wrappedValue.excluded_apps.append(bundle)
                        }
                    }
                } header: {
                    Text("Tắt tiếng Việt trong các ứng dụng")
                } footer: {
                    Text("Terminal, IDE... — nơi bạn không muốn gõ tiếng Việt. Hotkey vẫn bật lại tạm được.")
                }

                Section {
                    ForEach(
                        binding.wrappedValue.per_app_mode.keys.sorted(), id: \.self
                    ) { bundle in
                        HStack {
                            AppLabel(bundle: bundle, app: byBundle[bundle])
                            Spacer()
                            Picker("", selection: modeBinding(binding, bundle)) {
                                ForEach(modes, id: \.0) { value, label in
                                    Text(label).tag(value)
                                }
                            }
                            .labelsHidden()
                            .frame(width: 160)
                            Button {
                                binding.wrappedValue.per_app_mode.removeValue(forKey: bundle)
                            } label: {
                                Image(systemName: "minus.circle.fill")
                                    .foregroundStyle(.secondary)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    RunningAppPicker(apps: apps, title: "Thêm override…") { bundle in
                        if binding.wrappedValue.per_app_mode[bundle] == nil {
                            binding.wrappedValue.per_app_mode[bundle] = "inject_slow"
                        }
                    }
                } header: {
                    Text("Chế độ tương thích")
                } footer: {
                    Text("Chỉnh khi một app bị dính hoặc nháy chữ.")
                }
            }
            .formStyle(.grouped)
            .navigationTitle("Ứng dụng")
            .onReceive(NSWorkspace.shared.publisher(for: \.runningApplications)
                .receive(on: DispatchQueue.main)) { running = $0 }
        }
    }

    private func modeBinding(
        _ binding: Binding<CoreSettings>, _ bundle: String
    ) -> Binding<String> {
        Binding<String>(
            get: { binding.wrappedValue.per_app_mode[bundle] ?? "auto" },
            set: { binding.wrappedValue.per_app_mode[bundle] = $0 })
    }
}

private struct AppLabel: View {
    let bundle: String

    let app: NSRunningApplication?
    var body: some View {
        HStack(spacing: 8) {
            if let icon = app?.icon {
                Image(nsImage: icon).resizable().frame(width: 20, height: 20)
            } else {
                Image(systemName: "app.dashed").frame(width: 20, height: 20)
                    .foregroundStyle(.secondary)
            }
            Text(app?.localizedName ?? bundle)
        }
    }
}

private struct RunningAppPicker: View {
    let apps: [NSRunningApplication]
    let title: String
    let onPick: (String) -> Void

    @State private var showingManualEntry = false
    @State private var manualBundle = ""

    var body: some View {
        Menu {
            ForEach(apps, id: \.processIdentifier) { app in
                if let bundle = app.bundleIdentifier {
                    Button(app.localizedName ?? bundle) { onPick(bundle) }
                }
            }
            Divider()
            Button("Nhập bundle ID…") {
                manualBundle = ""
                showingManualEntry = true
            }
        } label: {
            Label(title, systemImage: "plus.circle")
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
        .alert("Nhập bundle ID", isPresented: $showingManualEntry) {
            TextField("com.example.app", text: $manualBundle)
                .autocorrectionDisabled()
            Button("Thêm", action: addManual)
            Button("Huỷ", role: .cancel) {}
        } message: {
            Text("""
            Dùng cho app không đang chạy. Khớp chính xác chuỗi — không hỗ trợ \
            ký tự đại diện (com.foo.*).

            Lấy ID: mở Terminal chạy
            osascript -e 'id of app "Tên App"'
            hoặc  mdls -name kMDItemCFBundleIdentifier -raw "/Applications/Tên App.app"
            """)
        }
    }

    private func addManual() {
        let bundle = manualBundle.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !bundle.isEmpty,
              !bundle.contains(where: \.isWhitespace) else { return }
        onPick(bundle)
    }
}
