#!/bin/bash
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Hiroki Kawakami
#
# Assembles the app from a built engine and dictionary with the local Xcode toolchain.
# usage: bundle.sh <libkizuki_ffi.a> <kizuki.dict> <output .app>
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
engine=$1
dict=$2
app=$3

# The nix shell points these at its own SDK and shadows xcrun.
unset DEVELOPER_DIR SDKROOT
xcrun=/usr/bin/xcrun

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

$xcrun --sdk macosx swiftc -O \
    -target "$(uname -m)-apple-macosx14.0" \
    -module-name Kizuki \
    -import-objc-header "$root/crates/ffi/include/kizuki.h" \
    -o "$app/Contents/MacOS/Kizuki" \
    "$root"/macos/Sources/*.swift "$engine"

cp "$root/macos/Info.plist" "$app/Contents/Info.plist"
cp "$root/macos/InfoPlist.strings" "$app/Contents/Resources/InfoPlist.strings"
cp "$dict" "$app/Contents/Resources/kizuki.dict"
$xcrun --sdk macosx swift "$root/macos/icon.swift" "$app/Contents/Resources"

/usr/bin/codesign --force --sign - "$app"
