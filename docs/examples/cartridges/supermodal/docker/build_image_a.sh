#!/usr/bin/env bash
# From-scratch CPU build script for Image A (Train + Hyperflare Ignition Export).
# Used when `modal.base_image_a_id` is empty so any user can reproduce cleanly.
set -euo pipefail

RECIPES_DIR=/opt/hyperflare-recipes
ENGINE_DIR=/opt/hyperflare-inference
RECIPE_REV="${HYPERFLARE_RECIPES_REV:-c79199b126302051e21cbe1467f73af2ebb805c1}"
ENGINE_REV="${HYPERFLARE_ENGINE_REV:-84ac035cf381c831fa5a4c93e8b34010845c551e}"

export DEBIAN_FRONTEND=noninteractive BUILD_NVEP=0 CUDA_HOME=/usr/local/cuda
export PATH="/root/.local/bin:/root/.cargo/bin:/usr/local/cuda/bin:$PATH"

apt-get update -qq
apt-get install -y --no-install-recommends \
  git curl ca-certificates build-essential cmake nasm \
  ninja-build pkg-config protobuf-compiler libssl-dev python3-dev liburing-dev patch patchelf
rm -rf /var/lib/apt/lists/*

curl -fsSL https://astral.sh/uv/0.13.9/install.sh | sh
curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.94.1

checkout() {
  git init -q "$1"
  git -C "$1" fetch -q --depth=1 "$2" "$3"
  git -C "$1" checkout -q --detach FETCH_HEAD
  test "$(git -C "$1" rev-parse HEAD)" = "$3"
}

checkout "$RECIPES_DIR" https://github.com/local-inference-lab/hyperflare-recipes.git "$RECIPE_REV"
checkout "$ENGINE_DIR" https://github.com/NVIDIA/hyperflare-inference.git "$ENGINE_REV"

cd "$RECIPES_DIR"
uv sync --locked --python 3.12 --extra test --extra api-test --no-install-project \
  --no-install-package ignition --no-install-package flare-heliopause

# Apply Modal gVisor io_uring ENOSYS fallback patches before building Rust/C artifacts.
SITE="$(.venv/bin/python -c 'from importlib.metadata import distribution; print(distribution("flashinfer-python").locate_file(""))')"
(
  cd "$SITE"
  patch --batch --forward --fuzz=0 -p1 -i /opt/supermodal/patches/flashinfer-enosys.patch
)
(
  cd "$ENGINE_DIR"
  git apply --whitespace=error /opt/supermodal/patches/heliopause-enosys.patch
)

export CARGO_TARGET_DIR=/tmp/flare-target
cargo build --locked --release --manifest-path "$ENGINE_DIR/flare-cli/Cargo.toml" --bin flare
install -m 0755 "$CARGO_TARGET_DIR/release/flare" /usr/local/bin/flare

uv pip install --python .venv/bin/python --no-deps "$ENGINE_DIR"
uv pip install --python .venv/bin/python --no-deps "$ENGINE_DIR/heliopause" \
  --config-settings 'build-args=--locked --features qualification,server,extension-module'
uv pip install --python .venv/bin/python --no-deps -e .

# Install LoRA / GRPO fine-tuning stack into an isolated venv sharing system CUDA/PyTorch or clean torch-compat.
uv venv --python 3.12 --system-site-packages /opt/supermodal-train-venv
uv pip install --python /opt/supermodal-train-venv/bin/python \
  "peft>=0.14.0" "datasets>=3.0.0" "accelerate>=1.2.0" "safetensors>=0.4.5" "transformers>=4.49.0"

.venv/bin/python -c 'import flare_heliopause, torch, triton, flashinfer'
.venv/bin/ignition export --help >/dev/null
flare --version

rm -rf "$CARGO_TARGET_DIR" /root/.cache/uv /root/.cargo/{registry,git}
