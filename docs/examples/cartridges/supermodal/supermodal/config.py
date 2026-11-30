"""Strict loader, validator, and scaffolder for hypertuner.toml."""
from __future__ import annotations

import os
import re
import shlex
import tomllib
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any

# Live Modal rates (checked against `modal billing rates` 2026-11).
GPU_HOURLY_USD: dict[str, float] = {
    "T4": 0.59,
    "L4": 0.80,
    "A10G": 1.10,
    "A10": 1.10,
    "L40S": 1.95,
    "A100": 2.10,
    "A100-40GB": 2.10,
    "A100-80GB": 2.50,
    "RTX-PRO-6000": 3.03,
    "H100": 3.95,
    "H200": 4.54,
    "B200": 6.25,
    "B300": 7.10,
}

CPU_CORE_HOURLY_USD = 0.0473
MEM_GIB_HOURLY_USD = 0.0080
MAX_SIMULTANEOUS_GPUS = 4

DEFAULT_ENGINE_REV = "84ac035cf381c831fa5a4c93e8b34010845c551e"
DEFAULT_RECIPES_REV = "c79199b126302051e21cbe1467f73af2ebb805c1"
DEFAULT_ANGELX_RELEASE_URL = (
    "https://github.com/newjordan/angelX/releases/download/v0.2.87-pre.6/angelX-linux-x86_64.tar.gz"
)
DEFAULT_ANGELX_TARBALL_SHA256 = (
    "0128786018a70b3a3d7c30771f7493497a72d2241135ec779ee328b453b97d43"
)
DEFAULT_ANGELX_BIN_SHA256 = (
    "ba64c03913501ee5342125018fc2a6c92ddcfb8b1d807dd4fee7fddf6e2b6c2b"
)
CACHED_SM120_IMAGE_A_ID = os.environ.get("SUPERMODAL_BASE_IMAGE_A_ID", "")

# Built-in presets for zero-friction /supermodal scaffolding.
MODEL_PRESETS: dict[str, dict[str, Any]] = {
    "thinkingmachines/Inkling-2-Mini": {
        "revision": "ed40e7da625f594fc9c4990f5f66be24873c22d7",
        "recipe": "inkling2_mini",
        "served_name": "inkling-2-mini",
        "weight_format": "nvfp4_mxfp8",
        "max_concurrency": 8,
        "prefill_chunk_size": 8192,
        "speculative_graph_budget": 16,
        "mtp_draft_tokens": 7,
        "mtp_only": True,
        "no_compile": True,
        "language_model_only": True,
    },
    "inkling-2-mini": {
        "base_id": "thinkingmachines/Inkling-2-Mini",
        "revision": "ed40e7da625f594fc9c4990f5f66be24873c22d7",
        "recipe": "inkling2_mini",
        "served_name": "inkling-2-mini",
        "weight_format": "nvfp4_mxfp8",
        "max_concurrency": 8,
        "prefill_chunk_size": 8192,
        "speculative_graph_budget": 16,
        "mtp_draft_tokens": 7,
        "mtp_only": True,
        "no_compile": True,
        "language_model_only": True,
    },
    "google/gemma-4-E2B-it": {
        "revision": "3e22461f65e89153144f8adb70e3b8c2cc9845a7",
        "recipe": "gemma4",
        "served_name": "gemma-4-e2b",
        "weight_format": "bf16",
        "max_concurrency": 4,
        "prefill_chunk_size": 4096,
        "speculative_graph_budget": 0,
        "mtp_draft_tokens": 0,
        "mtp_only": False,
        "no_compile": True,
        "language_model_only": False,
    },
    "gemma-4-e2b": {
        "base_id": "google/gemma-4-E2B-it",
        "revision": "3e22461f65e89153144f8adb70e3b8c2cc9845a7",
        "recipe": "gemma4",
        "served_name": "gemma-4-e2b",
        "weight_format": "bf16",
        "max_concurrency": 4,
        "prefill_chunk_size": 4096,
        "speculative_graph_budget": 0,
        "mtp_draft_tokens": 0,
        "mtp_only": False,
        "no_compile": True,
        "language_model_only": False,
    },
    "google/gemma-4-E4B-it": {
        "revision": "ee0ef6023621cff504d758262d4e04895a5af4a2",
        "recipe": "gemma4",
        "served_name": "gemma-4-e4b",
        "weight_format": "bf16",
        "max_concurrency": 4,
        "prefill_chunk_size": 4096,
        "speculative_graph_budget": 0,
        "mtp_draft_tokens": 0,
        "mtp_only": False,
        "no_compile": True,
        "language_model_only": False,
    },
    "nvidia/Qwen3.8-27B-NVFP4": {
        "revision": "482ca0f3832238542f8f5295dde86b5f22711d80",
        "recipe": "qwen38_dense",
        "served_name": "qwen3.8-27b",
        "weight_format": "nvfp4",
        "max_concurrency": 8,
        "prefill_chunk_size": 4096,
        "speculative_graph_budget": 0,
        "mtp_draft_tokens": 0,
        "mtp_only": False,
        "language_model_only": True,
    },
}

