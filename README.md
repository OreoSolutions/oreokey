# OreoKey

Bộ gõ tiếng Việt cho macOS — nhanh, nhẹ RAM, và tập trung xử lý triệt để
hai lỗi kinh điển của các bộ gõ event-tap: **dính chữ** và **nháy chữ**.

**Trang chủ: https://oreokey.vercel.app**

[![ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/A3S8230CZF)

- Telex + VNI, kiểm tra chính tả 3 mức (Chặt / Thường / Thoải mái — tự khôi
  phục từ tiếng Anh), gõ tắt, viết hoa đầu câu, Esc hoàn về phím gốc,
  chuyển mã Unicode / VNI-Windows / TCVN3, loại trừ app / nhớ trạng thái
  theo app / thêm app bằng bundle ID
- Engine viết bằng Rust (thư viện tĩnh ~1MB), UI Swift/AppKit + SwiftUI
- macOS 13+, chạy nền dạng menu bar, RAM ~20MB

Cài nhanh: `brew install --cask oreosolutions/tap/oreokey` hoặc tải DMG ở
[Releases](https://github.com/OreoSolutions/oreokey/releases).

## Tài liệu

- [Hướng dẫn cài đặt](docs/install.md) — tải DMG, cấp quyền Accessibility,
  thiết lập ban đầu, gỡ cài đặt
- [Hướng dẫn sử dụng đầy đủ](docs/user-guide.md) — bảng gõ Telex/VNI,
  kiểm tra chính tả, gõ tắt, cài đặt theo app, xử lý sự cố

## Chống dính/nháy chữ

OreoKey chỉ sửa phần đuôi thay đổi và chọn cách gửi theo từng ứng dụng.

1. **Accessibility (AX)** kiểm tra văn bản trước con trỏ, đặt vùng chọn rồi
   ghi chữ mới. Nếu ứng dụng báo sai đuôi hoặc vùng chọn không xác định là
   gợi ý, OreoKey dừng sửa và để ứng dụng xử lý phím gốc.
2. **Bơm phím** chuẩn bị đủ các cặp nhấn và nhả trước khi xóa. Khi kết quả ghi
   chưa rõ, bộ gõ hủy trạng thái từ để tránh gửi bù hai lần.
3. **Hồ sơ ứng dụng** trong `data/app-profiles.json` điều chỉnh cách gửi.
   Chrome và các IDE dùng chế độ nhanh, Excel mặc định có khoảng chờ giữa
   các cặp phím. Với đoạn gõ tắt dài, chế độ chậm mặc định có thể thử AX
   trước. Có thể chỉnh riêng trong Cài đặt → Ứng dụng.

Đặt `OREOKEY_DEBUG=1` khi cần chẩn đoán. File `debug.log` trong thư mục
cấu hình chỉ chứa trạng thái và thời gian xử lý, giới hạn 1 MiB. Cấu hình
hỏng được sao lưu thành `settings.json.bad` hoặc bản có số thứ tự. Nếu
không giữ được bản gốc, OreoKey chặn lưu đến lần khởi động lại.

## Nếu bị nháy hoặc dính chữ

Đa số app đã chạy tốt sẵn. Nếu **một app cụ thể** vẫn nháy chữ (chữ nhấp
nháy khi gõ dấu) hoặc dính chữ, bạn tự chỉnh được ngay, không cần chờ bản mới:

1. Mở **Cài đặt → Ứng dụng → "Chế độ tương thích"**.
2. Bấm **"Thêm override…"** và chọn app đang bị lỗi (app cần đang chạy).
3. Đổi chế độ cho app đó, thử theo thứ tự:
   - **Bơm phím nhanh** — hợp với phần lớn app bị nháy (terminal, app Java/Swing,
     Electron). Bỏ qua đường Accessibility hay gây nháy, gõ thẳng bằng bơm phím.
   - **Bơm phím chậm** — nếu vẫn sót, dùng cho app tự điền lại nội dung sau mỗi
     phím (Word/Excel/PowerPoint và vài trình soạn thảo online).
   - **Tự động** — mặc định (Accessibility trước, tự rơi về bơm phím). Đưa về đây
     nếu muốn hoàn tác.

Terminal phổ biến (Terminal, iTerm2, kitty, Alacritty, WezTerm, Ghostty, Warp,
Hyper, VS Code, JetBrains) đã được đặt sẵn **Bơm phím nhanh**. Một số app Java
Swing (vd Burp Suite) chưa có sẵn hồ sơ — dùng cách override ở trên.

App **đang chạy** thì hiện sẵn trong menu "Thêm…", chọn thẳng, khỏi cần bundle ID.
App **chưa chạy** (hoặc muốn cấu hình trước) thì dùng mục **"Nhập bundle ID…"** ở
cuối menu và dán ID lấy theo hướng dẫn dưới.

### Cách lấy bundle ID

- **App đang chạy** — dùng đúng *tên hiển thị* của app:

  ```bash
  osascript -e 'id of app "kitty"'          # → net.kovidgoyal.kitty
  osascript -e 'id of app "Burp Suite Professional"'
  ```

- **Từ file .app trong Applications** (kể cả app chưa chạy):

  ```bash
  mdls -name kMDItemCFBundleIdentifier -raw "/Applications/kitty.app"
  # hoặc
  defaults read "/Applications/kitty.app/Contents/Info" CFBundleIdentifier
  ```

- **App đang ở cửa sổ trước mặt** — bấm vào app đó rồi:

  ```bash
  osascript -e 'id of app (path to frontmost application as text)'
  ```

**Giúp app được hỗ trợ mặc định:** gửi cho tụi mình *bundle ID* + tên app + chế độ
chạy tốt, mở issue tại https://github.com/OreoSolutions/oreokey/issues để tụi mình
thêm vào hồ sơ đóng gói (mọi người khỏi phải chỉnh tay).

## Build

```bash
./scripts/build.sh              # build dev (máy hiện tại) → dist/OreoKey.app
./scripts/build.sh --universal  # universal binary (arm64 + x86_64)
./scripts/make-dmg.sh           # đóng gói DMG
```

Yêu cầu: Rust (cargo), Xcode Command Line Tools. Test engine: `cargo test`.

Lần chạy đầu app sẽ hướng dẫn cấp quyền Accessibility (bắt buộc để chặn
phím toàn hệ thống). Kiểm thử tay theo `docs/testing-checklist.md`.

**Lưu ý khi dev**: bản build ký ad-hoc → mỗi lần rebuild, macOS coi là
app khác và quyền Accessibility cũ thành vô hiệu (công tắc vẫn hiện ON
nhưng không có tác dụng). Xử lý: `tccutil reset Accessibility
com.oreosolutions.oreokey` rồi cấp lại, hoặc tắt/bật công tắc trong
System Settings. Bản phát hành ký Developer ID không bị vấn đề này.

## Phát hành thật (cần tài khoản Apple Developer)

Phát hành chạy **tại máy** bằng một lệnh — khóa ký Developer ID không rời máy bạn:

```
CODESIGN_ID="Developer ID Application: Tên (TEAMID)" ./scripts/release.sh 0.3.0
```

`release.sh` tự làm trọn gói: bump version, cuốn mục `[Chưa phát hành]` trong
`CHANGELOG.md` thành `[0.3.0]`, build universal, **ký Developer ID + notarize +
staple**, ký EdDSA cho Sparkle, cập nhật `appcast.xml`, tạo GitHub Release kèm
DMG, rồi push tag + appcast lên `main`. Trước khi phát hành, điền nội dung vào
mục `[Chưa phát hành]` của `CHANGELOG.md`.

Checklist đầy đủ (gate sweep từ điển, xử lý khi script chết giữa chừng, kiểm
tra sau phát hành): [docs/releasing.md](docs/releasing.md).

Yêu cầu: đang ở nhánh `main` và cây làm việc sạch; `gh` đã đăng nhập;
`NOTARY_PROFILE` (mặc định `oreokey-notary`) đã tạo bằng
`xcrun notarytool store-credentials`.

Cài đặt một lần: sinh khóa Sparkle bằng `generate_keys` (kèm trong artifact
Sparkle), dán khóa công khai vào `SUPublicEDKey` ở `app/Info.plist`; khóa riêng
nằm sẵn trong login keychain nên `release.sh` tự ký EdDSA được.

## Kiến trúc

```
core/   — Rust: engine gõ thuần (re-render + diff), spell check,
          macro, chuyển mã, config (chủ sở hữu duy nhất),
          platform macOS (CGEventTap, AX API, bơm phím, quirk)
app/    — Swift: menu bar (AppKit), Cài đặt 4 tab (SwiftUI),
          onboarding Accessibility. Không nằm trên đường đi của phím.
data/   — app-profiles.json: quirk mặc định theo bundle ID
```

Thiết kế chi tiết: `docs/superpowers/specs/2026-07-08-oreokey-design.md`.

## Báo lỗi & đóng góp

- Báo lỗi: https://github.com/OreoSolutions/oreokey/issues
- Đóng góp: xem [CONTRIBUTING.md](CONTRIBUTING.md).

## Ủng hộ

OreoKey miễn phí và mã nguồn mở. Nếu app hữu ích với bạn, có thể mời tác giả
một ly nước cam tại **[Ko-fi](https://ko-fi.com/A3S8230CZF)** ☕

## Giấy phép

Mã nguồn theo **[MIT License](LICENSE)** — miễn phí, dùng lại tự do. Giấy
phép các thư viện bên thứ ba (đều permissive, không GPL):
[THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).

Engine được viết lại từ đầu, **không sao chép mã GPL** của các bộ gõ khác.

### Nhãn hiệu

Giấy phép MIT chỉ áp dụng cho **mã nguồn**. Tên **"OreoKey"** và **logo** là
nhãn hiệu của Oreo Solutions, **không** thuộc phạm vi MIT. Nếu bạn fork hoặc
phát hành bản chỉnh sửa, vui lòng **đổi tên và logo** và không ngụ ý có liên
kết/chứng thực từ Oreo Solutions.
