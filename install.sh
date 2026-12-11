#!/bin/sh
# angelX installer: downloads the prebuilt angelX for this machine and puts the
# `angelX` command on your PATH. No Rust, compiler or root access needed.
#
#   curl -fsSL https://raw.githubusercontent.com/newjordan/angelX/main/install.sh | sh
#
# Settings (environment, all optional):
#   ANGELX_VERSION=v0.2.0   install that release instead of the latest
#   ANGELX_HOME=~/.angelX    where releases are unpacked
#   ANGELX_BIN_DIR=~/.local/bin
#                            where the angelX command is linked
#   ANGELX_ARCHIVE=FILE      install a package file you already downloaded
#   ANGELX_WITH_DELVE=1      also install the separate Delve game cartridge
#   ANGELX_DELVE_ARCHIVE=FILE
#                            install a Delve cartridge file you already downloaded
#
# Each release unpacks into ~/.angelX/releases/<version>-<platform>, and
# ~/.angelX/current points at the active one. Running this again upgrades in
# place. Your keys (~/.angelX/angel.env), sessions and cartridges stay put.
set -eu

repo="newjordan/angelX"
home_dir="${ANGELX_HOME:-$HOME/.angelX}"
bin_dir="${ANGELX_BIN_DIR:-$HOME/.local/bin}"
with_delve="${ANGELX_WITH_DELVE:-0}"
for arg in "$@"; do
  case "$arg" in
    --with-delve) with_delve=1 ;;
  esac
done

say() { printf '%s\n' "$*"; }
die() { printf 'angelX install: %s\n' "$*" >&2; exit 1; }

# --- platform --------------------------------------------------------------
os=$(uname -s)
arch=$(uname -m)
case "$os/$arch" in
  Linux/x86_64 | Linux/amd64) platform=linux-x86_64 ;;
  Linux/aarch64 | Linux/arm64) platform=linux-arm64 ;;
  Darwin/arm64) platform=macos-arm64 ;;
  Darwin/x86_64)
    # An Apple-silicon Mac running this shell under Rosetta still gets arm64.
    if [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || echo 0)" = 1 ]; then
      platform=macos-arm64
    else
      die "no prebuilt angelX for Intel Macs yet. Build from source: https://github.com/$repo#readme"
    fi
    ;;
  *) die "no prebuilt angelX for $os $arch. Build from source: https://github.com/$repo#readme" ;;
esac

if [ "$os" = Linux ]; then
  # The Linux build needs glibc 2.31 or newer (Ubuntu 22.04, Debian 11, RHEL 9
  # and later). musl systems such as Alpine have no GNU_LIBC_VERSION.
  glibc=$(getconf GNU_LIBC_VERSION 2>/dev/null | awk '{print $2}')
  [ -n "$glibc" ] || die "this Linux has no glibc (musl?). Build from source: https://github.com/$repo#readme"
  lowest=$(printf '%s\n%s\n' "$glibc" 2.31 | sort -t. -k1,1n -k2,2n | head -n 1)
  [ "$lowest" = 2.31 ] || die "glibc $glibc is older than the 2.31 the prebuilt needs. Build from source: https://github.com/$repo#readme"
fi

command -v bash >/dev/null 2>&1 || die "angelX needs bash"
command -v tar >/dev/null 2>&1 || die "angelX install needs tar"

fetch() { # url file
  if command -v curl >/dev/null 2>&1; then
    curl -fL --proto '=https' --tlsv1.2 --retry 3 --progress-bar -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "$2" "$1"
  else
    die "angelX install needs curl or wget"
  fi
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    die "angelX install needs sha256sum or shasum to check the download"
  fi
}

# --- download and check ----------------------------------------------------
asset="angelX-$platform.tar.gz"
mkdir -p "$home_dir/releases"
work=$(mktemp -d "$home_dir/releases/.install.XXXXXX")
trap 'rm -rf "$work"' EXIT
trap 'exit 1' INT TERM

if [ -n "${ANGELX_ARCHIVE:-}" ]; then
  [ -f "$ANGELX_ARCHIVE" ] || die "no package at $ANGELX_ARCHIVE"
  cp "$ANGELX_ARCHIVE" "$work/$asset"
  say "Installing angelX from $ANGELX_ARCHIVE"
else
  if [ -n "${ANGELX_VERSION:-}" ]; then
    base="https://github.com/$repo/releases/download/$ANGELX_VERSION"
  else
    base="https://github.com/$repo/releases/latest/download"
  fi
  say "Downloading angelX for $platform…"
  fetch "$base/$asset" "$work/$asset" || die "download failed: $base/$asset"
  fetch "$base/SHA256SUMS" "$work/SHA256SUMS" || die "download failed: $base/SHA256SUMS"
  want=$(awk -v f="$asset" '$2 == f || $2 == "*" f {print $1}' "$work/SHA256SUMS")
  [ -n "$want" ] || die "SHA256SUMS lists no $asset"
  [ "$(sha256_of "$work/$asset")" = "$want" ] || die "checksum mismatch for $asset; nothing was installed"
