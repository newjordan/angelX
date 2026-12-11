#!/usr/bin/env bash
set -euo pipefail

usage() { echo "usage: package-delve-cartridge.sh MANIFEST DELVE_BIN_DIR OUT_DIR" >&2; exit 2; }
[ $# -eq 3 ] || usage
manifest="$1"
bin_dir="$2"
out="$3"
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
fail() { echo "package-delve-cartridge: $*" >&2; exit 1; }

[ -f "$manifest" ] || fail "no manifest at $manifest"
[ -f "$bin_dir/build.json" ] || fail "no build.json in $bin_dir"

ids=$(
  python3 - "$manifest" "$bin_dir" <<'PY'
import hashlib, json, os, sys
manifest_path, bin_dir = sys.argv[1], sys.argv[2]
def sha(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()
def fail(message):
    sys.exit(f"package-delve-cartridge: {message}")
def sidecar(path):
    want = f"{sha(path)}  {os.path.basename(path)}\n"
    if open(path + ".sha256").read() != want:
        fail(f"checksum sidecar differs for {os.path.basename(path)}")
m = json.load(open(manifest_path))
b = json.load(open(os.path.join(bin_dir, "build.json")))
archive = os.path.join(os.path.dirname(manifest_path), m["artifact"]["name"])
sidecar(manifest_path)
sidecar(archive)
if sha(archive) != m["artifact"]["sha256"]:
    fail("source archive differs from its manifest")
if m["source"]["release_inputs_dirty"]:
    fail("source release was cut from dirty inputs")
for key, want in (("version", m["version"]), ("commit", m["source"]["commit"]),
                  ("cockpit_source_sha256", m["source"]["cockpit_source_sha256"]),
                  ("resources_sha256", m["entries_manifest_sha256"])):
    if b.get(key) != want:
        fail(f"build.json {key} is {b.get(key)}, the manifest says {want}")
for name, want in b["binaries"].items():
    if sha(os.path.join(bin_dir, name)) != want:
        fail(f"{name} differs from build.json")
print(m["version"], b["target"], b["runs_on"].replace(" ", "_"), m["source"]["commit"], archive)
PY
)
read -r version target runs_on commit archive <<< "$ids"
runs_on="${runs_on//_/ }"

mkdir -p "$out"
stage=$(mktemp -d "$out/.stage-delve.XXXXXX")
trap 'rm -rf "$stage"' EXIT
top="angelX-delve-$version-$target"
mkdir -p "$stage/$top/bin" "$stage/$top/cockpit/systems/delve"

# Extract only the Delve cartridge manifest and game runtime assets from the
# verified source archive — never core cockpit source, docs or tests.
python3 - "$archive" "$stage/$top" <<'PY'
import os, shutil, sys, tarfile

archive_path, dest = sys.argv[1], sys.argv[2]

CARTRIDGE_PREFIX = "docs/examples/cartridges/delve/"
DELVE_PREFIXES = (
    "cockpit/assets/dungeon/",
    "cockpit/assets/kingdom/",
    "cockpit/assets/realm/",
    "cockpit/assets/knights/",
    "cockpit/assets/workshop/",
    "cockpit/assets/crawl/",
    "cockpit/assets/hud/",
    "cockpit/assets/world-cinematics/",
    "cockpit/assets/together/",
    "crates/delve/assets/world3d/",
    "delve/rules/",
    "cockpit/live/lanternward-rules/",
    "cockpit/live/griffinwing-rules/",
    "cockpit/live/moonfall-rules/",
    "cockpit/live/lightgallop-rules/",
    "cockpit/live/bannerpeak-rules/",
    "cockpit/live/race3d-rules/",
    "cockpit/live/rooms-rules/",
    "cockpit/live/deathmatch-rules/",
    "cockpit/live/layout-rules/",
    "cockpit/live/delve-ossuary/",
    "cockpit/live/abilities/",
    "cockpit/live/ability-code/",
    "cockpit/live/ability-effects/",
    "cockpit/live/ability-sounds/",
    "cockpit/live/character-graphs/",
    "cockpit/live/character-motion/",
    "cockpit/live/characters/",
    "cockpit/live/realm/",
    "cockpit/live/game/",
    "cockpit/live/world-help/",
)

with tarfile.open(archive_path, "r:*") as tf:
    for member in tf.getmembers():
        name = member.name.lstrip("./")
        if member.isdir():
            continue
        if name.startswith(CARTRIDGE_PREFIX):
            rel = name[len(CARTRIDGE_PREFIX):]
        elif name.startswith(DELVE_PREFIXES):
            rel = name
        else:
            continue
        if not rel or rel.startswith("/") or ".." in rel.split("/"):
            sys.exit(f"package-delve-cartridge: unsafe archive path {name}")
        target_path = os.path.join(dest, rel)
        os.makedirs(os.path.dirname(target_path), exist_ok=True)
        with tf.extractfile(member) as src, open(target_path, "wb") as dst:
            shutil.copyfileobj(src, dst)
        os.chmod(target_path, member.mode & 0o777)
PY

install -m 0755 "$bin_dir/angel-delve" "$stage/$top/bin/angel-delve"
install -m 0755 "$bin_dir/angel-delve-system" "$stage/$top/cockpit/systems/delve/engine"

python3 - "$stage/$top/DELVE.json" "$manifest" "$bin_dir/build.json" <<'PY'
import json, sys
out, manifest_path, build_path = sys.argv[1:]
m = json.load(open(manifest_path))
b = json.load(open(build_path))
meta = {
    "schema": "angelX-delve-cartridge/v1",
    "id": "delve",
    "version": m["version"],
    "target": b["target"],
    "runs_on": b["runs_on"],
    "commit": m["source"]["commit"],
    "cockpit_source_sha256": m["source"]["cockpit_source_sha256"],
    "resources_sha256": m["entries_manifest_sha256"],
    "rustc": b["rustc"],
    "features": b["features"],
    "glass": b.get("glass") is True,
    "delve": True,
    "binaries": {
        "bin/angel-delve": b["binaries"]["angel-delve"],
        "cockpit/systems/delve/engine": b["binaries"]["angel-delve-system"],
    },
}
with open(out, "w") as f:
    json.dump(meta, f, indent=2)
    f.write("\n")
PY

mtime=$(git -C "$root" show -s --format=%ct "$commit" 2>/dev/null || echo 0)
package="$out/angelX-delve-$target.tar.gz"
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$mtime" \
  -C "$stage" -cf - "$top" | gzip -n -9 > "$package.tmp"
mv -f "$package.tmp" "$package"

(
  cd "$out"
  files=()
  for f in angelX-*.tar.gz install.sh; do
    [ -f "$f" ] && files+=("$f")
  done
  sha256sum "${files[@]}" > SHA256SUMS.tmp && mv -f SHA256SUMS.tmp SHA256SUMS
)
echo "package-delve-cartridge: $(basename "$package") — Delve cartridge $version for $runs_on, $(du -h "$package" | cut -f1)"
