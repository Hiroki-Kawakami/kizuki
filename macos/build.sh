#!/bin/bash
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Hiroki Kawakami
#
# Builds target/macos/Kizuki.app with the local Xcode toolchain.
set -euo pipefail
cd "$(dirname "$0")/.."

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
    -o "$app/Contents/MacOS/Kizuki" \
    macos/Sources/*.swift

cp macos/Info.plist "$app/Contents/Info.plist"
$xcrun --sdk macosx swift macos/icon.swift "$app/Contents/Resources"

/usr/bin/codesign --force --sign - "$app"
echo "built $app"
