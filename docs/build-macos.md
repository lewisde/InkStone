# Building Slate on macOS

## Requirements

- Rust 1.92 or newer (install with [rustup](https://rustup.rs)).
- Xcode Command Line Tools: run `xcode-select --install`.

## Build and run

```bash
git clone https://github.com/lewisde/slate.git
cd slate
cargo run --release
```

The release binary is `target/release/slate`. To open files straight away, pass them after `--`:

```bash
cargo run --release -- path/to/file.md
```

Run `slate --help` to see the options and `slate --version` for the version.

## Notes

- The macOS toolchain (clang/lld from the Command Line Tools) is used for linking.
- No extra system packages are needed; the CI runs on `macos-latest`, which already has the required toolchain.
