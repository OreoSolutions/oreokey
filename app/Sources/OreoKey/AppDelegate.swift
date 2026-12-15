import AppKit

// Callback C không capture được context — trỏ về singleton.
private func statusChanged(_: Bool) {
    DispatchQueue.main.async {
        // Queued notifications can be stale by the time the main queue runs.
        if Core.takeLatinRequest() {
            let selected = InputSource.ensureLatin()
            Core.setSuspended(!selected || InputSource.currentIsInputMethod)
        }
        AppDelegate.instance?.syncUI(vnOn: Core.vnEnabled())
    }
}

private func saveFailed() {
    DispatchQueue.main.async {
        struct Warning { static var visible = false }
        guard !Warning.visible else { return }
        Warning.visible = true
        defer { Warning.visible = false }
        let alert = NSAlert()
        alert.messageText = "Không lưu được trạng thái bộ gõ"
        alert.informativeText = "Hãy kiểm tra quyền ghi, dung lượng và bản sao settings.json trong Application Support/OreoKey rồi khởi động lại. Thay đổi có thể mất khi thoát."
        alert.alertStyle = .warning
        alert.runModal()
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    static var instance: AppDelegate?

    private var statusItem: NSStatusItem!
    private var toggleItem: NSMenuItem!
    private var telexItem: NSMenuItem!
    private var vniItem: NSMenuItem!
    private var onboarding: OnboardingController?
    private var settingsWindow: SettingsWindowController?

    func applicationDidFinishLaunching(_ notification: Notification) {
        AppDelegate.instance = self
        // Một bản đang chạy là đủ: hai event tap sẽ xử lý chồng phím.
        if let id = Bundle.main.bundleIdentifier,
            NSRunningApplication.runningApplications(withBundleIdentifier: id)
                .contains(where: { $0 != NSRunningApplication.current })
        {
            NSApp.terminate(nil)
            return
        }
        setupStatusItem()
        _ = Updater.shared  // bắt đầu kiểm tra cập nhật nền
        Core.setSaveErrorCallback(saveFailed)

        // Báo app frontmost cho core (smart switch / loại trừ app).
        let center = NSWorkspace.shared.notificationCenter
        center.addObserver(
            forName: NSWorkspace.didActivateApplicationNotification,
            object: nil, queue: .main
        ) { note in
            let app = note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
            Core.notifyFrontmostApp(app?.bundleIdentifier ?? "")
        }
        if let front = NSWorkspace.shared.frontmostApplication?.bundleIdentifier {
            Core.notifyFrontmostApp(front)
        }
        // Sang bàn phím Nhật/Hàn/Trung → tự treo tiếng Việt; về ABC → gỡ.
        InputSource.watchForOtherInputMethods()
        Core.setStatusCallback(statusChanged)

        startOrOnboard()
    }

    func applicationWillTerminate(_ notification: Notification) {
        Core.stop()
    }

    // MARK: - Khởi động tap / onboarding

    private var startFailures = 0

    func startOrOnboard() {
        guard Core.axTrusted() else {
            showOnboarding()
            return
        }
        if Core.start() {
            startFailures = 0
            let vnOn = Core.vnEnabled()
            updateIcon(vnOn: vnOn)
            return
        }
        // Quyền đã cấp nhưng tạo event tap thất bại: onboarding không giúp
        // được gì (nó sẽ đóng/mở lại mỗi giây và giành focus). Báo một lần,
        // rồi thử lại im lặng với backoff 2s, 4s… tối đa 60s.
        startFailures += 1
        if startFailures == 1 {
            let alert = NSAlert()
            alert.messageText = "Không thể khởi động bộ gõ"
            alert.informativeText =
                "OreoKey đã có quyền Trợ năng nhưng chưa tạo được bộ bắt phím. "
                + "Ứng dụng sẽ tự thử lại; nếu vẫn lỗi, hãy tắt rồi bật lại quyền "
                + "OreoKey trong System Settings → Accessibility, hoặc khởi động lại máy."
            alert.alertStyle = .warning
            alert.runModal()
        }
        let delay = min(60.0, pow(2.0, Double(min(startFailures, 6))))
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
            self?.startOrOnboard()
        }
    }

    private func showOnboarding() {
        if onboarding == nil {
            onboarding = OnboardingController { [weak self] in
                self?.onboarding = nil
                self?.startOrOnboard()
            }
        }
        onboarding?.show()
    }

    // MARK: - Menu bar

    private func setupStatusItem() {
        statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        let menu = NSMenu()

        // Mọi item cùng một kiểu: chỉ dùng cột tick hệ thống, không icon,
        // không thụt lề — tick thẳng hàng tuyệt đối.
        toggleItem = NSMenuItem(
            title: "Tiếng Việt", action: #selector(toggleVietnamese), keyEquivalent: "")
        toggleItem.target = self
        menu.addItem(toggleItem)
        menu.addItem(.separator())

        menu.addItem(sectionHeader("KIỂU GÕ"))
        telexItem = NSMenuItem(title: "Telex", action: #selector(useTelex), keyEquivalent: "")
        telexItem.target = self
        menu.addItem(telexItem)
        vniItem = NSMenuItem(title: "VNI", action: #selector(useVni), keyEquivalent: "")
        vniItem.target = self
        menu.addItem(vniItem)
        menu.addItem(.separator())

        let settings = NSMenuItem(
            title: "Cài đặt…", action: #selector(openSettings), keyEquivalent: ",")
        settings.target = self
        menu.addItem(settings)
        menu.addItem(.separator())

        let quit = NSMenuItem(
            title: "Thoát OreoKey", action: #selector(NSApplication.terminate(_:)),
            keyEquivalent: "q")
        menu.addItem(quit)

        menu.delegate = self
        statusItem.menu = menu
        updateIcon(vnOn: Core.vnEnabled())
    }

    private func sectionHeader(_ title: String) -> NSMenuItem {
        if #available(macOS 14.0, *) {
            return NSMenuItem.sectionHeader(title: title)
        }
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        item.isEnabled = false
        item.attributedTitle = NSAttributedString(
            string: title,
            attributes: [
                .font: NSFont.systemFont(ofSize: 11, weight: .semibold),
                .foregroundColor: NSColor.secondaryLabelColor,
            ])
        return item
    }

    /// Cập nhật MỌI nơi hiển thị trạng thái (icon + tick) — kể cả khi
    /// menu đang mở, để hotkey bấm lúc popup hiện vẫn thấy tick đổi.
    func syncUI(vnOn: Bool) {
        updateIcon(vnOn: vnOn)
        toggleItem?.state = vnOn ? .on : .off
    }

    func updateIcon(vnOn: Bool) {
        guard let button = statusItem.button else { return }
        button.title = ""
        button.image = Self.badge(text: vnOn ? "VN" : "EN", filled: vnOn)
        button.toolTip = vnOn
            ? "OreoKey: đang gõ tiếng Việt" : "OreoKey: đang tắt tiếng Việt"
    }

    /// Icon menu bar dạng huy hiệu bo góc: đặc khi bật tiếng Việt, viền
    /// mảnh khi tắt. Template image để tự đổi màu theo sáng/tối.
    private static func badge(text: String, filled: Bool) -> NSImage {
        let size = NSSize(width: 26, height: 16)
        let image = NSImage(size: size, flipped: false) { rect in
            let path = NSBezierPath(roundedRect: rect.insetBy(dx: 0.5, dy: 0.5),
                                    xRadius: 4.5, yRadius: 4.5)
            NSColor.black.setStroke()
            NSColor.black.setFill()

            let font = NSFont.systemFont(ofSize: 10.5, weight: .bold)
            let attrs: [NSAttributedString.Key: Any] = [
                .font: font, .foregroundColor: NSColor.black,
            ]
            let str = NSAttributedString(string: text, attributes: attrs)
            let textSize = str.size()
            let textRect = NSRect(
                x: (rect.width - textSize.width) / 2,
                y: (rect.height - textSize.height) / 2 - 0.5,
                width: textSize.width, height: textSize.height)

            if filled {
                // Nền đặc, chữ đục lỗ — nổi bật khi đang bật tiếng Việt.
                path.fill()
                if let ctx = NSGraphicsContext.current?.cgContext {
                    ctx.saveGState()
                    ctx.setBlendMode(.destinationOut)
                    str.draw(in: textRect.offsetBy(dx: 0, dy: 0.5))
                    ctx.restoreGState()
                }
            } else {
                path.lineWidth = 1
                path.stroke()
                str.draw(in: textRect.offsetBy(dx: 0, dy: 0.5))
            }
            return true
        }
        image.isTemplate = true
        return image
    }

    @objc private func toggleVietnamese() {
        Core.setVnEnabled(!Core.vnEnabled())
    }

    @objc private func useTelex() { setMethod("telex") }
    @objc private func useVni() { setMethod("vni") }

    private func setMethod(_ method: String) {
        guard var s = Core.loadSettings() else { return }
        s.method = method
        guard !Core.save(s, keepMacros: true) else { return }
        let alert = NSAlert()
        alert.messageText = "Không thể lưu cài đặt"
        alert.informativeText = "Hãy kiểm tra quyền ghi và thử lại."
        alert.alertStyle = .warning
        alert.runModal()
    }

    @objc func openSettings() {
        if settingsWindow == nil {
            settingsWindow = SettingsWindowController()
        }
        settingsWindow?.show()
    }
}

extension AppDelegate: NSMenuDelegate {
    // Cập nhật checkmark theo trạng thái thật mỗi lần mở menu — đồng
    // thời đồng bộ lại icon từ cùng một lần đọc, để tick và icon không
    // bao giờ nói hai điều khác nhau.
    func menuNeedsUpdate(_ menu: NSMenu) {
        syncUI(vnOn: Core.vnEnabled())
        let settings = Core.menuSettings()
        let method = settings?.method ?? "telex"
        telexItem.state = method == "telex" ? .on : .off
        vniItem.state = method == "vni" ? .on : .off
        if #available(macOS 15.0, *), let hotkey = settings?.hotkey {
            toggleItem.subtitle = hotkey.display
        }
    }
}
