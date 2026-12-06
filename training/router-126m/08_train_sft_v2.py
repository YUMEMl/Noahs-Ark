#!/usr/bin/env python3
"""
Track 2 v2 Step v2-3.2: Full-Parameter Multi-Turn ChatML SFT on 125.86M Qwen3 v2 (2048 ctx).

Features:
- Loads read-only `checkpoints/pretrain_175m/best.pt` (never overwrites pretrained weights).
- Strict multi-turn loss masking: ONLY assistant response tokens + trailing `<|im_end|>` get loss;
  ALL system/user turns and `<|im_start|>assistant\n` headers are masked with `-100`.
- Mandatory unit assertion verifying multi-turn mask exactness on a 3-turn sample BEFORE training.
- Conservative full fine-tuning (`max_lr=7e-5 -> 7e-6`, warmup 10%, cosine, wd=0.05, epochs=3, eff_batch=16,
  FP16 AMP + Fused AdamW + gradient checkpointing) to preserve 126M pretrained capability.
- Evaluates category Val Loss + held-out `router_val_60` (both SYS_ROUTER_V2 & SYS_ROUTER_V1) each epoch.
- Exports best checkpoint to `sft/best_hf/` (`max_position_embeddings=2048`, `eos_token="<|im_end|>"`,
  ChatML `chat_template`) and verifies exact numerical equivalence with `AutoModelForCausalLM`.
"""
from __future__ import annotations

import json
import math
import random
import shutil
import time
from collections import Counter
import os
from pathlib import Path
from typing import Any

import torch
from safetensors.torch import save_file as save_safetensors
from tokenizers import Tokenizer
from transformers import AutoModelForCausalLM, AutoTokenizer

from model_v2 import Qwen3V2Config, Qwen3V2ForCausalLM

ROOT = Path(os.environ.get("NOAHS_ARK_WORK_DIR", str(Path(__file__).resolve().parent)))
PRETRAIN_BEST = ROOT / "checkpoints" / "pretrain_175m" / "best.pt"
TOK_DIR = ROOT / "tokenizer"
SFT_DIR = ROOT / "sft"
TRAIN_JSONL = SFT_DIR / "sft_train_v2.jsonl"
VAL_JSONL = SFT_DIR / "sft_val_v2.jsonl"
ROUTER_VAL_V2 = SFT_DIR / "router_val_60_v2.jsonl"
V1_ROUTER_VAL = Path(os.environ.get("NOAHS_ARK_ROUTER_VAL", str(ROOT / "eval" / "router_val_60.jsonl")))
BEST_PT = SFT_DIR / "best.pt"
BEST_HF_DIR = SFT_DIR / "best_hf"
REPORT_JSON = SFT_DIR / "sft_train_v2_report.json"

PAD_ID = 1
EOS_IM_END_ID = 3
MAX_SEQ_LEN = 1536

EPOCHS = 3
MICRO_BATCH = 4
GRAD_ACCUM = 4          # Effective batch = 16
MAX_LR = 7.0e-5
MIN_LR = 7.0e-6
WARMUP_RATIO = 0.10
WEIGHT_DECAY = 0.05
GRAD_CLIP = 1.0
SEED = 42

CHATML_TEMPLATE = (
    "{% for message in messages %}"
    "<|im_start|>{{ message['role'] }}\n"
    "{{ message['content'] }}<|im_end|>\n"
    "{% endfor %}"
    "{% if add_generation_prompt %}<|im_start|>assistant\n{% endif %}"
)


