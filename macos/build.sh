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

app=target/macos/Kizuki.app
macos/bundle.sh target/release/libkizuki_ffi.a "$dict" "$app"
echo "built $app"
