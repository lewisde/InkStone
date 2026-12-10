# Building InkStone on Windows

## Requirements

- Rust 1.92 or newer (install with [rustup](https://rustup.rs)).
- MSVC Build Tools: install via the [Visual Studio Installer](https://visualstudio.microsoft.com/downloads/), selecting the "Desktop development with C++" workload (or Build Tools with the C++ components). This provides the linker used by the default MSVC Rust toolchain.

## Build and run

```bash
git clone https://github.com/lewisde/InkStone.git
cd inkstone
cargo run --release
```

The release binary is `target/release/inkstone.exe` on Windows. To open files straight away, pass them after `--`:

```bash
cargo run --release -- path/to/file.md
```

Run `inkstone.exe --help` to see the options and `inkstone.exe --version` for the version.

## Notes

- No extra system packages are needed; the CI runs on `windows-latest`, which already has the required toolchain.