def encode_multiturn_example(tok: Tokenizer, messages: list[dict[str, str]]) -> tuple[list[int], list[int]]:
    """
    Build causal shifted (input_ids, labels) for arbitrary 1..N-turn ChatML conversations.
    ONLY assistant response tokens + their closing `<|im_end|>` are unmasked;
    ALL system/user tokens, separators, and `<|im_start|>assistant\n` headers are `-100`.
    """
    full_ids: list[int] = []
    target_unmasked: list[bool] = []  # Aligned with full_ids positions

    for idx, msg in enumerate(messages):
        role = msg["role"]
        content = msg["content"]
        prefix_nl = "\n" if idx > 0 else ""

        if role == "assistant":
            hdr_ids = tok.encode(f"{prefix_nl}<|im_start|>assistant\n").ids
            body_ids = tok.encode(f"{content}<|im_end|>").ids
            assert body_ids and body_ids[-1] == EOS_IM_END_ID, f"Assistant turn missing <|im_end|>: {body_ids[-3:]}"
            full_ids.extend(hdr_ids)
            target_unmasked.extend([False] * len(hdr_ids))
            full_ids.extend(body_ids)
            target_unmasked.extend([True] * len(body_ids))
        else:
            turn_ids = tok.encode(f"{prefix_nl}<|im_start|>{role}\n{content}<|im_end|>").ids
            full_ids.extend(turn_ids)
            target_unmasked.extend([False] * len(turn_ids))

    if len(full_ids) > MAX_SEQ_LEN + 1:
        full_ids = full_ids[: MAX_SEQ_LEN + 1]
        target_unmasked = target_unmasked[: MAX_SEQ_LEN + 1]

    # model_v2.py computes cross_entropy(logits[t], labels[t]) without internal shift:
    # input_ids[t] = full_ids[t] predicts labels[t] = full_ids[t + 1]
    input_ids = full_ids[:-1]
    labels = [
        full_ids[t + 1] if target_unmasked[t + 1] else -100
        for t in range(len(full_ids) - 1)
    ]
    assert any(v != -100 for v in labels), "All labels masked!"
    return input_ids, labels


def verify_multiturn_mask_unit_test(tok: Tokenizer) -> None:
    """Mandatory unit assertion verifying strict assistant-only masking across 3 turns."""
    sample_msgs = [
        {"role": "system", "content": "SYS_SECRET_HEADER"},
        {"role": "user", "content": "USER_TURN_1"},
        {"role": "assistant", "content": "ASST_REPLY_1"},
        {"role": "user", "content": "USER_TURN_2"},
        {"role": "assistant", "content": "ASST_REPLY_2"},
        {"role": "user", "content": "USER_TURN_3"},
        {"role": "assistant", "content": "ASST_REPLY_3"},
    ]
    inp, lbl = encode_multiturn_example(tok, sample_msgs)
    assert len(inp) == len(lbl)
    unmasked_ids = [t for t in lbl if t != -100]
    decoded_unmasked = tok.decode(unmasked_ids, skip_special_tokens=False)
    expected = "ASST_REPLY_1<|im_end|>ASST_REPLY_2<|im_end|>ASST_REPLY_3<|im_end|>"
    assert decoded_unmasked == expected, f"Mask leak detected!\nGot     : {decoded_unmasked!r}\nExpected: {expected!r}"
    for forbidden in ("SYS_SECRET_HEADER", "USER_TURN_1", "USER_TURN_2", "USER_TURN_3", "<|im_start|>"):
        assert forbidden not in decoded_unmasked, f"Forbidden token leaked into loss: {forbidden}"
    print("[UnitTest PASS] Multi-turn strict masking verified across 3 turns (0 leaked prompt/header tokens).", flush=True)


def load_encoded_dataset(path: Path, tok: Tokenizer) -> list[tuple[list[int], list[int], str]]:
    items = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        rec = json.loads(line)
        inp, lbl = encode_multiturn_example(tok, rec["messages"])
        items.append((inp, lbl, rec["category"]))
    return items


