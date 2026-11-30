"""Image A worker: Tinker-style BF16/LoRA SFT fine-tuning + merge for Hyperflare export.

Features:
- Universal Hugging Face loader supporting both `*ForConditionalGeneration` (e.g. Gemma 4)
  and `*ForCausalLM` architectures without losing multimodal/config metadata.
- Assistant-turn-only loss masking (Tinker discipline).
- Cosine LR schedule with linear warmup, gradient checkpointing, bf16 training on SM120 96GB.
- Saves compact LoRA adapter (ZERO Adam optimizer states persisted to Volume v2).
- Merges LoRA delta into HF safetensors + preserves base config/tokenizer/README metadata
  so `ignition export` validates and compiles the merged checkpoint seamlessly.
- Explicitly detects pre-quantized NVFP4/MXFP8 checkpoints and fails fast with exact guidance.
"""
from __future__ import annotations

import json
import math
import shutil
import time
from pathlib import Path
from typing import Any


def _load_jsonl(path: Path) -> list[dict[str, Any]]:
    rows = []
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if line:
            rows.append(json.loads(line))
    return rows


def _check_weight_format(model_dir: Path, declared_format: str) -> dict[str, Any]:
    cfg_path = model_dir / "config.json"
    raw: dict[str, Any] = {}
    if cfg_path.is_file():
        raw = json.loads(cfg_path.read_text(encoding="utf-8"))
        qcfg = raw.get("quantization_config") or {}
        qmethod = str(qcfg.get("quant_method", "")).lower()
        if qmethod in ("modelopt", "nvfp4", "fp4", "mxfp8") or declared_format in ("nvfp4", "nvfp4_mxfp8"):
            raise RuntimeError(
                f"Base checkpoint {model_dir.name} is pre-quantized ({qmethod or declared_format}). "
                "Direct BF16 LoRA merge requires a BF16 base checkpoint (e.g., google/gemma-4-E2B-it, "
                "google/gemma-4-E4B-it, google/gemma-4-12B-it) OR a dequant->merge->requant pass. "
                "For pre-quantized checkpoints, use mode='inference' (kernel/recipe/MTP sweep) or supply a BF16 base."
            )
    return raw


def _load_base_model(base_model_dir: Path, raw_cfg: dict[str, Any], torch_mod):
    from transformers import AutoModelForCausalLM

    archs = raw_cfg.get("architectures") or []
    is_cond_gen = any(str(a).endswith("ForConditionalGeneration") for a in archs)
    if is_cond_gen:
        try:
            from transformers import AutoModelForImageTextToText

            return AutoModelForImageTextToText.from_pretrained(
                str(base_model_dir),
                dtype=torch_mod.bfloat16,
                device_map="cuda:0",
                trust_remote_code=True,
            )
        except Exception as exc:  # noqa: BLE001
            print(f"[train_lora] AutoModelForImageTextToText fallback ({exc}); trying AutoModelForCausalLM", flush=True)
    return AutoModelForCausalLM.from_pretrained(
        str(base_model_dir),
        dtype=torch_mod.bfloat16,
        device_map="cuda:0",
        trust_remote_code=True,
    )


def _sync_base_metadata(base_model_dir: Path, merged_output_dir: Path) -> None:
    """Ensure merged checkpoint retains base README/LICENSE/processor/chat_template files required by Ignition."""
    for p in base_model_dir.iterdir():
        if not p.is_file():
            continue
        if p.suffix in (".safetensors", ".bin", ".pt"):
            continue
        if p.name == "model.safetensors.index.json":
            continue
        dst = merged_output_dir / p.name
        if not dst.exists() or p.name in ("config.json", "README.md", "LICENSE", "chat_template.jinja"):
            shutil.copyfile(p, dst)


