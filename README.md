# kizuki

Japanese IME

## Development

The development environment is provided by a nix flake.

```
nix develop        # or `direnv allow` to use .envrc
cargo build
cargo test
```

Nix only sees files tracked by git, so `git add` new files before entering the shell.

The shell sets `KIZUKI_MOZC_DIR` to the Mozc OSS dictionary data and the CLDR annotations pinned in
`nix/mozc-data.nix`.
Tests that need it are skipped when it is not set.

```
cargo run --release -p kizuki-cli -- dict build target/kizuki.dict
cargo run --release -p kizuki-cli -- convert target/kizuki.dict   # kana per line, `*` marks okurigana
cargo run --release -p kizuki-cli -- keys target/kizuki.dict      # key sequences per line
```

Built dictionaries are derived from the Mozc and CLDR data and are not committed.

### macOS

The macOS integration is built with the local Xcode toolchain and links the engine built in the nix shell.
`macos/build.sh` works inside or outside the shell. It bundles `target/kizuki.dict`, building it if it does not exist.

```
macos/build.sh     # builds target/macos/Kizuki.app
macos/install.sh   # installs it to ~/Library/Input Methods, registers and restarts it
```

After the first install, add Kizuki in System Settings > Keyboard > Input Sources, then log out and back in;
macOS does not launch a newly added input method until the next login. Later installs take effect immediately.

## Layout

```
crates/
  core/    input state machine and conversion engine (OS independent)
  dict/    dictionary loading and building
  ffi/     C ABI for the OS integrations
  cli/     command line tool for trying conversions and evaluation
macos/     macOS input method (InputMethodKit)
docs/
  design.md
```