def collate_batch(
    batch: list[tuple[list[int], list[int], str]], device: torch.device
) -> tuple[torch.Tensor, torch.Tensor]:
    max_len = max(len(x[0]) for x in batch)
    bs = len(batch)
    x_t = torch.full((bs, max_len), PAD_ID, dtype=torch.long)
    y_t = torch.full((bs, max_len), -100, dtype=torch.long)
    for i, (inp, lbl, _) in enumerate(batch):
        L = len(inp)
        x_t[i, :L] = torch.tensor(inp, dtype=torch.long)
        y_t[i, :L] = torch.tensor(lbl, dtype=torch.long)
    return x_t.to(device, non_blocking=True), y_t.to(device, non_blocking=True)


@torch.inference_mode()
def evaluate_val_loss(
    model: Qwen3V2ForCausalLM,
    val_data: list[tuple[list[int], list[int], str]],
    device: torch.device,
) -> dict[str, float]:
    model.eval()
    total_nll = 0.0
    total_tok = 0
    cat_nll: dict[str, float] = {}
    cat_tok: dict[str, int] = {}

    for i in range(0, len(val_data), MICRO_BATCH):
        chunk = val_data[i : i + MICRO_BATCH]
        x, y = collate_batch(chunk, device)
        with torch.amp.autocast("cuda", dtype=torch.float16):
            logits = model(x)["logits"].to(torch.float32)
        loss_flat = torch.nn.functional.cross_entropy(
            logits.view(-1, model.config.vocab_size),
            y.view(-1),
            ignore_index=-100,
            reduction="none",
        ).view(y.shape)
        valid_mask = y != -100
        total_nll += float(loss_flat[valid_mask].sum().item())
        total_tok += int(valid_mask.sum().item())
        for bi, (_, _, cat) in enumerate(chunk):
            m = valid_mask[bi]
            cat_nll[cat] = cat_nll.get(cat, 0.0) + float(loss_flat[bi][m].sum().item())
            cat_tok[cat] = cat_tok.get(cat, 0) + int(m.sum().item())

    mean_loss = total_nll / max(1, total_tok)
    res: dict[str, float] = {
        "val_loss": round(mean_loss, 4),
        "val_ppl": round(math.exp(min(20.0, mean_loss)), 2),
        "val_resp_tokens": total_tok,
    }
    for cat in sorted(cat_nll.keys()):
        res[f"val_loss_{cat}"] = round(cat_nll[cat] / max(1, cat_tok[cat]), 4)
    model.train()
    return res


@torch.inference_mode()
def evaluate_router_60(
    model: Qwen3V2ForCausalLM,
    tok: Tokenizer,
    router_items: list[dict[str, Any]],
    device: torch.device,
) -> dict[str, Any]:
    model.eval()
    valid_json = 0
    correct = 0
    per_class_ok: Counter[str] = Counter()
    per_class_tot: Counter[str] = Counter()

    for rec in router_items:
        sys_p = rec["messages"][0]["content"] if "messages" in rec else rec["system"]
        user_p = rec["messages"][1]["content"] if "messages" in rec else rec["user"]
        gt_route = rec["sub"]
        prompt_text = (
            f"<|im_start|>system\n{sys_p}<|im_end|>\n"
            f"<|im_start|>user\n{user_p}<|im_end|>\n"
            f"<|im_start|>assistant\n"
        )
        ids = tok.encode(prompt_text).ids
        inp = torch.tensor([ids], dtype=torch.long, device=device)
        gen = model.generate(inp, max_new_tokens=20, temperature=0.0, top_p=1.0, eos_token_id=EOS_IM_END_ID)
        new_ids = gen[0, len(ids) :].tolist()
        if new_ids and new_ids[-1] == EOS_IM_END_ID:
            new_ids = new_ids[:-1]
        pred_text = tok.decode(new_ids, skip_special_tokens=True).strip()
        per_class_tot[gt_route] += 1
        try:
            obj = json.loads(pred_text)
            if isinstance(obj, dict) and set(obj.keys()) == {"route"} and obj["route"] in ("chat", "code", "rag", "agent"):
                valid_json += 1
                if obj["route"] == gt_route:
                    correct += 1
                    per_class_ok[gt_route] += 1
        except Exception:
            pass

    n = len(router_items)
    model.train()
    return {
        "n": n,
        "valid_json_rate": round(100.0 * valid_json / max(1, n), 2),
        "accuracy_pct": round(100.0 * correct / max(1, n), 2),
        "correct": correct,
        "per_class_acc": {
            k: round(100.0 * per_class_ok[k] / max(1, per_class_tot[k]), 1)
            for k in ("chat", "code", "rag", "agent")
        },
    }


