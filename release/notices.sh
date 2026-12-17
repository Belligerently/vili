#!/bin/bash
# Print THIRD-PARTY-NOTICES.txt for the native-only `vili` executable (M5.5): every crate
# linked into it, with the licence texts shipped in that crate's own package, and the Rust
# standard library. Reads the crates from Cargo's local registry; prints no local paths.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
# The crates.io registry's source directory (index.crates.io-*; the first one if there are
# several, which is checked per crate below).
REG="$(ls -d "$HOME"/.cargo/registry/src/index.crates.io-*/ 2>/dev/null | head -1)"
[ -n "$REG" ] || { echo "no crates.io registry sources in ~/.cargo/registry/src" >&2; exit 1; }
SYSROOT="$(rustc --print sysroot)"

cat <<'EOF'
THIRD-PARTY NOTICES FOR THE VILI EXECUTABLE (bin/vili)

The vili executable is a native-only build: it contains Vili's own code and the Rust
crates listed below, compiled by rustc together with the Rust standard library. It contains
no LLVM or Cranelift code generator and no code copied from the official Odin compiler. (The
Rust standard library includes the compiler_builtins crate, Rust implementations of the
low-level routines of LLVM's compiler-rt; it is covered by the standard library's notice
below.) Each component is distributed under its own licence, reproduced below.

Vili is an independent reimplementation; it is not the official Odin compiler. To behave
as the official compiler does, parts of Vili reimplement in Rust behaviour studied in the
official compiler's C++ source (https://github.com/odin-lang/Odin, dev-2026-12, 709b1cf):
the language rules, type layout, calling conventions, run-time data layouts and the
wording of diagnostics. That source is under the zlib licence, Copyright (c) 2016-2025
Ginger Bill, reproduced in lib/vili/odin/LICENSE. docs/PROVENANCE.md in the Vili
repository lists each reimplemented behaviour and where it was studied.

The Odin libraries in lib/vili/odin are not part of the vili executable. They are upstream
Odin's base and core collections, unmodified, under their own licences: see
lib/vili/odin/LICENSE and lib/vili/odin/PROVENANCE.txt. Programs that Vili compiles include
code from those libraries (base:runtime and the packages they import), as programs compiled
by the official Odin compiler do.

EOF
echo "== Components"
echo
cargo tree -p vili --no-default-features --features native -e normal --prefix none --locked \
  | sed 's/ (.*//' | sort -u | grep -vE '^(vili|oir|codegen_native) ' | while read -r name ver; do
    lic="$(sed -n 's/^license = "\(.*\)"/\1/p' "$REG/$name-${ver#v}/Cargo.toml" | head -1)"
    echo "  $name ${ver#v}: $lic"
  done
echo "  Rust standard library ($(rustc -V | cut -d' ' -f2)): MIT OR Apache-2.0"
echo
cargo tree -p vili --no-default-features --features native -e normal --prefix none --locked \
  | sed 's/ (.*//' | sort -u | grep -vE '^(vili|oir|codegen_native) ' | while read -r name ver; do
    dir="$REG/$name-${ver#v}"
    echo "================================================================================"
    echo "$name ${ver#v}"
    echo "================================================================================"
    found=0
    for f in "$dir"/LICENSE "$dir"/LICENSE-MIT "$dir"/LICENSE-APACHE "$dir"/UNLICENSE "$dir"/COPYING "$dir"/LICENSE.md "$dir"/LICENSE-ZLIB; do
      [ -f "$f" ] || continue
      found=1
      echo "--- $(basename "$f")"
      cat "$f"
      echo
    done
    [ "$found" = 1 ] || { echo "no licence file found in $name ${ver#v}" >&2; exit 1; }
  done
echo "================================================================================"
echo "Rust standard library (MIT OR Apache-2.0); copyright notices: https://github.com/rust-lang/rust/blob/master/COPYRIGHT"
echo "================================================================================"
echo "--- MIT"
cat "$SYSROOT/share/doc/rust/licenses/MIT.txt"
echo
echo "--- Apache-2.0"
cat "$SYSROOT/share/doc/rust/licenses/Apache-2.0.txt"
