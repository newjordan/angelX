#!/usr/bin/env bash
set -euo pipefail

usage() { echo "usage: package-prebuilt.sh MANIFEST BIN_DIR OUT_DIR" >&2; exit 2; }
[ $# -eq 3 ] || usage
manifest="$1"
bin_dir="$2"
out="$3"
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
fail() { echo "package-prebuilt: $*" >&2; exit 1; }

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
    sys.exit(f"package-prebuilt: {message}")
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
print(m["version"], b["target"], b["runs_on"].replace(" ", "_"), m["source"]["commit"],
      archive, m["artifact"]["sha256"], m["source"]["cockpit_source_sha256"],
      m["entries_manifest_sha256"])
PY
)
read -r version target runs_on commit archive archive_sha source_sha resource_sha <<< "$ids"
runs_on="${runs_on//_/ }"

mkdir -p "$out"
stage=$(mktemp -d "$out/.stage.XXXXXX")
trap 'rm -rf "$stage"' EXIT
top="angelX-$version-$target"
mkdir "$stage/$top"
# Extract only what the prebuilt Glass + coding CLI needs at runtime — never
# the full source tree, tests, docs/images, or the Delve game assets (those
# ship separately in angelX-delve-<target>.tar.gz).
python3 - "$archive" "$stage/$top" <<'PY'
import fnmatch, os, shutil, sys, tarfile

archive_path, dest = sys.argv[1], sys.argv[2]

EXACT = {
    "LICENSE",
    "THIRD_PARTY_NOTICES.md",
    "install.sh",
    "bin/angelX",
    "scripts/check/angel-club-policy.sh",
    "cockpit/assets/excalibur/rise.png",
    "cockpit/assets/fonts/ShareTechMono-Regular.ttf",
    "cockpit/assets/agents/helms/sparky.png",
}

PREFIXES = (
    "scripts/runtime/",
    "lib/",
    "cockpit/book/",
    "cockpit/graphs/",
    "cockpit/assets/realm/avatars/round-table/sheet/",
    "cockpit/assets/loop/",
    "cockpit/assets/knight-journey/",
    "cockpit/assets/moa-cards/",
    "cockpit/assets/tourney/",
    "docs/examples/cartridges/delve/",
)

DELVE_LIVE_PREFIXES = (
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

def include(name):
    if name in EXACT:
        return True
    if name.startswith(PREFIXES):
        return True
    if fnmatch.fnmatch(name, "cockpit/assets/agents/*-champion*.png"):
        return True
    if name.startswith("cockpit/live/") and not name.startswith(DELVE_LIVE_PREFIXES):
        return True
    return False

with tarfile.open(archive_path, "r:*") as tf:
    for member in tf.getmembers():
        if member.isdir():
            continue
        name = member.name.lstrip("./")
        if not include(name):
            continue
        if name.startswith("/") or ".." in name.split("/"):
            sys.exit(f"package-prebuilt: unsafe archive path {name}")
        target_path = os.path.join(dest, name)
        os.makedirs(os.path.dirname(target_path), exist_ok=True)
        with tf.extractfile(member) as src, open(target_path, "wb") as dst:
            shutil.copyfileobj(src, dst)
        os.chmod(target_path, member.mode & 0o777)
PY
[ -f "$stage/$top/install.sh" ] || fail "the source release has no install.sh"
mkdir -p "$stage/$top/cockpit/target/release"
for name in angel angel-sandbox; do
  install -m 0755 "$bin_dir/$name" "$stage/$top/cockpit/target/release/$name"
done
if python3 -c 'import json,sys; sys.exit(0 if "angel-delve-system" in json.load(open(sys.argv[1]))["binaries"] else 1)' "$bin_dir/build.json"; then
  mkdir -p "$stage/$top/cockpit/systems/delve"
  install -m 0755 "$bin_dir/angel-delve-system" "$stage/$top/cockpit/systems/delve/engine"
fi
# glass, the terminal, beside the launcher: install.sh puts it on the PATH.
if python3 -c 'import json,sys; sys.exit(0 if "glass" in json.load(open(sys.argv[1]))["binaries"] else 1)' "$bin_dir/build.json"; then
  install -m 0755 "$bin_dir/glass" "$stage/$top/bin/glass"
fi

python3 - "$stage/$top/PREBUILT.json" "$manifest" "$bin_dir/build.json" <<'PY'
import json, os, sys
out, manifest_path, build_path = sys.argv[1:]
m = json.load(open(manifest_path))
b = json.load(open(build_path))
prebuilt = {
    "schema": "angelX-prebuilt/v1",
    "version": m["version"],
    "target": b["target"],
    "runs_on": b["runs_on"],
    "commit": m["source"]["commit"],
    "cockpit_source_sha256": m["source"]["cockpit_source_sha256"],
    "resources_sha256": m["entries_manifest_sha256"],
    "source_release": {
        "archive": m["artifact"]["name"],
        "archive_sha256": m["artifact"]["sha256"],
        "manifest_sha256": m["manifest_sha256"],
    },
    "rustc": b["rustc"],
    "features": b["features"],
    # bin/angelX opens the window only for a binary that carries it.
    "glass": b.get("glass") is True,
    "delve": b.get("delve") is True,
    "binaries": {({"angel-delve-system": "cockpit/systems/delve/engine", "glass": "bin/glass"}.get(k, f"cockpit/target/release/{k}")): v for k, v in b["binaries"].items()},
}
with open(out, "w") as f:
    json.dump(prebuilt, f, indent=2)
    f.write("\n")
PY

# Same bytes for the same inputs: sorted names, no owners, the commit's time.
mtime=$(git -C "$root" show -s --format=%ct "$commit" 2>/dev/null || echo 0)
package="$out/angelX-$target.tar.gz"
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$mtime" \
  -C "$stage" -cf - "$top" | gzip -n -9 > "$package.tmp"
mv -f "$package.tmp" "$package"
cp -f "$stage/$top/install.sh" "$out/install.sh"

(cd "$out" && sha256sum angelX-*.tar.gz install.sh > SHA256SUMS.tmp && mv -f SHA256SUMS.tmp SHA256SUMS)
echo "package-prebuilt: $(basename "$package") — angelX $version for $runs_on, $(du -h "$package" | cut -f1)"
