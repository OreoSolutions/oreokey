import SwiftUI

struct ConvertPane: View {
    @State private var from: Core.Encoding = .vniWindows
    @State private var to: Core.Encoding = .unicode
    @State private var input = ""
    @State private var output = ""
    @State private var converting = false

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                Picker("Từ", selection: $from) {
                    ForEach(Core.Encoding.allCases) { Text($0.title).tag($0) }
                }
                Button {
                    swap(&from, &to)
                } label: {
                    Image(systemName: "arrow.left.arrow.right")
                }
                .help("Đảo chiều")
                Picker("Sang", selection: $to) {
                    ForEach(Core.Encoding.allCases) { Text($0.title).tag($0) }
                }
            }
            .pickerStyle(.menu)

            TextEditor(text: $input)
                .font(.body.monospaced())
                .frame(minHeight: 120)
                .overlay(alignment: .topLeading) {
                    if input.isEmpty {
                        Text("Dán văn bản cần chuyển vào đây…")
                            .foregroundStyle(.tertiary)
                            .padding(.top, 8)
                            .padding(.leading, 5)
                            .allowsHitTesting(false)
                    }
                }

            HStack {
                Button(converting ? "Đang chuyển…" : "Chuyển") {
                    converting = true
                    output = ""
                    Task { @MainActor [source = input, src = from, dst = to] in
                        let result = await Task.detached(priority: .userInitiated) {
                            Core.convert(source, from: src, to: dst)
                        }.value
                        if from == src && to == dst && input == source { output = result }
                        converting = false
                    }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(converting || input.isEmpty || from == to)
                Spacer()
                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(output, forType: .string)
                } label: {
                    Label("Chép kết quả", systemImage: "doc.on.doc")
                }
                .disabled(output.isEmpty)
            }

            TextEditor(text: .constant(output))
                .font(.body.monospaced())
                .frame(minHeight: 120)

            if to == .tcvn3 {
                Text("TCVN3 có thể làm mất phân biệt chữ hoa và chữ thường có dấu.")
                    .font(.caption)
            }
            Text("Kết quả VNI-Windows / TCVN3 chỉ hiển thị đúng trong app dùng font tương ứng (VNI-Times, .VnTime…).")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .padding(16)
        .onChange(of: input) { _ in output = "" }
        .onChange(of: from) { _ in output = "" }
        .onChange(of: to) { _ in output = "" }
        .navigationTitle("Chuyển mã")
    }
}