VALID_MODES = ("finetune", "inference", "joint")
VALID_EFFORTS = ("off", "default", "audit")
VALID_TRAIN_METHODS = ("sft_lora", "grpo_lora", "sft_then_grpo")


@dataclass
class GoalConfig:
    objective: str = "Maximize executable Pass@1 and decode tok/s with zero quality loss"
    primary_metric: str = "pareto"  # pass_at_1 | tok_per_s | pareto
    direction: str = "higher"  # higher | lower
    target_score: float = 0.85
    min_tok_per_s: float = 0.0
    require_zero_loss_parity: bool = False
    max_logit_kl: float = 0.02
    min_top1_match: float = 0.95


@dataclass
class ModalConfig:
    gpu: str = "RTX-PRO-6000"
    volume_name: str = "angelx-flare-cache"
    volume_version: int = 2
    app_prefix: str = "angelx-supermodal"
    scaledown_window_s: int = 2
    train_cpu: int = 24
    train_memory_gib: int = 256
    eval_cpu: int = 8
    eval_memory_gib: int = 64
    stage_cpu: int = 8
    stage_memory_gib: int = 32
    base_image_a_id: str = CACHED_SM120_IMAGE_A_ID  # "" builds Image A cleanly from scratch


@dataclass
class BudgetConfig:
    max_budget_usd: float = 10.00
    max_burst_usd: float = 3.50
    harden_reserve_ratio: float = 0.25
    max_rounds: int = 12


@dataclass
class ModelConfig:
    base_id: str = "thinkingmachines/Inkling-2-Mini"
    revision: str = "ed40e7da625f594fc9c4990f5f66be24873c22d7"
    recipe: str = "inkling2_mini"
    served_name: str = "inkling-2-mini"
    weight_format: str = "nvfp4_mxfp8"  # bf16 | nvfp4_mxfp8 | nvfp4 | fp8


@dataclass
class TrainingConfig:
    enabled: bool = False
    method: str = "sft_lora"
    train_data: str = "data/sft_train.jsonl"
    eval_data: str = "data/sft_eval.jsonl"
    verifier_module: str = ""
    lora_rank: int = 32
    lora_alpha: int = 64
    lora_dropout: float = 0.05
    target_modules: list[str] = field(
        default_factory=lambda: ["q_proj", "k_proj", "v_proj", "o_proj", "gate_proj", "up_proj", "down_proj"]
    )
    learning_rate: float = 1e-4
    lr_schedule: str = "cosine"
    warmup_ratio: float = 0.03
    epochs: int = 2
    batch_size: int = 4
    grad_accum: int = 4
    max_seq_len: int = 4096
    assistant_loss_only: bool = True
    merge_before_export: bool = True
    grpo_group_size: int = 4
    grpo_steps: int = 20
    grpo_kl_coef: float = 0.04


@dataclass
class HyperflareConfig:
    engine_rev: str = DEFAULT_ENGINE_REV
    recipes_rev: str = DEFAULT_RECIPES_REV
    recipe_patch: str = ""
    sweep_autotune_effort: str = "off"
    final_autotune_effort: str = "default"
    max_concurrency: int = 8
    prefill_chunk_size: int = 8192
    speculative_graph_budget: int = 16
    compile_workers: int = 6
    reuse_weights_on_inference_sweep: bool = True
    language_model_only: bool = True
    mtp_only: bool = True
    no_compile: bool = False
    mtp_draft_tokens: int = 7
    fixed_drafts: bool = False
    kv_memory_limit: str = ""  # Optional flare --memory-limit (e.g. "36G" cuts cold boot KV alloc ~10s)
    extra_export_args: str = ""
    extra_serve_args: str = ""


