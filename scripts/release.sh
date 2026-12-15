#!/bin/bash
# Phát hành OreoKey từ máy dev: bump version → build → ký Developer ID →
# notarize → ký EdDSA (Sparkle) → cập nhật appcast → tạo GitHub Release →
# đẩy lên main. Thay cho workflow CI (ký ngay trên máy, khóa riêng không
# rời máy bạn).
#
#   ./scripts/release.sh <version>        vd: ./scripts/release.sh 0.3.0
#
# Yêu cầu:
#   - Đang ở nhánh main, cây làm việc sạch (không thay đổi chưa commit)
#   - CODESIGN_ID     — Developer ID Application (bắt buộc để ký thật)
#   - NOTARY_PROFILE  — profile notarytool (mặc định: oreokey-notary)
#   - Khóa riêng EdDSA của Sparkle nằm trong login keychain (từ generate_keys)
#   - gh đã đăng nhập (gh auth status)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION="${1:-}"
NOTARY_PROFILE="${NOTARY_PROFILE:-oreokey-notary}"
DOWNLOAD_URL="https://github.com/OreoSolutions/oreokey/releases/download/v$VERSION/OreoKey.dmg"

# --- Kiểm tra tiền đề (fail nhanh trước khi build) -------------------------
[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] \
    || { echo "❌ version phải dạng X.Y.Z (vd 0.3.0), nhận: '${VERSION}'"; exit 1; }
[[ -n "${CODESIGN_ID:-}" ]] \
    || { echo "❌ Cần đặt CODESIGN_ID (Developer ID Application) để ký bản phát hành."; exit 1; }

BRANCH="$(git rev-parse --abbrev-ref HEAD)"
[[ "$BRANCH" == "main" ]] \
    || { echo "❌ Phải phát hành từ nhánh main (đang ở '$BRANCH')."; exit 1; }
[[ -z "$(git status --porcelain)" ]] \
    || { echo "❌ Cây làm việc chưa sạch — commit/stash trước khi phát hành."; exit 1; }
# HEAD phải đúng bằng origin/main: không phát hành commit chưa đẩy hay bản cũ.
git fetch origin main --tags --quiet \
    || { echo "❌ git fetch origin thất bại — kiểm tra mạng/quyền."; exit 1; }
[[ "$(git rev-parse HEAD)" == "$(git rev-parse origin/main)" ]] \
    || { echo "❌ HEAD khác origin/main — pull/push cho đồng bộ trước khi phát hành."; exit 1; }
command -v gh >/dev/null || { echo "❌ Thiếu gh CLI."; exit 1; }
gh auth status >/dev/null 2>&1 || { echo "❌ gh chưa đăng nhập (chạy: gh auth login)."; exit 1; }

if git rev-parse -q --verify "refs/tags/v$VERSION" >/dev/null; then
    echo "❌ Tag v$VERSION đã tồn tại."; exit 1
fi
./scripts/check-typing.sh
[[ -z "$(git status --porcelain)" ]] || { echo "Kiểm tra lại thay đổi sau khi test."; exit 1; }

PUBLISHED=0
TAGGED=0
NOTES=""
on_exit() {
    local rc=$?
    [[ -n "$NOTES" ]] && rm -f "$NOTES"
    [[ $rc -eq 0 ]] && return
    echo "" >&2
    if [[ $PUBLISHED -eq 1 ]]; then
        echo "Bản phát hành đã lên main. Kiểm tra riêng website và Homebrew, giữ nguyên tag." >&2
    elif [[ $TAGGED -eq 1 ]]; then
        echo "❌ Lỗi SAU khi tạo tag v$VERSION. Khôi phục:" >&2
        echo "   gh release delete v$VERSION --cleanup-tag --yes   # nếu release đã tạo (xóa luôn tag remote)" >&2
        echo "   git push origin :refs/tags/v$VERSION              # nếu tag đã đẩy mà chưa có release" >&2
        echo "   git tag -d v$VERSION && git reset --hard origin/main   # bỏ commit release local" >&2
    else
        echo "❌ Lỗi TRƯỚC khi tạo tag — file đã bump nhưng chưa commit. Hoàn tác:" >&2
        echo "   git checkout -- app/Info.plist core/Cargo.toml Cargo.lock CHANGELOG.md appcast.xml" >&2
    fi
}
trap on_exit EXIT

echo "▶ Phát hành OreoKey v$VERSION (build $(( $(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' app/Info.plist) + 1 )))"

