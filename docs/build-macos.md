# Building InkStone on macOS

## Requirements

- Rust 1.92 or newer (install with [rustup](https://rustup.rs)).
- Xcode Command Line Tools: run `xcode-select --install`.

## Build and run

```bash
git clone https://github.com/lewisde/InkStone.git
cd inkstone
cargo run --release
```

The release binary is `target/release/inkstone`. To open files straight away, pass them after `--`:

```bash
cargo run --release -- path/to/file.md
```

Run `inkstone --help` to see the options and `inkstone --version` for the version.

## Notes

- The macOS toolchain (clang/lld from the Command Line Tools) is used for linking.
- No extra system packages are needed; the CI runs on `macos-latest`, which already has the required toolchain.
