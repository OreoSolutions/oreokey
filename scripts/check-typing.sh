#!/bin/bash
# Run on a clean checkout before making any release edits.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"
TEMP="$(mktemp -d)"
trap 'rm -rf "$TEMP"' EXIT
cargo test --locked
if [[ "$(uname)" == Darwin ]]; then
    cargo build --locked --lib
    (
        cd app
        # SwiftPM cannot track changes to the external Rust archive.
        BIN="$(swift build --show-bin-path)"
        rm -f "$BIN/OreoKey" "$BIN/OreoKeyPackageTests.xctest/Contents/MacOS/OreoKeyPackageTests"
        swift test --disable-automatic-resolution -Xlinker -L"$ROOT/target/debug"
    )
fi
cargo build --locked --release --bin sweep
SOURCE="${OREOKEY_VIET74K:-}"
if [[ -z "$SOURCE" ]]; then
    SOURCE="$TEMP/Viet74K.txt"
    curl -fsSL --retry 2 --max-time 60 https://raw.githubusercontent.com/duyet/vietnamese-wordlist/master/Viet74K.txt -o "$SOURCE"
fi
python3 scripts/prepare-syllables.py "$SOURCE" > "$TEMP/syllables.txt"
python3 scripts/check-sweep.py "$TEMP/syllables.txt" "$ROOT/target/release/sweep"
