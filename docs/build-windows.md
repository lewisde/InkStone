# Building Slate on Windows

## Requirements

- Rust 1.92 or newer (install with [rustup](https://rustup.rs)).
- MSVC Build Tools: install via the [Visual Studio Installer](https://visualstudio.microsoft.com/downloads/), selecting the "Desktop development with C++" workload (or Build Tools with the C++ components). This provides the linker used by the default MSVC Rust toolchain.

## Build and run

```bash
git clone https://github.com/lewisde/slate.git
cd slate
cargo run --release
```

The release binary is `target/release/slate.exe` on Windows. To open files straight away, pass them after `--`:

```bash
cargo run --release -- path/to/file.md
```

Run `slate.exe --help` to see the options and `slate.exe --version` for the version.

## Notes

- No extra system packages are needed; the CI runs on `windows-latest`, which already has the required toolchain.
