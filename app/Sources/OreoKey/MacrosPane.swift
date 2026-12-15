import SwiftUI

struct MacrosPane: View {
    @ObservedObject var model: SettingsModel
    @State private var selection: Set<String> = []
    @State private var newFrom = ""
    @State private var newTo = ""

    var body: some View {
        if let binding = Binding($model.settings) {
            VStack(spacing: 0) {
                Table(binding.wrappedValue.macros, selection: $selection) {
                    TableColumn("Gõ tắt") { m in Text(m.from).monospaced() }
                        .width(min: 80, ideal: 120, max: 180)
                    TableColumn("Thay bằng", value: \.to)
                }

                Divider()

                HStack(spacing: 8) {
                    TextField("vn", text: $newFrom)
                        .textFieldStyle(.roundedBorder)
                        .frame(width: 110)
                        .monospaced()
                    Image(systemName: "arrow.right")
                        .foregroundStyle(.tertiary)
                    TextField("Việt Nam", text: $newTo)
                        .textFieldStyle(.roundedBorder)
                    Button {
                        guard model.upsertMacro(from: newFrom, to: newTo) else { return }
                        newFrom = ""
                        newTo = ""
                    } label: {
                        Image(systemName: "plus")
                    }
                    .disabled(newFrom.isEmpty || newTo.isEmpty)
                    .keyboardShortcut(.defaultAction)

                    Button {
                        binding.wrappedValue.macros.removeAll { selection.contains($0.from) }
                        selection = []
                    } label: {
                        Image(systemName: "minus")
                    }
                    .disabled(selection.isEmpty)
                }
                .padding(10)
            }
            .navigationTitle("Gõ tắt")
        }
    }
}