# --- 1. Bump version -------------------------------------------------------
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $VERSION" app/Info.plist
BUILD=$(( $(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' app/Info.plist) + 1 ))
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $BUILD" app/Info.plist
sed -i '' -E "s/^version = \".*\"/version = \"$VERSION\"/" core/Cargo.toml

# --- 2. Cuốn changelog → release notes ------------------------------------
NOTES="$(mktemp)"
python3 scripts/roll-changelog.py "$VERSION" > "$NOTES"

# --- 3. Build + ký Developer ID + notarize --------------------------------
export CODESIGN_ID NOTARY_PROFILE
./scripts/build.sh --universal
./scripts/make-dmg.sh

# --- 4. Ký EdDSA cho Sparkle (khóa riêng lấy từ keychain) -----------------
# Đường dẫn chính xác của Sparkle; find chỉ là dự phòng và loại old_dsa_scripts.
SIGN_UPDATE="app/.build/artifacts/sparkle/Sparkle/bin/sign_update"
[[ -x "$SIGN_UPDATE" ]] || SIGN_UPDATE="$(find app/.build/artifacts -type f -name sign_update \
    -path '*/bin/*' -not -path '*old_dsa_scripts*' | head -1 || true)"
[[ -n "$SIGN_UPDATE" ]] \
    || { echo "❌ Không tìm thấy sign_update (chạy 'cd app && swift package resolve')."; exit 1; }
SIG_ATTRS="$("$SIGN_UPDATE" dist/OreoKey.dmg)"
echo "  EdDSA: $SIG_ATTRS"

# --- 5. Cập nhật appcast.xml ----------------------------------------------
python3 scripts/update-appcast.py "$VERSION" "$BUILD" "$DOWNLOAD_URL" "$SIG_ATTRS" --notes-file "$NOTES"

# --- 6. Commit + tag + push tag -------------------------------------------
git add app/Info.plist core/Cargo.toml Cargo.lock CHANGELOG.md appcast.xml
git commit -m "release: $VERSION"
git tag "v$VERSION"
TAGGED=1
git push origin "v$VERSION"

# --- 7. Tạo GitHub Release (tải DMG lên TRƯỚC khi appcast lên main, tránh
#        Sparkle của người dùng gặp 404) ----------------------------------
gh release create "v$VERSION" dist/OreoKey.dmg \
    --title "OreoKey $VERSION" \
    --notes-file "$NOTES"

# --- 8. Đẩy appcast + version bump lên main -------------------------------
git push origin HEAD:main
PUBLISHED=1

# --- 9. Sync changelog sang repo website rồi đẩy lên main (Vercel tự deploy
#        theo git push). Repo website mặc định nằm cạnh repo app; đặt
#        OREOKEY_WEBSITE_DIR nếu ở chỗ khác. Lỗi ở bước này không hủy release
#        (DMG + appcast đã lên) — chỉ cảnh báo để sync tay.
WEBSITE_DIR="${OREOKEY_WEBSITE_DIR:-$ROOT/../oreokey-website}"
sync_website_changelog() {
    [[ -d "$WEBSITE_DIR/.git" ]] \
        || { echo "  ⚠ Không thấy repo website tại $WEBSITE_DIR — sync changelog thủ công."; return; }
    local branch
    branch="$(git -C "$WEBSITE_DIR" rev-parse --abbrev-ref HEAD)"
    [[ "$branch" == "main" ]] \
        || { echo "  ⚠ Repo website đang ở nhánh '$branch' (cần main) — sync changelog thủ công."; return; }
    local dirty
    dirty="$(git -C "$WEBSITE_DIR" status --porcelain)" || return 1
    [[ -z "$dirty" ]] || { echo "  ⚠ Website có thay đổi cục bộ. Bỏ qua đồng bộ."; return; }
    node "$WEBSITE_DIR/scripts/sync-changelog.mjs" "$ROOT/CHANGELOG.md" \
        || { echo "  ⚠ Chạy sync-changelog.mjs thất bại — sync changelog thủ công."; return; }
    if git -C "$WEBSITE_DIR" diff --quiet -- src/docs/changelog.md; then
        echo "  Website: changelog không đổi — bỏ qua."
        return
    fi
    # commit kèm pathspec: chỉ lấy đúng file changelog, không đụng thay đổi khác trong repo website
    git -C "$WEBSITE_DIR" commit -m "chore: sync changelog v$VERSION" -- src/docs/changelog.md \
        && git -C "$WEBSITE_DIR" push origin main \
        && echo "  Website: đã đẩy changelog v$VERSION lên main — Vercel sẽ tự deploy." \
        || echo "  ⚠ Commit/push changelog sang website thất bại — sync thủ công."
}
sync_website_changelog || echo "  ⚠ Cần đồng bộ website thủ công."

# --- 10. Cập nhật cask Homebrew (tap OreoSolutions/homebrew-tap). Lỗi ở bước
#         này cũng không hủy release — chỉ cảnh báo để sửa tay.
update_homebrew_cask() {
    local tap_dir sha
    tap_dir="$(mktemp -d)" || return 1
    sha="$(shasum -a 256 dist/OreoKey.dmg | cut -d' ' -f1)" || return 1
    git clone -q --depth 1 "https://github.com/OreoSolutions/homebrew-tap.git" "$tap_dir" \
        || { echo "  ⚠ Không clone được homebrew-tap — cập nhật cask thủ công (version $VERSION, sha256 $sha)."; return; }
    sed -i '' -e "s/^  version \".*\"/  version \"$VERSION\"/" \
              -e "s/^  sha256 \".*\"/  sha256 \"$sha\"/" "$tap_dir/Casks/oreokey.rb" || return 1
    git -C "$tap_dir" commit -qam "oreokey $VERSION" \
        && git -C "$tap_dir" push -q origin HEAD:main \
        && echo "  Homebrew: cask oreokey → $VERSION." \
        || echo "  ⚠ Đẩy cask lên homebrew-tap thất bại — cập nhật thủ công (sha256 $sha)."
    rm -rf "$tap_dir"
}
update_homebrew_cask || echo "  ⚠ Cần cập nhật Homebrew thủ công."

echo "✅ Đã phát hành OreoKey v$VERSION — DMG đã ký + notarize, appcast đã cập nhật."
