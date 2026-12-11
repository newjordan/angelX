#!/usr/bin/env bash
set -euo pipefail

usage() { echo "usage: build-delve-cartridge.sh MANIFEST linux-x86_64|linux-arm64|macos-arm64 OUT_DIR" >&2; exit 2; }
[ $# -eq 3 ] || usage
manifest="$1"
target="$2"
out="$3"
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd -P)"
glibc_floor=2.31
macos_floor=13.0
case "$target" in
  linux-x86_64) triple=x86_64-unknown-linux-gnu ;;
  linux-arm64) triple=aarch64-unknown-linux-gnu ;;
  macos-arm64) triple=aarch64-apple-darwin ;;
  *) usage ;;
esac
case "$target" in
  linux-*) [ "$(uname -s)" = Linux ] || { echo "build-delve-cartridge: $target builds on Linux" >&2; exit 2; } ;;
  macos-*) [ "$(uname -s)" = Darwin ] || { echo "build-delve-cartridge: $target builds on macOS" >&2; exit 2; } ;;
esac

[ -f "$manifest" ] || { echo "build-delve-cartridge: no manifest at $manifest" >&2; exit 2; }
release_field() { python3 -c 'import json,sys; m=json.load(open(sys.argv[1])); v=m
for k in sys.argv[2].split("."): v=v[k]
print(v)' "$manifest" "$1"; }
source_sha=$(release_field source.cockpit_source_sha256)
resource_sha=$(release_field entries_manifest_sha256)
commit=$(release_field source.commit)
tree=$(release_field source.tree)
[ "$(git -C "$root" rev-parse 'HEAD^{tree}')" = "$tree" ] || {
  echo "build-delve-cartridge: this checkout is not the manifest's tree $tree (commit $commit)" >&2; exit 1; }
bash "$root/scripts/check/cockpit-source-digest.sh" >/dev/null

channel=$(awk -F'"' '/^channel[[:space:]]*=/{print $2; exit}' "$root/rust-toolchain.toml")
host_triple=$(rustc -vV 2>/dev/null | awk '/^host:/{print $2}' || true)
[ -n "$host_triple" ] || host_triple=$( [ "$(uname -s)" = Darwin ] && echo aarch64-apple-darwin || echo "$(uname -m)-unknown-linux-gnu")
toolchain_bin="$HOME/.rustup/toolchains/$channel-$host_triple/bin"
[ -x "$toolchain_bin/cargo" ] || { echo "build-delve-cartridge: Rust $channel is not installed (rustup toolchain install $channel)" >&2; exit 1; }
[ -d "$HOME/.rustup/toolchains/$channel-$host_triple/lib/rustlib/$triple" ] || {
  echo "build-delve-cartridge: Rust $channel lacks $triple (rustup target add $triple --toolchain $channel)" >&2; exit 1; }
export PATH="$toolchain_bin:$PATH"
export RUSTC="$toolchain_bin/rustc"
export RUSTUP_AUTO_INSTALL=0
export ANGEL_BUILD_SOURCE_SHA256="$source_sha"
export ANGEL_BUILD_RESOURCE_SHA256="$resource_sha"
export ANGEL_BUILD_RUSTC="$("$RUSTC" -vV)"
export ANGEL_BUILD_PROFILE=release

case "$HOME$root" in *" "*) echo "build-delve-cartridge: the home folder and checkout paths must not hold spaces" >&2; exit 1 ;; esac
maps=("$HOME=~")
[ -n "${CARGO_HOME:-}" ] && maps+=("$CARGO_HOME=~/.cargo")
[ -n "${RUSTUP_HOME:-}" ] && maps+=("$RUSTUP_HOME=~/.rustup")
maps+=("$root=/angelX")
for map in "${maps[@]}"; do
  RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }--remap-path-prefix=$map"
  CFLAGS="${CFLAGS:+$CFLAGS }-ffile-prefix-map=$map"
  CXXFLAGS="${CXXFLAGS:+$CXXFLAGS }-ffile-prefix-map=$map"
done
export RUSTFLAGS CFLAGS CXXFLAGS
export ANGEL_PORTABLE_BUILD=1
export ANGEL_DELVE_WEB=1

empty_cartridges=$(mktemp -d)
trap 'rm -rf "$empty_cartridges"' EXIT
export ANGEL_CARTRIDGES="$empty_cartridges"

