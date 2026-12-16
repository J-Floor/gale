#!/usr/bin/env bash
# Builds the lean CLI binary (without the optional LSP/tokio feature) for one
# platform, the same way locally and in .github/workflows/native-dist.yml, so a
# consumer can check a local build against the released digest:
#
#   scripts/build-dist.sh <linux-x64|linux-arm64|darwin-arm64|darwin-x64|win32-x64> [out-dir]
#
# The toolchain comes from rust-toolchain.toml. Paths are remapped and symbols
# are stripped, so the bytes do not depend on where the checkout or cargo home
# lives. Prints the J-OS pin row JSON for the built binary.
set -euo pipefail

platform="${1:?usage: build-dist.sh <platform> [out-dir]}"
root="$(cd "$(dirname "$0")/.." && pwd)"
out="$(mkdir -p "${2:-$root/dist}" && cd "${2:-$root/dist}" && pwd)"

case "$platform" in
  linux-x64)    asset=gale-linux-amd64;       bin=gale ;;
  linux-arm64)  asset=gale-linux-arm64;       bin=gale ;;
  darwin-arm64) asset=gale-darwin-arm64;      bin=gale ;;
  darwin-x64)   asset=gale-darwin-amd64;      bin=gale ;;
  win32-x64)    asset=gale-windows-amd64.exe; bin=gale.exe ;;
  *) echo "build-dist.sh: no build for platform $platform" >&2; exit 2 ;;
esac

if command -v python3 >/dev/null 2>&1; then
  PY=python3
else
  PY=python
fi

cd "$root"
target_dir="$(cargo metadata --format-version 1 --no-deps --locked | "$PY" -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')"

export CARGO_PROFILE_RELEASE_STRIP=symbols
export RUSTFLAGS="--remap-path-prefix=$root=/build --remap-path-prefix=$target_dir=/target --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo"

if [ -n "${RUST_TARGET:-}" ]; then
  cargo build --release --locked --no-default-features --target "$RUST_TARGET"
  artifact="$target_dir/$RUST_TARGET/release/$bin"
else
  cargo build --release --locked --no-default-features
  artifact="$target_dir/release/$bin"
fi

dest="$out/$asset"
cp "$artifact" "$dest"
if [ "$bin" = "gale" ]; then
  chmod 0755 "$dest"
fi

sha="$("$PY" -c 'import hashlib,sys; print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$dest")"
"$PY" -c 'import json,sys; print(json.dumps({"asset": sys.argv[1], "sha256": sys.argv[2]}, indent="\t"))' "$asset" "$sha"