@dataclass
class EvalConfig:
    dev_command: str = ""  # Optional custom shell command executed inside Image B against $HYPERFLARE_URL
    heldout_command: str = ""
    heldout_sha256: str = ""
    verifier_files: list[str] = field(default_factory=list)  # Local files uploaded into Image B eval cwd
    run_angelx_tasks: bool = True
    angelx_task_limit: int = 4
    run_throughput_probe: bool = True
    concurrency_levels: list[int] = field(default_factory=lambda: [1, 4])
    capture_logits: bool = True
    server_ready_timeout_s: int = 120
    eval_timeout_s: int = 420
    max_tokens: int = 512
    temperature: float = 0.0


@dataclass
class ExperimentConfig:
    """Scientific controlled comparison settings (e.g., $5/harness apples-to-apples study)."""

    study_id: str = ""
    arm_id: str = "supermodal"  # e.g. "control", "supermodal-angelx", "rival-sglang", "rival-vllm"
    control_arm_id: str = "control"
    harness_budget_usd: float = 5.00
    frozen_suite_sha256: str = ""


@dataclass
class HypertunerConfig:
    schema_version: int = 1
    name: str = "angelx-rtx-hypertuner"
    mode: str = "inference"  # finetune | inference | joint
    workspace_dir: str = "."
    goal: GoalConfig = field(default_factory=GoalConfig)
    modal: ModalConfig = field(default_factory=ModalConfig)
    budget: BudgetConfig = field(default_factory=BudgetConfig)
    model: ModelConfig = field(default_factory=ModelConfig)
    training: TrainingConfig = field(default_factory=TrainingConfig)
    hyperflare: HyperflareConfig = field(default_factory=HyperflareConfig)
    eval: EvalConfig = field(default_factory=EvalConfig)
    experiment: ExperimentConfig = field(default_factory=ExperimentConfig)

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


def parse_gpu_spec(spec: str) -> tuple[str, int, float]:
    """Validate Modal GPU spec (e.g. 'RTX-PRO-6000' or 'RTX-PRO-6000:2')."""
    if not spec or not isinstance(spec, str):
        raise ValueError("modal.gpu must be a non-empty GPU string (e.g. 'RTX-PRO-6000')")
    parts = spec.strip().split(":")
    if len(parts) > 2:
        raise ValueError(f"Invalid modal.gpu spec {spec!r}")
    name = parts[0].upper()
    count = int(parts[1]) if len(parts) == 2 else 1
    if name not in GPU_HOURLY_USD:
        raise ValueError(f"Unknown Modal GPU {name!r}. Known: {sorted(GPU_HOURLY_USD)}")
    if count < 1 or count > MAX_SIMULTANEOUS_GPUS:
        raise ValueError(f"GPU count must be in 1..{MAX_SIMULTANEOUS_GPUS}, got {count}")
    return name, count, GPU_HOURLY_USD[name] * count


def _check_forbidden_flags(flags_str: str, field_name: str) -> None:
    if not flags_str.strip():
        return
    tokens = shlex.split(flags_str)
    for tok in tokens:
        if tok == "--lock-gpu-clocks" or tok.startswith("--lock-gpu-clocks="):
            raise ValueError(
                f"Forbidden flag '--lock-gpu-clocks' in {field_name}: "
                "ignition invokes `sudo -n nvidia-smi` and aborts on Modal containers."
            )


def _merge_section(cls: type, raw: dict[str, Any], section_name: str):
    allowed = set(cls.__dataclass_fields__.keys())
    unknown = set(raw.keys()) - allowed
    if section_name == "modal" and "region" in unknown:
        raise ValueError(
            "modal.region is forbidden: never pin a Modal region (avoids regional price multipliers)."
        )
    if unknown:
        raise ValueError(f"Unknown keys in [{section_name}]: {sorted(unknown)}")
    return cls(**raw)


