import SwiftUI

struct AboutPane: View {
    /// Trang chủ chính thức của app.
    private static let websiteURL = URL(string: "https://oreokey.vercel.app")!
    /// Trang chủ mã nguồn — kèm docs hướng dẫn cài đặt/sử dụng.
    private static let githubURL = URL(string: "https://github.com/OreoSolutions/oreokey")!
    /// Trang Issues để người dùng báo lỗi.
    private static let bugReportURL = URL(string: "https://github.com/OreoSolutions/oreokey/issues")!
    /// Kênh ủng hộ tác giả (Ko-fi).
    private static let sponsorsURL = URL(string: "https://ko-fi.com/nguyenhuyquang")!

    private var version: String {
        Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "dev"
    }

    var body: some View {
        VStack(spacing: 14) {
            Spacer()
            Image(nsImage: NSApp.applicationIconImage ?? NSImage())
                .resizable()
                .frame(width: 110, height: 110)
                .shadow(color: .black.opacity(0.18), radius: 10, y: 5)
            Text("OreoKey").font(.title.bold())
            Text("Bộ gõ tiếng Việt cho macOS — nhanh, nhẹ, không dính chữ")
                .foregroundStyle(.secondary)
            Text("Phiên bản \(version)")
                .font(.caption)
                .foregroundStyle(.tertiary)
                .padding(.top, 2)

            HStack(spacing: 10) {
                Link(destination: Self.websiteURL) {
                    Label("Trang chủ", systemImage: "globe")
                }
                .buttonStyle(.bordered)
                Link(destination: Self.githubURL) {
                    Label("GitHub", systemImage: "chevron.left.forwardslash.chevron.right")
                }
                .buttonStyle(.bordered)
                Link(destination: Self.bugReportURL) {
                    Label("Báo lỗi", systemImage: "ladybug.fill")
                }
                .buttonStyle(.bordered)
                Link(destination: Self.sponsorsURL) {
                    Label("Ủng hộ", systemImage: "heart.fill")
                }
                .buttonStyle(.borderedProminent)
                .tint(.pink)
            }
            .padding(.top, 6)

            Spacer()
            Text("© 2026 Oreo Solutions")
                .font(.caption2)
                .foregroundStyle(.quaternary)
                .padding(.bottom, 16)
        }
        .frame(maxWidth: .infinity)
        .navigationTitle("Giới thiệu")
    }
}