def run_sft_lora(
    *,
    base_model_dir: Path,
    train_jsonl: Path,
    eval_jsonl: Path | None,
    output_adapter_dir: Path,
    merged_output_dir: Path,
    cfg: dict[str, Any],
    weight_format: str = "bf16",
) -> dict[str, Any]:
    """Run LoRA SFT on GPU inside Image A and optionally merge into HF safetensors."""
    raw_cfg = _check_weight_format(base_model_dir, weight_format)

    import torch
    from peft import LoraConfig, get_peft_model
    from transformers import AutoTokenizer

    t0 = time.perf_counter()
    train_rows = _load_jsonl(train_jsonl)
    if not train_rows:
        raise ValueError(f"Empty training dataset: {train_jsonl}")

    tokenizer = AutoTokenizer.from_pretrained(str(base_model_dir), trust_remote_code=True)
    if tokenizer.pad_token is None:
        tokenizer.pad_token = tokenizer.eos_token

    max_seq_len = int(cfg.get("max_seq_len", 4096))
    assistant_only = bool(cfg.get("assistant_loss_only", True))

    def _encode_row(row: dict[str, Any]) -> tuple[list[int], list[int]]:
        msgs = row.get("messages")
        if msgs:
            full_text = tokenizer.apply_chat_template(msgs, tokenize=False, add_generation_prompt=False)
            full_ids = tokenizer(full_text, truncation=True, max_length=max_seq_len, add_special_tokens=False)["input_ids"]
            labels = list(full_ids)
            if assistant_only and len(msgs) >= 2 and msgs[-1].get("role") == "assistant":
                prefix_text = tokenizer.apply_chat_template(msgs[:-1], tokenize=False, add_generation_prompt=True)
                prefix_ids = tokenizer(prefix_text, truncation=True, max_length=max_seq_len, add_special_tokens=False)["input_ids"]
                cut = min(len(prefix_ids), len(labels))
                for i in range(cut):
                    labels[i] = -100
            return full_ids, labels
        prompt = str(row.get("prompt", ""))
        completion = str(row.get("completion", ""))
        p_ids = tokenizer(prompt, add_special_tokens=True)["input_ids"]
        c_ids = tokenizer(completion + (tokenizer.eos_token or ""), add_special_tokens=False)["input_ids"]
        ids = (p_ids + c_ids)[:max_seq_len]
        labels = ([-100] * len(p_ids) + c_ids)[:max_seq_len] if assistant_only else list(ids)
        return ids, labels

    encoded = [_encode_row(r) for r in train_rows]
    encoded = [(x, y) for x, y in encoded if any(t != -100 for t in y)]
    if not encoded:
        raise ValueError("No trainable tokens left after assistant-turn loss masking.")

    model = _load_base_model(base_model_dir, raw_cfg, torch)
    if hasattr(model, "config") and hasattr(model.config, "use_cache"):
        model.config.use_cache = False
    if hasattr(model, "gradient_checkpointing_enable"):
        try:
            model.gradient_checkpointing_enable()
        except Exception:  # noqa: BLE001
            pass

    # Scope LoRA target modules strictly to language_model linear layers when multimodal
    requested_targets = list(cfg.get("target_modules", ["q_proj", "k_proj", "v_proj", "o_proj"]))
    named_linears = [
        name
        for name, mod in model.named_modules()
        if isinstance(mod, torch.nn.Linear)
        and any(name.endswith(f".{t}") or name == t for t in requested_targets)
        and "vision" not in name
        and "audio" not in name
        and "embed_vision" not in name
        and "embed_audio" not in name
    ]
    if not named_linears:
        target_spec: Any = requested_targets
    else:
        target_spec = named_linears

    lora_cfg = LoraConfig(
        r=int(cfg.get("lora_rank", 32)),
        lora_alpha=int(cfg.get("lora_alpha", 64)),
        lora_dropout=float(cfg.get("lora_dropout", 0.05)),
        target_modules=target_spec,
        bias="none",
        task_type="CAUSAL_LM",
    )
    model = get_peft_model(model, lora_cfg)
    trainable = sum(p.numel() for p in model.parameters() if p.requires_grad)
    total_params = sum(p.numel() for p in model.parameters())
    print(f"[train_lora] Trainable params: {trainable:,} / {total_params:,} ({100.0 * trainable / max(1, total_params):.2f}%)", flush=True)
    model.train()

    lr = float(cfg.get("learning_rate", 1e-4))
    epochs = int(cfg.get("epochs", 2))
    batch_size = max(1, int(cfg.get("batch_size", 4)))
    grad_accum = max(1, int(cfg.get("grad_accum", 4)))
    warmup_ratio = float(cfg.get("warmup_ratio", 0.03))

    optimizer = torch.optim.AdamW(
        [p for p in model.parameters() if p.requires_grad],
        lr=lr,
        weight_decay=0.01,
    )

    total_micro = epochs * math.ceil(len(encoded) / batch_size)
    total_steps = max(1, math.ceil(total_micro / grad_accum))
    warmup_steps = int(total_steps * warmup_ratio)

    def _lr_for_step(step: int) -> float:
        if step < warmup_steps:
            return lr * max(0.05, (step + 1) / max(1, warmup_steps))
        prog = (step - warmup_steps) / max(1, total_steps - warmup_steps)
        return lr * (0.1 + 0.9 * 0.5 * (1.0 + math.cos(math.pi * min(1.0, prog))))

    pad_id = tokenizer.pad_token_id if tokenizer.pad_token_id is not None else 0
    losses: list[float] = []
    opt_step = 0
    micro = 0
    optimizer.zero_grad(set_to_none=True)

    for epoch in range(epochs):
        for i in range(0, len(encoded), batch_size):
            batch = encoded[i : i + batch_size]
            max_len = max(len(x) for x, _ in batch)
            input_ids = torch.tensor(
                [x + [pad_id] * (max_len - len(x)) for x, _ in batch], dtype=torch.long, device="cuda:0"
            )
            attn_mask = torch.tensor(
                [[1] * len(x) + [0] * (max_len - len(x)) for x, _ in batch], dtype=torch.long, device="cuda:0"
            )
            labels = torch.tensor(
                [y + [-100] * (max_len - len(y)) for _, y in batch], dtype=torch.long, device="cuda:0"
            )
            out = model(input_ids=input_ids, attention_mask=attn_mask, labels=labels)
            loss = out.loss / grad_accum
            loss.backward()
            losses.append(float(out.loss.detach().cpu().item()))
            micro += 1
            if micro % grad_accum == 0 or (epoch == epochs - 1 and i + batch_size >= len(encoded)):
                cur_lr = _lr_for_step(opt_step)
                for pg in optimizer.param_groups:
                    pg["lr"] = cur_lr
                torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
                optimizer.step()
                optimizer.zero_grad(set_to_none=True)
                opt_step += 1
        print(
            f"[train_lora] epoch {epoch + 1}/{epochs} done | last_loss={losses[-1]:.4f} | steps={opt_step}",
            flush=True,
        )

    output_adapter_dir.mkdir(parents=True, exist_ok=True)
    model.save_pretrained(str(output_adapter_dir))
    tokenizer.save_pretrained(str(output_adapter_dir))

    merged_path: str | None = None
    if bool(cfg.get("merge_before_export", True)):
        print("[train_lora] Merging LoRA adapter into BF16 safetensors...", flush=True)
        merged = model.merge_and_unload()
        if merged_output_dir.exists():
            shutil.rmtree(merged_output_dir)
        merged_output_dir.mkdir(parents=True, exist_ok=True)
        merged.save_pretrained(str(merged_output_dir), safe_serialization=True)
        tokenizer.save_pretrained(str(merged_output_dir))
        _sync_base_metadata(base_model_dir, merged_output_dir)
        merged_path = str(merged_output_dir)
        print(f"[train_lora] Merged checkpoint saved to {merged_path}", flush=True)

    return {
        "method": "sft_lora",
        "examples": len(encoded),
        "trainable_params": trainable,
        "total_params": total_params,
        "epochs": epochs,
        "optimizer_steps": opt_step,
        "loss_first": round(losses[0], 4),
        "loss_last": round(losses[-1], 4),
        "loss_mean": round(sum(losses) / len(losses), 4),
        "adapter_dir": str(output_adapter_dir),
        "merged_dir": merged_path,
        "train_secs": round(time.perf_counter() - t0, 2),
    }
