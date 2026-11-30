"""Image A worker: Tinker-style multi-verifier on-policy GRPO LoRA trainer.

Samples groups of G completions per prompt, scores each rollout via a user-supplied
executable verifier function `score_rollout(task, text) -> (reward: float, reason: str)`,
computes group-relative normalized advantages, and updates compact LoRA adapters with
KL penalty against the reference policy.
"""
from __future__ import annotations

import importlib.util
import json
import time
from pathlib import Path
from typing import Any, Callable


def _load_verifier(module_path: Path) -> Callable[[dict[str, Any], str], tuple[float, str]]:
    spec = importlib.util.spec_from_file_location("supermodal_user_verifier", str(module_path))
    if spec is None or spec.loader is None:
        raise ImportError(f"Could not import verifier module from {module_path}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    fn = getattr(mod, "score_rollout", None)
    if not callable(fn):
        raise ValueError(f"Verifier module {module_path} must expose callable score_rollout(task, text) -> (float, str)")
    return fn


def run_grpo_lora(
    *,
    base_model_dir: Path,
    tasks_jsonl: Path,
    verifier_module_path: Path,
    output_adapter_dir: Path,
    merged_output_dir: Path,
    cfg: dict[str, Any],
    init_adapter_dir: Path | None = None,
) -> dict[str, Any]:
    import torch
    import torch.nn.functional as F
    from peft import LoraConfig, PeftModel, get_peft_model
    from transformers import AutoModelForCausalLM, AutoTokenizer

    t0 = time.perf_counter()
    score_fn = _load_verifier(verifier_module_path)
    tasks = [json.loads(line) for line in tasks_jsonl.read_text(encoding="utf-8").splitlines() if line.strip()]
    if not tasks:
        raise ValueError(f"No GRPO tasks found in {tasks_jsonl}")

    tokenizer = AutoTokenizer.from_pretrained(str(base_model_dir), trust_remote_code=True)
    if tokenizer.pad_token is None:
        tokenizer.pad_token = tokenizer.eos_token

    base = AutoModelForCausalLM.from_pretrained(
        str(base_model_dir),
        torch_dtype=torch.bfloat16,
        device_map="cuda:0",
        trust_remote_code=True,
    )
    if init_adapter_dir and init_adapter_dir.is_dir():
        model = PeftModel.from_pretrained(base, str(init_adapter_dir), is_trainable=True)
    else:
        lora_cfg = LoraConfig(
            r=int(cfg.get("lora_rank", 32)),
            lora_alpha=int(cfg.get("lora_alpha", 64)),
            lora_dropout=float(cfg.get("lora_dropout", 0.05)),
            target_modules=list(cfg.get("target_modules", ["q_proj", "k_proj", "v_proj", "o_proj"])),
            bias="none",
            task_type="CAUSAL_LM",
        )
        model = get_peft_model(base, lora_cfg)

    group_size = max(2, int(cfg.get("grpo_group_size", 4)))
    steps = max(1, int(cfg.get("grpo_steps", 20)))
    kl_coef = float(cfg.get("grpo_kl_coef", 0.04))
    lr = float(cfg.get("learning_rate", 2e-5))
    max_new_tokens = int(cfg.get("grpo_max_new_tokens", 512))

    optimizer = torch.optim.AdamW([p for p in model.parameters() if p.requires_grad], lr=lr)

    rewards_history: list[float] = []
    updates = 0

    for step in range(steps):
        task = tasks[step % len(tasks)]
        prompt_text = task.get("prompt_rendered") or task.get("prompt", "")
        if not task.get("prompt_rendered") and task.get("messages"):
            prompt_text = tokenizer.apply_chat_template(task["messages"], tokenize=False, add_generation_prompt=True)

        inp = tokenizer(prompt_text, return_tensors="pt").to("cuda:0")
        prompt_len = inp["input_ids"].shape[1]

        model.eval()
        with torch.no_grad():
            gen = model.generate(
                **inp,
                do_sample=True,
                temperature=0.8,
                top_p=0.95,
                num_return_sequences=group_size,
                max_new_tokens=max_new_tokens,
                pad_token_id=tokenizer.pad_token_id,
            )

        rewards = []
        for g in range(group_size):
            comp_ids = gen[g, prompt_len:]
            text = tokenizer.decode(comp_ids, skip_special_tokens=True)
            rw, _ = score_fn(task, text)
            rewards.append(float(rw))
        rewards_history.extend(rewards)

        mean_r = sum(rewards) / len(rewards)
        std_r = (sum((r - mean_r) ** 2 for r in rewards) / len(rewards)) ** 0.5
        if std_r < 1e-6:
            continue  # Zero-variance group carries no GRPO gradient signal

        advs = [(r - mean_r) / (std_r + 1e-6) for r in rewards]

        model.train()
        optimizer.zero_grad(set_to_none=True)
        total_loss = torch.tensor(0.0, device="cuda:0")
        for g in range(group_size):
            seq = gen[g : g + 1]
            logits = model(input_ids=seq).logits[:, prompt_len - 1 : -1, :]
            target = seq[:, prompt_len:]
            logp = F.log_softmax(logits.float(), dim=-1).gather(-1, target.unsqueeze(-1)).squeeze(-1)
            with torch.no_grad(), model.disable_adapter():
                ref_logits = model(input_ids=seq).logits[:, prompt_len - 1 : -1, :]
                ref_logp = F.log_softmax(ref_logits.float(), dim=-1).gather(-1, target.unsqueeze(-1)).squeeze(-1)
            kl = (torch.exp(ref_logp - logp) - (ref_logp - logp) - 1.0).mean()
            pg_loss = -(advs[g] * logp.mean()) + kl_coef * kl
            (pg_loss / group_size).backward()
            total_loss = total_loss + pg_loss.detach() / group_size

        torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
        optimizer.step()
        updates += 1

    output_adapter_dir.mkdir(parents=True, exist_ok=True)
    model.save_pretrained(str(output_adapter_dir))
    tokenizer.save_pretrained(str(output_adapter_dir))

    merged_path = None
    if bool(cfg.get("merge_before_export", True)):
        merged = model.merge_and_unload()
        merged_output_dir.mkdir(parents=True, exist_ok=True)
        merged.save_pretrained(str(merged_output_dir), safe_serialization=True)
        tokenizer.save_pretrained(str(merged_output_dir))
        merged_path = str(merged_output_dir)

    return {
        "method": "grpo_lora",
        "steps": steps,
        "updates": updates,
        "group_size": group_size,
        "mean_reward": round(sum(rewards_history) / max(1, len(rewards_history)), 4),
        "adapter_dir": str(output_adapter_dir),
        "merged_dir": merged_path,
        "train_secs": round(time.perf_counter() - t0, 2),
    }
