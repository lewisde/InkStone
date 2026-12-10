# Building InkStone on Linux

InkStone builds on Linux with Cargo. The CI (`.github/workflows/ci.yml`) installs the same system packages, so this list matches that workflow.

## Requirements

- Rust 1.92 or newer (install with [rustup](https://rustup.rs)).
- System packages for the GPUI renderer dependencies.

## Install system packages (Debian/Ubuntu)

```bash
sudo apt-get update
sudo apt-get install -y \
  build-essential \
  pkg-config \
  libfontconfig1-dev \
  libxcb-render0-dev \
  libxcb-shape0-dev \
  libxcb-xfixes0-dev \
  libxkbcommon-dev \
  libxkbcommon-x11-dev \
  libwayland-dev \
  libvulkan-dev \
  vulkan-tools
```

## Arch-based (Arch, CachyOS, EndeavourOS, Manjaro)

```bash
sudo pacman -S --needed base-devel vulkan-icd-loader libxkbcommon libxkbcommon-x11 wayland fontconfig openssl
```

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

- Wayland and X11 sessions are supported.
- A working Vulkan driver is required at runtime. Check with `vulkaninfo --summary`. On Arch, the driver packages are `vulkan-radeon`, `vulkan-intel`, and `nvidia-utils`. Also check that `VK_LOADER_DRIVERS_SELECT` isn't set to a filter that hides your GPU's driver.
