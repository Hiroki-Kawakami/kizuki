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
