# Installing Vili 0.1.0-alpha.3

Vili is an independent compiler for the Odin programming language, written in Rust. It is **alpha software**: it supports a subset of Odin, and it is not the official Odin compiler. Read [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md) before relying on it.

## Requirements

- A Mac with Apple Silicon (arm64). Intel Macs, Linux and Windows are not supported.
- macOS 11 or later.
- **Apple's Command Line Tools for Xcode.** Vili generates machine code itself, but links executables with `clang`, which runs Apple's linker and signs the result. Without the Command Line Tools, `vili check` works but `vili build`, `vili run` and `vili test` fail at the link step.
  - Check whether they are installed: `xcode-select -p` prints a path, and `clang --version` works.
  - Install them with `xcode-select --install`, or install Xcode.

## Install from the release archive

Download `vili-0.1.0-alpha.3-arm64-macos.tar.gz` and `SHA256SUMS` from the [v0.1.0-alpha.3 release](https://github.com/Belligerently/vili/releases/tag/v0.1.0-alpha.3). The archive contains:

| Path | Contents |
|---|---|
| `bin/vili` | the compiler (native backend only; no LLVM or Cranelift code generator) |
| `lib/vili/odin/` | the Odin `base` and `core` library collections of Odin `dev-2026-12`, unmodified, with their licences |
| `share/doc/vili/` | these documents and the third-party notices |
| `LICENSE`, `NOTICE` | Vili's licence (Apache-2.0) and notice |

1. Check the archive against the published checksum:
   ```bash
   shasum -a 256 -c SHA256SUMS --ignore-missing
   ```
2. Unpack it wherever you like, for example in `~/.local`:
   ```bash
   tar -xzf vili-0.1.0-alpha.3-arm64-macos.tar.gz -C ~/.local
   ```
3. Put its `bin` directory on your `PATH`, for example in `~/.zshrc`:
   ```bash
   export PATH="$HOME/.local/vili-0.1.0-alpha.3-arm64-macos/bin:$PATH"
   ```
4. Check the installation:
   ```bash
   vili --version
   ```

Keep `bin/` and `lib/` together: `vili` finds the Odin libraries at `../lib/vili/odin` relative to its own executable. A symbolic link to `bin/vili` (for example in `/usr/local/bin` or `~/bin`) works too, because the link is resolved first. To use a different Odin library tree, for example a full Odin `dev-2026-12` checkout with `vendor/`, set `ODIN_ROOT` to the directory that contains `base/` and `core/`.

The release executable is not notarized by Apple. If macOS refuses to run a `vili` you downloaded with a browser, you can remove the download quarantine from the unpacked directory yourself (`xattr -dr com.apple.quarantine <directory>`), or build Vili from source.

## A first program

```odin
package main

import "core:fmt"

main :: proc() {
	fmt.println("Hellope!")
}
```

```bash
vili run hello.odin          # build and run
vili build hello.odin        # writes ./hello
vili check hello.odin        # type-check only
vili test my_package/        # run the package's @(test) procedures
vili --help
```

## Build from source

Requirements: Rust 1.97 or later (stable), the Command Line Tools, and a copy of the Odin `dev-2026-12` sources (`base/` and `core/`) for `ODIN_ROOT`.

```bash
cargo build --release --locked -p vili --no-default-features --features native
ODIN_ROOT=/path/to/odin-dev-2026-12 ./target/release/vili run hello.odin
```

`release/build.sh` builds and stages the release archive the same way, twice, and checks that the two builds are identical.

## Uninstall

Delete the unpacked directory and remove it from your `PATH`. Vili writes nothing else to your system. It does not keep caches, settings or other state.