def export_and_verify_hf(
    model: Qwen3V2ForCausalLM,
    cfg: Qwen3V2Config,
    export_dir: Path,
    device: torch.device,
) -> dict[str, Any]:
    if export_dir.exists():
        shutil.rmtree(export_dir)
    export_dir.mkdir(parents=True, exist_ok=True)

    sd_raw = model.state_dict()
    sd_save = {}
    for k, v in sd_raw.items():
        if cfg.tie_word_embeddings and k == "lm_head.weight":
            continue
        sd_save[k] = v.detach().to(dtype=torch.float16, device="cpu").contiguous()

    save_safetensors(sd_save, str(export_dir / "model.safetensors"))

    hf_cfg = cfg.to_hf_qwen3_config_dict()
    hf_cfg["torch_dtype"] = "float16"
    hf_cfg["eos_token_id"] = EOS_IM_END_ID
    hf_cfg["pad_token_id"] = PAD_ID
    (export_dir / "config.json").write_text(json.dumps(hf_cfg, ensure_ascii=False, indent=2), encoding="utf-8")

    shutil.copy2(TOK_DIR / "tokenizer.json", export_dir / "tokenizer.json")
    tok_cfg = json.loads((TOK_DIR / "tokenizer_config.json").read_text(encoding="utf-8"))
    tok_cfg["eos_token"] = "<|im_end|>"
    tok_cfg["pad_token"] = "<|pad|>"
    tok_cfg["bos_token"] = None
    tok_cfg["chat_template"] = CHATML_TEMPLATE
    tok_cfg["added_tokens_decoder"] = {
        "0": {"content": "<|endoftext|>", "lstrip": False, "normalized": False, "rstrip": False, "single_word": False, "special": True},
        "1": {"content": "<|pad|>", "lstrip": False, "normalized": False, "rstrip": False, "single_word": False, "special": True},
        "2": {"content": "<|im_start|>", "lstrip": False, "normalized": False, "rstrip": False, "single_word": False, "special": True},
        "3": {"content": "<|im_end|>", "lstrip": False, "normalized": False, "rstrip": False, "single_word": False, "special": True},
        "4": {"content": "<think>", "lstrip": False, "normalized": False, "rstrip": False, "single_word": False, "special": True},
        "5": {"content": "</think>", "lstrip": False, "normalized": False, "rstrip": False, "single_word": False, "special": True},
    }
    (export_dir / "tokenizer_config.json").write_text(json.dumps(tok_cfg, ensure_ascii=False, indent=2), encoding="utf-8")

    hf_tok = AutoTokenizer.from_pretrained(str(export_dir))
    rendered = hf_tok.apply_chat_template(
        [{"role": "system", "content": "sys"}, {"role": "user", "content": "こんにちは"}, {"role": "assistant", "content": "はい"}, {"role": "user", "content": "次"}],
        tokenize=False,
        add_generation_prompt=True,
    )
    expected = "<|im_start|>system\nsys<|im_end|>\n<|im_start|>user\nこんにちは<|im_end|>\n<|im_start|>assistant\nはい<|im_end|>\n<|im_start|>user\n次<|im_end|>\n<|im_start|>assistant\n"
    assert rendered == expected, f"Multi-turn chat_template mismatch:\n{rendered!r}"

    hf_model = AutoModelForCausalLM.from_pretrained(str(export_dir), dtype=torch.float32).to(device).eval()

    scratch_eval = Qwen3V2ForCausalLM(cfg)
    scratch_eval.load_state_dict({k: v.to(torch.float32) for k, v in sd_save.items()}, strict=False)
    if cfg.tie_word_embeddings:
        scratch_eval.lm_head.weight = scratch_eval.model.embed_tokens.weight
    scratch_eval = scratch_eval.to(device).eval()

    ids = hf_tok.encode(rendered, add_special_tokens=False)
    inp = torch.tensor([ids], dtype=torch.long, device=device)
    with torch.inference_mode():
        ls = scratch_eval(inp)["logits"].to(torch.float32)
        lh = hf_model(inp).logits.to(torch.float32)
        max_diff = float((ls - lh).abs().max().item())
        mean_diff = float((ls - lh).abs().mean().item())
        top1_match = bool(torch.equal(ls.argmax(dim=-1), lh.argmax(dim=-1)))

    return {
        "export_dir": str(export_dir),
        "safetensors_mb": round((export_dir / "model.safetensors").stat().st_size / (1024**2), 2),
        "hf_model_class": type(hf_model).__name__,
        "max_position_embeddings": hf_model.config.max_position_embeddings,
        "eos_token": hf_tok.eos_token,
        "eos_token_id": hf_tok.eos_token_id,
        "chat_template_exact_match": True,
        "logits_max_abs_diff": max_diff,
        "logits_mean_abs_diff": mean_diff,
        "top1_exact_match": top1_match,
        "passed": (max_diff < 1e-4) and top1_match and (hf_tok.eos_token_id == EOS_IM_END_ID),
    }


