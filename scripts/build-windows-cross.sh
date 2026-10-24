#!/usr/bin/env bash
# Cross-compiles desktop/ to x86_64-pc-windows-gnu from Ubuntu 24.04 without
# rustup targets, using Ubuntu's Rust 1.85 sources and mingw-w64. This is how
# the couchlab.exe in the source release was produced; on a machine with
# rustup, `rustup target add x86_64-pc-windows-gnu` and a plain
# `cargo build --target x86_64-pc-windows-gnu` is simpler.
#
#   sudo apt install rustc-1.85 cargo-1.85 rust-1.85-src mingw-w64 [wine]
#   scripts/build-windows-cross.sh [--test]     # --test runs the suite under Wine
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
WORK=${WORK:-$ROOT/target-windows}
mkdir -p "$WORK"

# Ubuntu's rust-src omits std's Windows-only dependency; restore it in a copy.
if [ ! -d "$WORK/library" ]; then
  cp -rL /usr/lib/rust-1.85/lib/rustlib/src/rust/library "$WORK/library"
  printf '\n[target.%s.dependencies.windows-targets]\npath = "../windows_targets"\n' "'cfg(windows)'" \
    >> "$WORK/library/std/Cargo.toml"
fi

# rsbegin.o/rsend.o normally ship with the target's std; build them and let a
# linker wrapper substitute their paths.
for f in rsbegin rsend; do
  [ -f "$WORK/$f.o" ] || RUSTC_BOOTSTRAP=1 rustc-1.85 --target x86_64-pc-windows-gnu --emit=obj \
    -C panic=abort -O --crate-type=lib -o "$WORK/$f.o" "$WORK/library/rtstartup/$f.rs"
done
cat > "$WORK/linker.sh" <<WRAP
#!/bin/sh
for a in "\$@"; do
  case "\$a" in
    rsbegin.o) set -- "\$@" "$WORK/rsbegin.o" ;;
    rsend.o) set -- "\$@" "$WORK/rsend.o" ;;
    *) set -- "\$@" "\$a" ;;
  esac
  shift
done
exec x86_64-w64-mingw32-gcc "\$@"
WRAP
chmod +x "$WORK/linker.sh"

# Keep build-machine paths out of the executable's panic messages.
REMAP="--remap-path-prefix=$WORK/library=rust/library --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}/registry/src=crates --remap-path-prefix=$ROOT=couchlab"
export RUSTFLAGS="${RUSTFLAGS:-} $REMAP"
export __CARGO_TESTS_ONLY_SRC_ROOT="$WORK/library" RUSTC=rustc-1.85 RUSTC_BOOTSTRAP=1 \
  CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="$WORK/linker.sh" CARGO_TARGET_DIR="$WORK/target"
cd "$ROOT/desktop"
if [ "${1:-}" = "--test" ]; then
  CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER=wine cargo-1.85 test --release \
    -Zbuild-std=std,panic_abort,test --target x86_64-pc-windows-gnu
else
  cargo-1.85 build --release -Zbuild-std=std,panic_abort --target x86_64-pc-windows-gnu --bin couchlab
  echo "built $WORK/target/x86_64-pc-windows-gnu/release/couchlab.exe"
fi