def validate_config(cfg: HypertunerConfig) -> None:
    """Enforce all hard technical & cost constraints before any Modal dispatch."""
    if cfg.schema_version != 1:
        raise ValueError(f"Unsupported schema_version {cfg.schema_version} (expected 1)")
    if not re.fullmatch(r"[a-zA-Z0-9_.-]{1,64}", cfg.name):
        raise ValueError(f"Invalid hypertuner name {cfg.name!r}")
    if cfg.mode not in VALID_MODES:
        raise ValueError(f"mode must be one of {VALID_MODES}, got {cfg.mode!r}")

    # Modal constraints
    parse_gpu_spec(cfg.modal.gpu)
    if cfg.modal.volume_version != 2:
        raise ValueError("modal.volume_version must be 2 (Modal Volume v2 required for partial writes/hardlinks)")
    if not re.fullmatch(r"[a-z0-9][a-z0-9-]{1,62}", cfg.modal.volume_name):
        raise ValueError(f"Invalid modal.volume_name {cfg.modal.volume_name!r}")
    if cfg.modal.scaledown_window_s < 1 or cfg.modal.scaledown_window_s > 60:
        raise ValueError(f"modal.scaledown_window_s must be in 1..60, got {cfg.modal.scaledown_window_s}")

    # Budget constraints
    if cfg.budget.max_budget_usd <= 0:
        raise ValueError("budget.max_budget_usd must be > 0")
    if cfg.budget.max_burst_usd <= 0 or cfg.budget.max_burst_usd > cfg.budget.max_budget_usd:
        raise ValueError(
            f"budget.max_burst_usd ({cfg.budget.max_burst_usd}) must be in (0, max_budget_usd={cfg.budget.max_budget_usd}]"
        )
    if not (0.0 <= cfg.budget.harden_reserve_ratio < 0.8):
        raise ValueError("budget.harden_reserve_ratio must be in [0.0, 0.8)")

    # Hyperflare constraints
    if cfg.hyperflare.sweep_autotune_effort != "off":
        raise ValueError(
            "hyperflare.sweep_autotune_effort must be 'off' during iterative sweeps "
            "(reserve 'default'/'audit' for final_autotune_effort in promote)."
        )
    if cfg.hyperflare.final_autotune_effort not in ("default", "audit"):
        raise ValueError("hyperflare.final_autotune_effort must be 'default' or 'audit'")
    _check_forbidden_flags(cfg.hyperflare.extra_export_args, "hyperflare.extra_export_args")
    _check_forbidden_flags(cfg.hyperflare.extra_serve_args, "hyperflare.extra_serve_args")

    # Training constraints
    if cfg.training.method not in VALID_TRAIN_METHODS:
        raise ValueError(f"training.method must be one of {VALID_TRAIN_METHODS}")
    if cfg.training.lora_rank < 1 or cfg.training.lora_alpha < 1:
        raise ValueError("training.lora_rank and lora_alpha must be >= 1")

    # Eval constraints
    if cfg.eval.server_ready_timeout_s < 15:
        raise ValueError("eval.server_ready_timeout_s must be >= 15")
    if not cfg.eval.concurrency_levels or any(c < 1 for c in cfg.eval.concurrency_levels):
        raise ValueError("eval.concurrency_levels must contain positive integers")


def load_config(path: Path | str) -> HypertunerConfig:
    p = Path(path).resolve()
    if not p.is_file():
        raise FileNotFoundError(f"Config not found: {p}")
    raw = tomllib.loads(p.read_text(encoding="utf-8"))
    top_allowed = {
        "schema_version",
        "name",
        "mode",
        "goal",
        "modal",
        "budget",
        "model",
        "training",
        "hyperflare",
        "eval",
        "experiment",
    }
    unknown_top = set(raw.keys()) - top_allowed
    if unknown_top:
        raise ValueError(f"Unknown top-level keys in {p.name}: {sorted(unknown_top)}")

    cfg = HypertunerConfig(
        schema_version=int(raw.get("schema_version", 1)),
        name=str(raw.get("name", p.parent.name or "angelx-rtx-hypertuner")),
        mode=str(raw.get("mode", "inference")),
        workspace_dir=str(p.parent),
        goal=_merge_section(GoalConfig, raw.get("goal", {}), "goal"),
        modal=_merge_section(ModalConfig, raw.get("modal", {}), "modal"),
        budget=_merge_section(BudgetConfig, raw.get("budget", {}), "budget"),
        model=_merge_section(ModelConfig, raw.get("model", {}), "model"),
        training=_merge_section(TrainingConfig, raw.get("training", {}), "training"),
        hyperflare=_merge_section(HyperflareConfig, raw.get("hyperflare", {}), "hyperflare"),
        eval=_merge_section(EvalConfig, raw.get("eval", {}), "eval"),
        experiment=_merge_section(ExperimentConfig, raw.get("experiment", {}), "experiment"),
    )
    validate_config(cfg)
    return cfg


