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

The shell sets `KIZUKI_MOZC_DIR` to the Mozc OSS dictionary data pinned in `nix/mozc-data.nix`.
Tests that need it are skipped when it is not set.

```
cargo run --release -p kizuki-cli -- dict build target/kizuki.dict
cargo run --release -p kizuki-cli -- convert target/kizuki.dict   # kana per line, `*` marks okurigana
cargo run --release -p kizuki-cli -- keys target/kizuki.dict      # key sequences per line
```

Built dictionaries are derived from the Mozc data and are not committed.

The macOS integration is built with the local Xcode toolchain, outside the nix shell.

## Layout

```
crates/
  core/    input state machine and conversion engine (OS independent)
  dict/    dictionary loading and building
  ffi/     C ABI for the OS integrations
  cli/     command line tool for trying conversions and evaluation
docs/
  design.md
```
