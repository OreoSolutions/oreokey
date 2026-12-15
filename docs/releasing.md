# Quy trình phát hành

Chạy `scripts/release.sh` tại máy dev. Script tự kiểm tra trước khi đổi
phiên bản. Vẫn cần kiểm tra gõ thực tế theo [checklist](testing-checklist.md).

## 1. Trước khi phát hành

Chạy độc lập bằng `./scripts/check-typing.sh`. Lệnh chạy test Rust, test
Swift trên macOS và đối chiếu 18 tổ hợp gồm ba mức chính tả, hai kiểu đặt
dấu và 0–2 lần Backspace. Mỗi tổ hợp gồm cả Telex và VNI.

- Script tải [Viet74K](https://github.com/duyet/vietnamese-wordlist) vào
  thư mục tạm và kiểm tra SHA-256. Để dùng bản có sẵn, đặt
  `OREOKEY_VIET74K=/đường/dẫn/Viet74K.txt`. Dữ liệu chỉ dùng để kiểm thử.
- `scripts/prepare-syllables.py` tạo 9.061 mục. 8.844 mục dựng lại được,
  8.803 có ít nhất một cách gõ. 81.089 biến thể được sinh mỗi tổ hợp.
- `scripts/check-sweep.py` so SHA-256 danh sách đầu vào với mốc 0.10.1 và so
  số ca bỏ qua, số lỗi, SHA-256 toàn bộ JSONL với
  `core/tests/fixtures/sweep-v0.10.1.txt`. Thay đổi dù chỉ sửa được một
  lỗi cũng cần xem lại tập khác biệt rồi mới cập nhật mốc.
- Mốc gõ thẳng mức Thường có 1.800 sai khác. Các câu mẫu có kết quả
  định sẵn trong unit test độc lập với bộ sinh biến thể.

Để kiểm tra chi tiết một tổ hợp, chạy các lệnh sau. Dùng thư mục mới
vì `sweep` từ chối ghi đè và trả lỗi nếu không có ca nào thực sự chạy.

```bash
work=$(mktemp -d)
python3 scripts/prepare-syllables.py "$OREOKEY_VIET74K" > "$work/words.txt"
cargo build --release --locked --bin sweep
target/release/sweep "$work/words.txt" --mode standard --method both \
    --manifest "$work/cases.tsv" --out "$work/failures.jsonl"
```

So hai bản bằng `comm -13` sau khi sắp xếp các dòng JSONL của từng bản.
Thêm `--modern` để thử đặt dấu kiểu mới. `--backspace N` gõ xong, xóa N ký tự rồi gõ lại chúng (chỉ biến thể gõ thẳng
đã đúng và có N ký tự cuối là chữ ASCII trơn; số bị bỏ qua ở
`backspace_skipped`). Mỗi lỗi kèm `why`: `untracked` (engine mất dấu từ sau
khi xóa — gõ tắt, phím dấu sau đó sẽ sai), `screen` (gõ lại ra sai chữ),
`replace` (Replace không khớp màn hình). Trong `keys`, `<` là Backspace.
Mốc tham khảo `--backspace 1`, từ điển đầy đủ, mức Thường: 1.396 lỗi kiểu
cũ / 172 kiểu mới, đều là `untracked` trên nửa từ không dựng lại được (kiểu
cũ "toá", "đoá"; từ mượn oo như "boó").

Điền `CHANGELOG.md` mục `## [Chưa phát hành]`, theo Keep a Changelog
(`### Đã thêm` / `### Đã đổi` / `### Đã sửa`). Viết cho người dùng: hiện
tượng họ thấy → giờ ra sao → ví dụ phím gõ. `roll-changelog.py` sẽ cuốn
mục này thành `[X.Y.Z] - ngày` và dùng làm release notes trên GitHub lẫn
trong cửa sổ Sparkle, nên nội dung phải tự đứng được.

Chọn số phiên bản theo SemVer: chỉ sửa lỗi → tăng patch (0.7.4 → 0.7.5);
thêm tính năng → tăng minor.

## 2. Phát hành

```bash
CODESIGN_ID="<SHA-1 của cert>" ./scripts/release.sh 0.7.5
```

Nên đặt `CODESIGN_ID` bằng **mã băm SHA-1** của chứng chỉ (lấy bằng
`security find-identity -v -p codesigning`) thay vì tên: khi keychain có hai
cert cùng tên (vd cert cũ chưa hết hạn + cert mới), tên gây lỗi
"ambiguous", còn mã băm luôn chọn đúng một cert.

Script tự làm theo thứ tự, dừng ngay nếu lỗi:

1. Kiểm tra tiền đề: nhánh `main`, cây sạch, `HEAD == origin/main` (sau
   `git fetch`), tag chưa tồn tại, `gh` đã đăng nhập, có `CODESIGN_ID`. Chạy `scripts/check-typing.sh`.
2. Bump version: `CFBundleShortVersionString` + tăng `CFBundleVersion` trong
   `app/Info.plist`, `version` trong `core/Cargo.toml` (Cargo.lock theo).
3. Cuốn changelog (`scripts/roll-changelog.py`) → release notes.
4. `scripts/build.sh --universal` → `scripts/make-dmg.sh`: build, ký
   Developer ID, notarize (`NOTARY_PROFILE`, mặc định `oreokey-notary`),
   staple, đóng DMG vào `dist/OreoKey.dmg`.
5. Ký EdDSA cho Sparkle bằng `sign_update` (khóa riêng trong login keychain).
6. Chèn `<item>` mới vào `appcast.xml` (`scripts/update-appcast.py`).
7. Commit `release: X.Y.Z` gồm Info.plist, Cargo.toml, Cargo.lock,
   CHANGELOG.md, appcast.xml; tag `vX.Y.Z`; push tag.
8. Tạo GitHub Release kèm DMG — **trước** khi appcast lên `main`, để Sparkle
   của người dùng không gặp 404.
9. Push `main`.
10. Sync changelog sang repo website (`../oreokey-website`, hoặc
    `OREOKEY_WEBSITE_DIR`) và push — Vercel tự deploy. Lỗi ở bước này chỉ
    cảnh báo, không hủy release.

### Khôi phục khi script chết giữa chừng

Kiểm tra trạng thái trên remote trước khi khôi phục.

- **Chết trước khi tag** (bước 1-6: cây không sạch, build/notarize/ký lỗi,
  changelog trống...): chưa có gì lên remote, nhưng Info.plist, Cargo.toml,
  CHANGELOG.md, appcast.xml có thể đã bị sửa dở. Hoàn tác bằng
  `git checkout -- app/Info.plist core/Cargo.toml Cargo.lock CHANGELOG.md appcast.xml`
  (cây không sạch thì script dừng ngay từ đầu, chưa sửa gì), sửa nguyên nhân
  rồi chạy lại.
- **Chết sau khi tag và trước khi đẩy main** (bước 7–9): nếu GitHub Release đã tạo, xóa cả
  release lẫn tag remote bằng `gh release delete vX.Y.Z --cleanup-tag --yes`;
  nếu chưa có release thì `git push origin :refs/tags/vX.Y.Z`. Sau đó
  `git tag -d vX.Y.Z && git reset --hard origin/main`, sửa nguyên nhân rồi
  chạy lại. `roll-changelog.py` idempotent nên chạy lại không tạo mục
  changelog trùng.

- **Đã đẩy main**. Giữ nguyên tag và GitHub Release. Nếu đồng bộ website
  hoặc Homebrew bị lỗi, chỉ chạy lại phần đồng bộ còn thiếu.

## 3. Sau khi phát hành

- Mở `https://raw.githubusercontent.com/OreoSolutions/oreokey/main/appcast.xml`
  — item mới có `sparkle:shortVersionString` đúng, `enclosure url` trỏ tới
  release vừa tạo, `length` khớp kích cỡ DMG.
- Trên một máy đang chạy bản cũ: dòng phiên bản ở chân sidebar **Cài đặt**
  (bấm để kiểm tra bản mới) phải thấy bản
  mới, changelog hiển thị đúng định dạng (đậm, mã), cài xong app khởi động
  lại được và **vẫn còn quyền Accessibility** (bản ký Developer ID giữ
  được quyền; bản ad-hoc thì không — xem README).
- Gõ thử đúng các ca trong changelog trên app đã cài (không phải bản dev).
- Đóng issue liên quan trên GitHub, dẫn link release.
