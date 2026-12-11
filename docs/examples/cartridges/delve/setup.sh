#!/bin/sh
# Plug the Delve cartridge into ~/.angelX/cartridges/delve (or $1):
# downloads the matching angelX-delve-<platform>.tar.gz release asset, verifies
# its SHA-256 against SHA256SUMS, checks that bin/angel-delve runs here, and
# unpacks the Delve binaries and game assets into the cartridge folder.
#
# Settings (environment, all optional):
#   ANGELX_VERSION=v0.2.9       release tag to fetch (defaults to installed angelX version, else latest)
#   ANGELX_DELVE_ARCHIVE=FILE   install from a local angelX-delve-<platform>.tar.gz archive
#   ANGELX_HOME=~/.angelX       where angelX is installed
set -eu

repo="newjordan/angelX"
home_dir="${ANGELX_HOME:-$HOME/.angelX}"
src=$(cd "$(dirname "$0")" && pwd -P)
dest="${1:-${ANGEL_CARTRIDGE_DIR:-$home_dir/cartridges/delve}}"

say() { printf '%s\n' "$*"; }
die() { printf 'delve cartridge setup: %s\n' "$*" >&2; exit 1; }

os=$(uname -s)
arch=$(uname -m)
case "$os/$arch" in
  Linux/x86_64 | Linux/amd64) platform=linux-x86_64 ;;
  Linux/aarch64 | Linux/arm64) platform=linux-arm64 ;;
  Darwin/arm64) platform=macos-arm64 ;;
  Darwin/x86_64)
    if [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || echo 0)" = 1 ]; then
      platform=macos-arm64
    else
      die "no prebuilt Delve cartridge for Intel Macs. Build from source with: ANGEL_DELVE=1 bin/angelX"
    fi
    ;;
  *) die "no prebuilt Delve cartridge for $os $arch. Build from source with: ANGEL_DELVE=1 bin/angelX" ;;
esac

command -v tar >/dev/null 2>&1 || die "needs tar"

fetch() {
  if command -v curl >/dev/null 2>&1; then
    curl -fL --proto '=https' --tlsv1.2 --retry 3 --progress-bar -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "$2" "$1"
  else
    die "needs curl or wget"
  fi
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    die "needs sha256sum or shasum"
  fi
}

version="${ANGELX_VERSION:-}"
if [ -z "$version" ] && [ -f "$home_dir/current/PREBUILT.json" ]; then
  v=$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' "$home_dir/current/PREBUILT.json" | head -n 1)
  [ -n "$v" ] && version="v$v"
fi

asset="angelX-delve-$platform.tar.gz"
mkdir -p "$dest"
dest=$(cd "$dest" && pwd -P)
work=$(mktemp -d "${TMPDIR:-/tmp}/angelx-delve-setup.XXXXXX")
trap 'rm -rf "$work"' EXIT

if [ -n "${ANGELX_DELVE_ARCHIVE:-}" ]; then
  [ -f "$ANGELX_DELVE_ARCHIVE" ] || die "no archive at $ANGELX_DELVE_ARCHIVE"
  cp "$ANGELX_DELVE_ARCHIVE" "$work/$asset"
  say "Installing Delve cartridge from $ANGELX_DELVE_ARCHIVE…"
else
  if [ -n "$version" ]; then
    base="https://github.com/$repo/releases/download/$version"
  else
    base="https://github.com/$repo/releases/latest/download"
  fi
  say "Downloading Delve cartridge ($asset)…"
  fetch "$base/$asset" "$work/$asset" || die "download failed: $base/$asset"
  fetch "$base/SHA256SUMS" "$work/SHA256SUMS" || die "download failed: $base/SHA256SUMS"
  want=$(awk -v f="$asset" '$2 == f || $2 == "*" f {print $1}' "$work/SHA256SUMS")
  [ -n "$want" ] || die "SHA256SUMS lists no $asset"
  [ "$(sha256_of "$work/$asset")" = "$want" ] || die "checksum mismatch for $asset; nothing was installed"
fi

mkdir "$work/unpack"
tar -xzf "$work/$asset" -C "$work/unpack"
top=$(ls "$work/unpack")
[ "$(printf '%s\n' "$top" | wc -l | tr -d ' ')" = 1 ] && [ -f "$work/unpack/$top/DELVE.json" ] \
  || die "$asset is not an angelX Delve cartridge package"
pkg="$work/unpack/$top"

[ -x "$pkg/bin/angel-delve" ] || die "cartridge package is missing bin/angel-delve"
"$pkg/bin/angel-delve" --version >/dev/null 2>&1 \
  || die "the $platform Delve binary does not run on this machine; nothing was installed"

for sub in bin cockpit crates delve DELVE.json; do
  rm -rf "$dest/$sub"
  if [ -e "$pkg/$sub" ]; then
    mv "$pkg/$sub" "$dest/$sub"
  fi
done

if [ "$src" != "$dest" ]; then
  cp "$src/cartridge.toml" "$dest/cartridge.toml"
  cp "$src/setup.sh" "$dest/setup.sh"
  chmod +x "$dest/setup.sh"
  if [ -d "$src/skills" ]; then
    rm -rf "$dest/skills"
    cp -R "$src/skills" "$dest/skills"
  fi
fi

if [ "$os" = Darwin ] && command -v xattr >/dev/null 2>&1; then
  xattr -dr com.apple.quarantine "$dest" 2>/dev/null || true
fi

installed_version=$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' "$dest/DELVE.json" | head -n 1)
say "The Delve cartridge ${installed_version:-} is plugged in at $dest."
say "Run \`angelX\` (or \`angelX --delve\`) and use /dungeon, /world, /together, or /village."
say "Remove $dest (or run \`angelX plugin remove delve\`) to unplug it."