def render_toml(cfg: HypertunerConfig) -> str:
    """Emit a clean, human-editable hypertuner.toml."""
    def q(s: str) -> str:
        return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'

    def b(v: bool) -> str:
        return "true" if v else "false"

    mods = ", ".join(q(m) for m in cfg.training.target_modules)
    concs = ", ".join(str(c) for c in cfg.eval.concurrency_levels)
    vfiles = ", ".join(q(f) for f in cfg.eval.verifier_files)
    return f"""# angelX RTX Hypertuner configuration (`/supermodal`)
# Hard rules: no Modal region pinning, no Modal Sandboxes, no `--lock-gpu-clocks`.

schema_version = {cfg.schema_version}
name = {q(cfg.name)}
mode = {q(cfg.mode)}  # "finetune" | "inference" | "joint"

[goal]
objective = {q(cfg.goal.objective)}
primary_metric = {q(cfg.goal.primary_metric)}  # "pass_at_1" | "tok_per_s" | "pareto"
direction = {q(cfg.goal.direction)}
target_score = {cfg.goal.target_score}
min_tok_per_s = {cfg.goal.min_tok_per_s}
require_zero_loss_parity = {b(cfg.goal.require_zero_loss_parity)}
max_logit_kl = {cfg.goal.max_logit_kl}
min_top1_match = {cfg.goal.min_top1_match}

[modal]
gpu = {q(cfg.modal.gpu)}
volume_name = {q(cfg.modal.volume_name)}
volume_version = {cfg.modal.volume_version}
app_prefix = {q(cfg.modal.app_prefix)}
scaledown_window_s = {cfg.modal.scaledown_window_s}
train_cpu = {cfg.modal.train_cpu}
train_memory_gib = {cfg.modal.train_memory_gib}
eval_cpu = {cfg.modal.eval_cpu}
eval_memory_gib = {cfg.modal.eval_memory_gib}
stage_cpu = {cfg.modal.stage_cpu}
stage_memory_gib = {cfg.modal.stage_memory_gib}
base_image_a_id = {q(cfg.modal.base_image_a_id)}

[budget]
max_budget_usd = {cfg.budget.max_budget_usd:.2f}
max_burst_usd = {cfg.budget.max_burst_usd:.2f}
harden_reserve_ratio = {cfg.budget.harden_reserve_ratio}
max_rounds = {cfg.budget.max_rounds}

[model]
base_id = {q(cfg.model.base_id)}
revision = {q(cfg.model.revision)}
recipe = {q(cfg.model.recipe)}
served_name = {q(cfg.model.served_name)}
weight_format = {q(cfg.model.weight_format)}

[training]
enabled = {b(cfg.training.enabled)}
method = {q(cfg.training.method)}  # "sft_lora" | "grpo_lora" | "sft_then_grpo"
train_data = {q(cfg.training.train_data)}
eval_data = {q(cfg.training.eval_data)}
verifier_module = {q(cfg.training.verifier_module)}
lora_rank = {cfg.training.lora_rank}
lora_alpha = {cfg.training.lora_alpha}
lora_dropout = {cfg.training.lora_dropout}
target_modules = [{mods}]
learning_rate = {cfg.training.learning_rate}
lr_schedule = {q(cfg.training.lr_schedule)}
warmup_ratio = {cfg.training.warmup_ratio}
epochs = {cfg.training.epochs}
batch_size = {cfg.training.batch_size}
grad_accum = {cfg.training.grad_accum}
max_seq_len = {cfg.training.max_seq_len}
assistant_loss_only = {b(cfg.training.assistant_loss_only)}
merge_before_export = {b(cfg.training.merge_before_export)}
grpo_group_size = {cfg.training.grpo_group_size}
grpo_steps = {cfg.training.grpo_steps}
grpo_kl_coef = {cfg.training.grpo_kl_coef}

[hyperflare]
engine_rev = {q(cfg.hyperflare.engine_rev)}
recipes_rev = {q(cfg.hyperflare.recipes_rev)}
recipe_patch = {q(cfg.hyperflare.recipe_patch)}
sweep_autotune_effort = {q(cfg.hyperflare.sweep_autotune_effort)}
final_autotune_effort = {q(cfg.hyperflare.final_autotune_effort)}
max_concurrency = {cfg.hyperflare.max_concurrency}
prefill_chunk_size = {cfg.hyperflare.prefill_chunk_size}
speculative_graph_budget = {cfg.hyperflare.speculative_graph_budget}
compile_workers = {cfg.hyperflare.compile_workers}
reuse_weights_on_inference_sweep = {b(cfg.hyperflare.reuse_weights_on_inference_sweep)}
language_model_only = {b(cfg.hyperflare.language_model_only)}
mtp_only = {b(cfg.hyperflare.mtp_only)}
no_compile = {b(cfg.hyperflare.no_compile)}
mtp_draft_tokens = {cfg.hyperflare.mtp_draft_tokens}
fixed_drafts = {b(cfg.hyperflare.fixed_drafts)}
kv_memory_limit = {q(cfg.hyperflare.kv_memory_limit)}
extra_export_args = {q(cfg.hyperflare.extra_export_args)}
extra_serve_args = {q(cfg.hyperflare.extra_serve_args)}

[eval]
dev_command = {q(cfg.eval.dev_command)}
heldout_command = {q(cfg.eval.heldout_command)}
heldout_sha256 = {q(cfg.eval.heldout_sha256)}
verifier_files = [{vfiles}]
run_angelx_tasks = {b(cfg.eval.run_angelx_tasks)}
angelx_task_limit = {cfg.eval.angelx_task_limit}
run_throughput_probe = {b(cfg.eval.run_throughput_probe)}
concurrency_levels = [{concs}]
capture_logits = {b(cfg.eval.capture_logits)}
server_ready_timeout_s = {cfg.eval.server_ready_timeout_s}
eval_timeout_s = {cfg.eval.eval_timeout_s}
max_tokens = {cfg.eval.max_tokens}
temperature = {cfg.eval.temperature}
"""