fi

# --- unpack and switch -----------------------------------------------------
mkdir "$work/unpack"
tar -xzf "$work/$asset" -C "$work/unpack"
top=$(ls "$work/unpack")
[ "$(printf '%s\n' "$top" | wc -l | tr -d ' ')" = 1 ] && [ -f "$work/unpack/$top/PREBUILT.json" ] \
  || die "$asset is not an angelX prebuilt package"
pkg="$work/unpack/$top"
version=$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' "$pkg/PREBUILT.json" | head -n 1)
[ -n "$version" ] || die "$asset does not say its version"

# Prove the binary runs here before replacing anything.
"$pkg/cockpit/target/release/angel" --version >/dev/null 2>&1 \
  || die "the $platform binary does not run on this machine; nothing was installed"

dest="$home_dir/releases/$version-$platform"
rm -rf "$dest"
mv "$pkg" "$dest"
if [ "$os" = Darwin ] && command -v xattr >/dev/null 2>&1; then
  xattr -dr com.apple.quarantine "$dest" 2>/dev/null || true
fi
touch "$dest"
ln -sfn "releases/$version-$platform" "$home_dir/current"

mkdir -p "$bin_dir"
ln -sfn "$home_dir/current/bin/angelX" "$bin_dir/angelX"
ln -sfn "$home_dir/current/bin/angelX" "$bin_dir/angelx"
# glass, the terminal that shows everything angelX shows. Never replace a
# glass the user put there themselves; refresh only a link this installer made.
glass_note=""
if [ -x "$home_dir/current/bin/glass" ]; then
  if [ ! -e "$bin_dir/glass" ] && [ ! -L "$bin_dir/glass" ]; then
    ln -s "$home_dir/current/bin/glass" "$bin_dir/glass"
    glass_note="installed"
  elif [ -L "$bin_dir/glass" ] && [ "$(readlink "$bin_dir/glass")" = "$home_dir/current/bin/glass" ]; then
    glass_note="installed"
  else
    glass_note="kept"
  fi
fi

# Keep the two newest releases; older ones only take space.
ls -1dt "$home_dir/releases/"*-"$platform" 2>/dev/null | tail -n +3 | while IFS= read -r old; do
  [ "$old" = "$dest" ] || rm -rf "$old"
done

say ""
say "angelX $version is installed."
case "$glass_note" in
  installed) say "glass, its terminal, is installed too: run \`glass\` for a terminal that shows pictures, video and charts." ;;
  kept) say "glass, its terminal, is at $home_dir/current/bin/glass (your own $bin_dir/glass was left as it is)." ;;
esac
if [ "$with_delve" = 1 ] || [ -n "${ANGELX_DELVE_ARCHIVE:-}" ]; then
  delve_setup="$home_dir/current/docs/examples/cartridges/delve/setup.sh"
  if [ -x "$delve_setup" ]; then
    ANGELX_HOME="$home_dir" ANGELX_VERSION="${ANGELX_VERSION:-v$version}" \
      sh "$delve_setup" "$home_dir/cartridges/delve"
  else
    die "Delve cartridge setup script is missing from this release"
  fi
fi
# A command that is not on the PATH is the first thing a new user trips on, so
# the shell's startup file gets the line itself (once). ANGELX_NO_MODIFY_PATH=1
# prints the line instead.
start="Start it inside a project:"
case ":$PATH:" in
  *":$bin_dir:"*) ;;
  *)
    line="export PATH=\"$bin_dir:\$PATH\""
    case "${SHELL:-}" in
      */zsh) rc="$HOME/.zshrc" ;;
      */bash) if [ "$os" = Darwin ]; then rc="$HOME/.bash_profile"; else rc="$HOME/.bashrc"; fi ;;
      */fish) rc="" ;;
      *) rc="$HOME/.profile" ;;
    esac
    say ""
    if [ -z "$rc" ]; then
      say "Add $bin_dir to your PATH first:"
      say "  fish_add_path $bin_dir"
      start="Then start it inside a project:"
    elif [ "${ANGELX_NO_MODIFY_PATH:-0}" = 1 ]; then
      say "Add $bin_dir to your PATH first:"
      say "  echo '$line' >> $rc"
      start="Then start it inside a project:"
    else
      grep -qsF "$bin_dir" "$rc" || printf '\n# angelX\n%s\n' "$line" >> "$rc"
      say "Added $bin_dir to your PATH in $rc."
      say "Open a new terminal window so it takes effect."
      start="Then, in the new window, start it inside a project:"
    fi
    ;;
esac
say ""
say "$start"
say "  cd your-project && angelX"
for tool in git python3; do
  command -v "$tool" >/dev/null 2>&1 || say "(angelX works best with $tool installed.)"
done
