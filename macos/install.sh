#!/bin/bash
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Hiroki Kawakami
#
# Installs target/macos/Kizuki.app for the current user and restarts it.
set -euo pipefail
cd "$(dirname "$0")/.."

src=target/macos/Kizuki.app
dst="$HOME/Library/Input Methods/Kizuki.app"
[ -d "$src" ] || { echo "$src not found; run macos/build.sh first" >&2; exit 1; }

rm -rf "$dst"
/usr/bin/ditto "$src" "$dst"
"$dst/Contents/MacOS/Kizuki" register
# The system launches it again on the next input.
/usr/bin/pkill -x Kizuki || true
echo "installed $dst"