def build_scaffold_config(
    *,
    name: str = "angelx-rtx-hypertuner",
    budget_usd: float = 10.0,
    goal: str = "Maximize executable Pass@1 and SM120 tok/s with zero quality loss",
    base_model: str = "thinkingmachines/Inkling-2-Mini",
    mode: str = "inference",
    gpu: str = "RTX-PRO-6000",
) -> HypertunerConfig:
    preset = MODEL_PRESETS.get(base_model, {})
    resolved_base = preset.get("base_id", base_model)
    cfg = HypertunerConfig(
        name=re.sub(r"[^a-zA-Z0-9_.-]+", "-", name).strip("-") or "angelx-rtx-hypertuner",
        mode=mode,
        goal=GoalConfig(
            objective=goal,
            require_zero_loss_parity=(mode == "inference"),
        ),
        modal=ModalConfig(gpu=gpu),
        budget=BudgetConfig(
            max_budget_usd=round(float(budget_usd), 2),
            max_burst_usd=round(min(3.50, float(budget_usd) * 0.45), 2),
        ),
        model=ModelConfig(
            base_id=resolved_base,
            revision=str(preset.get("revision", "main")),
            recipe=str(preset.get("recipe", "auto")),
            served_name=str(preset.get("served_name", resolved_base.split("/")[-1].lower())),
            weight_format=str(preset.get("weight_format", "bf16")),
        ),
        training=TrainingConfig(enabled=(mode in ("finetune", "joint"))),
        hyperflare=HyperflareConfig(
            max_concurrency=int(preset.get("max_concurrency", 8)),
            prefill_chunk_size=int(preset.get("prefill_chunk_size", 4096)),
            speculative_graph_budget=int(preset.get("speculative_graph_budget", 0)),
            mtp_only=bool(preset.get("mtp_only", False)),
            no_compile=bool(preset.get("no_compile", False)),
            mtp_draft_tokens=int(preset.get("mtp_draft_tokens", 0)),
            language_model_only=bool(preset.get("language_model_only", True)),
        ),
    )
    validate_config(cfg)
    return cfg