def main() -> None:
    random.seed(SEED)
    torch.manual_seed(SEED)
    torch.cuda.manual_seed_all(SEED)
    device = torch.device("cuda:0")

    tok = Tokenizer.from_file(str(TOK_DIR / "tokenizer.json"))
    verify_multiturn_mask_unit_test(tok)

    train_data = load_encoded_dataset(TRAIN_JSONL, tok)
    val_data = load_encoded_dataset(VAL_JSONL, tok)
    router_v2_items = [json.loads(l) for l in ROUTER_VAL_V2.read_text(encoding="utf-8").splitlines() if l.strip()]
    router_v1_items = [json.loads(l) for l in V1_ROUTER_VAL.read_text(encoding="utf-8").splitlines() if l.strip()]

    ckpt = torch.load(PRETRAIN_BEST, map_location=device, weights_only=False)
    cfg = Qwen3V2Config(**ckpt["config"])
    model = Qwen3V2ForCausalLM(cfg).to(device)
    model.load_state_dict(ckpt["model_state_dict"], strict=True)
    if cfg.tie_word_embeddings:
        model.lm_head.weight = model.model.embed_tokens.weight
    model.set_gradient_checkpointing(True)

    decay_p, nodecay_p = [], []
    seen: set[int] = set()
    for _, p in model.named_parameters():
        if p.data_ptr() in seen:
            continue
        seen.add(p.data_ptr())
        (decay_p if p.ndim >= 2 else nodecay_p).append(p)

    optimizer = torch.optim.AdamW(
        [{"params": decay_p, "weight_decay": WEIGHT_DECAY}, {"params": nodecay_p, "weight_decay": 0.0}],
        lr=MAX_LR,
        betas=(0.9, 0.95),
        eps=1e-8,
        fused=True,
    )
    scaler = torch.amp.GradScaler("cuda")

    steps_per_epoch = math.ceil(len(train_data) / (MICRO_BATCH * GRAD_ACCUM))
    total_steps = steps_per_epoch * EPOCHS
    warmup_steps = max(1, int(total_steps * WARMUP_RATIO))

    def get_lr(step: int) -> float:
        if step <= warmup_steps:
            return MAX_LR * (step / float(warmup_steps))
        prog = (step - warmup_steps) / float(max(1, total_steps - warmup_steps))
        return MIN_LR + 0.5 * (MAX_LR - MIN_LR) * (1.0 + math.cos(math.pi * min(1.0, prog)))

    print(
        f"=== Step v2-3.2: Full-Parameter Multi-Turn SFT (125.86M Qwen3 v2, 2048 ctx) ===\n"
        f"  Train={len(train_data)} | Val={len(val_data)} | RouterVal60={len(router_v2_items)}\n"
        f"  Epochs={EPOCHS} | EffBatch={MICRO_BATCH*GRAD_ACCUM} | TotalSteps={total_steps} | LR={MAX_LR:.1e}->{MIN_LR:.1e}",
        flush=True,
    )

    val0 = evaluate_val_loss(model, val_data, device)
    rtr0 = evaluate_router_60(model, tok, router_v2_items, device)
    print(
        f"[Epoch 0] val_loss={val0['val_loss']:.4f} (ppl={val0['val_ppl']:.2f}) | "
        f"router_v2_json={rtr0['valid_json_rate']:.1f}% | router_v2_acc={rtr0['accuracy_pct']:.1f}%",
        flush=True,
    )

    epoch_logs: list[dict[str, Any]] = [
        {"epoch": 0, "train_loss": None, "val": val0, "router_val_60_v2": rtr0}
    ]
    best_score = -1e9
    best_val_loss = float("inf")
    best_epoch = 0
    best_state_cpu: dict[str, torch.Tensor] | None = None
    nan_inf_skips = 0
    global_step = 0

    torch.cuda.reset_peak_memory_stats(0)
    t_start = time.perf_counter()

    for ep in range(1, EPOCHS + 1):
        rng_ep = random.Random(SEED + ep * 100)
        order = list(train_data)
        rng_ep.shuffle(order)

        model.train()
        ep_loss_sum = 0.0
        ep_micro_count = 0
        optimizer.zero_grad(set_to_none=True)

        micro_batches = [order[i : i + MICRO_BATCH] for i in range(0, len(order), MICRO_BATCH)]
        accum_cnt = 0
        for mb_idx, mb in enumerate(micro_batches):
            is_step_boundary = ((accum_cnt + 1) == GRAD_ACCUM) or (mb_idx == len(micro_batches) - 1)
            denom = float(accum_cnt + 1) if (mb_idx == len(micro_batches) - 1 and (accum_cnt + 1) < GRAD_ACCUM) else float(GRAD_ACCUM)

            x, y = collate_batch(mb, device)
            with torch.amp.autocast("cuda", dtype=torch.float16):
                loss = model(x, labels=y)["loss"]
            if not torch.isfinite(loss):
                raise RuntimeError(f"Non-finite SFT loss at epoch {ep}, mb {mb_idx}: {loss.item()}")

            scaler.scale(loss / denom).backward()
            ep_loss_sum += float(loss.detach().item())
            ep_micro_count += 1
            accum_cnt += 1

            if is_step_boundary:
                global_step += 1
                lr = get_lr(global_step)
                for pg in optimizer.param_groups:
                    pg["lr"] = lr
                scaler.unscale_(optimizer)
                gn = torch.nn.utils.clip_grad_norm_(model.parameters(), max_norm=GRAD_CLIP)
                if not torch.isfinite(gn):
                    nan_inf_skips += 1
                scaler.step(optimizer)
                scaler.update()
                optimizer.zero_grad(set_to_none=True)
                accum_cnt = 0

        train_loss_ep = round(ep_loss_sum / max(1, ep_micro_count), 4)
        val_ep = evaluate_val_loss(model, val_data, device)
        rtr_v2 = evaluate_router_60(model, tok, router_v2_items, device)
        rtr_v1 = evaluate_router_60(model, tok, router_v1_items, device)
        epoch_logs.append(
            {"epoch": ep, "train_loss": train_loss_ep, "val": val_ep, "router_val_60_v2": rtr_v2, "router_val_60_v1_sys": rtr_v1}
        )

        # Composite selection balancing held-out router accuracy and generalization val_loss
        score = (rtr_v2["accuracy_pct"] / 100.0) - 0.4 * val_ep["val_loss"]
        is_best = score > best_score
        if is_best:
            best_score = score
            best_val_loss = val_ep["val_loss"]
            best_epoch = ep
            best_state_cpu = {k: v.detach().cpu().clone() for k, v in model.state_dict().items()}
            torch.save(
                {
                    "config": cfg.__dict__,
                    "model_state_dict": best_state_cpu,
                    "meta": {
                        "epoch": ep,
                        "train_loss": train_loss_ep,
                        "val_loss": val_ep["val_loss"],
                        "val_ppl": val_ep["val_ppl"],
                        "router_v2_acc_pct": rtr_v2["accuracy_pct"],
                        "router_v2_json_pct": rtr_v2["valid_json_rate"],
                        "router_v1_sys_acc_pct": rtr_v1["accuracy_pct"],
                    },
                },
                BEST_PT,
            )

        mark = " *BEST*" if is_best else ""
        print(
            f"[Epoch {ep}/{EPOCHS}] train={train_loss_ep:.4f} | val={val_ep['val_loss']:.4f} "
            f"(chat={val_ep.get('val_loss_chat_mt')} rag={val_ep.get('val_loss_rag')} code={val_ep.get('val_loss_code')} rtr={val_ep.get('val_loss_router')}) | "
            f"rtr_v2={rtr_v2['accuracy_pct']:.1f}% ({rtr_v2['correct']}/60, json={rtr_v2['valid_json_rate']:.0f}%) {rtr_v2['per_class_acc']} | "
            f"rtr_v1sys={rtr_v1['accuracy_pct']:.1f}%{mark}",
            flush=True,
        )

    elapsed_sec = round(time.perf_counter() - t_start, 2)
    peak_vram = round(torch.cuda.max_memory_allocated(0) / (1024**3), 3)

    assert best_state_cpu is not None
    model.load_state_dict(best_state_cpu, strict=True)
    if cfg.tie_word_embeddings:
        model.lm_head.weight = model.model.embed_tokens.weight
    model.set_gradient_checkpointing(False)

    hf_verify = export_and_verify_hf(model, cfg, BEST_HF_DIR, device)
    report = {
        "base_checkpoint": str(PRETRAIN_BEST),
        "train_examples": len(train_data),
        "val_examples": len(val_data),
        "epochs": EPOCHS,
        "eff_batch": MICRO_BATCH * GRAD_ACCUM,
        "max_lr": MAX_LR,
        "min_lr": MIN_LR,
        "weight_decay": WEIGHT_DECAY,
        "train_elapsed_sec": elapsed_sec,
        "peak_vram_alloc_gb": peak_vram,
        "nan_inf_skips": nan_inf_skips,
        "best_epoch": best_epoch,
        "best_val_loss": best_val_loss,
        "epoch_logs": epoch_logs,
        "hf_export_verification": hf_verify,
    }
    REPORT_JSON.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(
        f"\n=== V2 SFT COMPLETE ({elapsed_sec:.1f}s | peak VRAM={peak_vram:.2f}GB | NaN={nan_inf_skips}) ===\n"
        f"  Best Epoch: {best_epoch} | val_loss={best_val_loss:.4f}\n"
        f"  HF Export: {hf_verify['safetensors_mb']} MB | max_pos={hf_verify['max_position_embeddings']} | "
        f"eos={hf_verify['eos_token']}({hf_verify['eos_token_id']}) | max_diff={hf_verify['logits_max_abs_diff']:.2e} | PASSED={hf_verify['passed']}",
        flush=True,
    )


if __name__ == "__main__":
    main()