cargo_args=(--locked --release --no-default-features --features glass,delve --bin angel)
cd "$root/cockpit"
case "$target" in
  linux-*)
    command -v zig >/dev/null && command -v cargo-zigbuild >/dev/null || {
      echo "build-delve-cartridge: Linux targets need zig and cargo-zigbuild on PATH" >&2; exit 1; }
    cargo zigbuild "${cargo_args[@]}" --target "$triple.$glibc_floor"
    ;;
  macos-*)
    MACOSX_DEPLOYMENT_TARGET="$macos_floor" cargo build "${cargo_args[@]}" --target "$triple"
    ;;
esac

system_args=(--locked --release --manifest-path "$root/crates/Cargo.toml" -p angel-delve-system)
case "$target" in
  linux-*) CARGO_TARGET_DIR="$root/cockpit/target" cargo zigbuild "${system_args[@]}" --target "$triple.$glibc_floor" ;;
  macos-*) CARGO_TARGET_DIR="$root/cockpit/target" MACOSX_DEPLOYMENT_TARGET="$macos_floor" cargo build "${system_args[@]}" --target "$triple" ;;
esac

built="$root/cockpit/target/$triple/release"
mkdir -p "$out"
declare -A map_out=(
  [angel]=angel-delve
  [angel-delve-system]=angel-delve-system
)
for src_name in angel angel-delve-system; do
  dst_name="${map_out[$src_name]}"
  [ -x "$built/$src_name" ] || { echo "build-delve-cartridge: missing $built/$src_name" >&2; exit 1; }
  if LC_ALL=C grep -aqF "$HOME/.angelX/cartridges/" "$built/$src_name"; then
    echo "build-delve-cartridge: $src_name carries a cartridge from $HOME/.angelX/cartridges; refusing to package it" >&2
    exit 1
  fi
  for folder in "$HOME" "${CARGO_HOME:-$HOME}" "${RUSTUP_HOME:-$HOME}" "$root"; do
    if LC_ALL=C grep -aqF "$folder/" "$built/$src_name"; then
      echo "build-delve-cartridge: $src_name carries the build path $folder; refusing to package it" >&2
      exit 1
    fi
  done
  cp -f "$built/$src_name" "$out/$dst_name"
done

floor=""
case "$target" in
  linux-*)
    for name in angel-delve angel-delve-system; do
      need=$(objdump -T "$out/$name" | grep -o 'GLIBC_[0-9][0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -1)
      if [ "$(printf '%s\n%s\n' "$need" "$glibc_floor" | sort -V | tail -1)" != "$glibc_floor" ]; then
        echo "build-delve-cartridge: $name needs glibc $need, above the $glibc_floor floor" >&2
        exit 1
      fi
    done
    floor="glibc $glibc_floor"
    ;;
  macos-*) floor="macOS $macos_floor" ;;
esac

if [ "$triple" = "$host_triple" ]; then
  reported=$("$out/angel-delve" --build-info --json | python3 -c 'import json,sys; b=json.load(sys.stdin); print(b["cockpit_source_sha256"], b["resources"]["sha256"])')
  [ "$reported" = "$source_sha $resource_sha" ] || {
    echo "build-delve-cartridge: binary reports $reported, expected $source_sha $resource_sha" >&2; exit 1; }
fi

sha() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | awk '{print $1}'; }
version=$(release_field version)
python3 - "$out/build.json" <<PY
import json, sys
json.dump({
    "schema": "angelX-delve-cartridge-build/v1",
    "version": "$version",
    "target": "$target",
    "rust_target": "$triple",
    "runs_on": "$floor",
    "commit": "$commit",
    "cockpit_source_sha256": "$source_sha",
    "resources_sha256": "$resource_sha",
    "rustc": """$ANGEL_BUILD_RUSTC""".splitlines()[0],
    "features": "glass,delve (Delve game cartridge; no video decoding)",
    "glass": True,
    "delve": True,
    "binaries": {
        "angel-delve": "$(sha "$out/angel-delve")",
        "angel-delve-system": "$(sha "$out/angel-delve-system")",
    },
}, open(sys.argv[1], "w"), indent=2)
open(sys.argv[1], "a").write("\n")
PY
echo "build-delve-cartridge: $target $version ($floor) → $out"
