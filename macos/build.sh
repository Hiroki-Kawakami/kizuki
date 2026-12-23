#!/bin/bash
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Hiroki Kawakami
#
# Builds target/macos/Kizuki.app: the engine with cargo from the nix shell, the rest with the local
# Xcode toolchain. Generates target/kizuki.dict if it does not exist.
set -euo pipefail
cd "$(dirname "$0")/.."

in_nix() {
    if [ -n "${IN_NIX_SHELL:-}" ]; then "$@"; else nix develop -c "$@"; fi
}

dict=target/kizuki.dict
in_nix cargo build --release -p kizuki-ffi
[ -f "$dict" ] || in_nix cargo run --release -p kizuki-cli -- dict build "$dict"

# The nix shell points these at its own SDK and shadows xcrun.
unset DEVELOPER_DIR SDKROOT
xcrun=/usr/bin/xcrun

out=target/macos
app=$out/Kizuki.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

$xcrun --sdk macosx swiftc -O \
    -target "$(uname -m)-apple-macosx14.0" \
    -module-name Kizuki \
    -import-objc-header crates/ffi/include/kizuki.h \
    -o "$app/Contents/MacOS/Kizuki" \
    macos/Sources/*.swift target/release/libkizuki_ffi.a

cp macos/Info.plist "$app/Contents/Info.plist"
cp macos/InfoPlist.strings "$app/Contents/Resources/InfoPlist.strings"
cp "$dict" "$app/Contents/Resources/kizuki.dict"
$xcrun --sdk macosx swift macos/icon.swift "$app/Contents/Resources"

/usr/bin/codesign --force --sign - "$app"
echo "built $app"
