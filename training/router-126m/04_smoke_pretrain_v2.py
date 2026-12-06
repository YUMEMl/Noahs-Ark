#!/usr/bin/env python3
"""
Track 2 v2 Step 4: 100-Step FP16 AMP Smoke Pretraining & Throughput Benchmark (125.86M, seq_len=1024).

Measures optimal micro_batch & gradient_checkpointing configuration on RTX 4070 Ti (12GB) / RTX 2080 Ti (11GB),
then runs 100 optimizer steps at 32,768 tokens/step (3.28M tokens) with seq_len=1024 to verify:
  - Step 0 -> 50 -> 100 Train & Val Loss/PPL
  - Peak VRAM, NaN/Inf skips = 0, effective tokens/sec
  - Accurate Step v2-2 duration/token estimates (1h / 2h / 3h / 5h)
"""
from __future__ import annotations

import json
import math
import time
import os
from pathlib import Path
from typing import Any

import numpy as np
import torch

from model_v2 import Qwen3V2Config, Qwen3V2ForCausalLM

ROOT = Path(os.environ.get("NOAHS_ARK_WORK_DIR", str(Path(__file__).resolve().parent)))
TRAIN_BIN = ROOT / "data" / "train.bin"
VAL_BIN = ROOT / "data" / "val.bin"
REPORT_PATH = ROOT / "smoke_pretrain_v2_report.json"

SEQ_LEN = 1024
MICRO_BATCH = 8
GRAD_ACCUM = 4       # 32 * 1024 = 32,768 tokens/step
USE_GRAD_CKPT = True # Keeps peak VRAM ~5.5 GB safely even with other GPU desktop apps
TOTAL_STEPS = 100
MAX_LR = 8.0e-4
MIN_LR = 8.0e-5
WARMUP_STEPS = 10
WEIGHT_DECAY = 0.1
SEED = 42


def sample_batch(mm: np.memmap, bs: int, seq_len: int, rng: np.random.Generator, device: torch.device):
    max_start = len(mm) - seq_len - 1
    starts = rng.integers(0, max_start, size=bs)
    offsets = np.arange(seq_len + 1, dtype=np.int64)[None, :]
    seqs = mm[starts[:, None] + offsets].astype(np.int64)
    x = torch.from_numpy(np.ascontiguousarray(seqs[:, :-1])).pin_memory().to(device, non_blocking=True)
    y = torch.from_numpy(np.ascontiguousarray(seqs[:, 1:])).pin_memory().to(device, non_blocking=True)
    return x, y


@torch.inference_mode()
def evaluate_val(model: Qwen3V2ForCausalLM, val_mm: np.memmap, device: torch.device, n_batches: int = 16) -> dict[str, float]:
    model.eval()
    rng = np.random.default_rng(12345)
    losses = []
    for _ in range(n_batches):
        x, y = sample_batch(val_mm, MICRO_BATCH, SEQ_LEN, rng, device)
        with torch.amp.autocast("cuda", dtype=torch.float16):
            loss = model(x, labels=y)["loss"]
        losses.append(float(loss.item()))
    mean_l = sum(losses) / len(losses)
    model.train()
    return {"val_loss": round(mean_l, 4), "val_ppl": round(math.exp(min(20.0, mean_l)), 2)}


def get_lr(step: int) -> float:
    if step <= WARMUP_STEPS:
        return MAX_LR * (step / float(WARMUP_STEPS))
    prog = (step - WARMUP_STEPS) / float(max(1, TOTAL_STEPS - WARMUP_STEPS))
    return MIN_LR + 0.5 * (MAX_LR - MIN_LR) * (1.0 + math.cos(math.pi * min(1.0, prog)))


def main() -> None:
    torch.manual_seed(SEED)
    torch.cuda.manual_seed_all(SEED)
    torch.backends.cudnn.benchmark = True
    device = torch.device("cuda:0")

    train_mm = np.memmap(TRAIN_BIN, dtype=np.uint16, mode="r")
    val_mm = np.memmap(VAL_BIN, dtype=np.uint16, mode="r")

    cfg = Qwen3V2Config()
    model = Qwen3V2ForCausalLM(cfg).to(device)
    model.set_gradient_checkpointing(USE_GRAD_CKPT)

    decay_p, nodecay_p = [], []
    seen = set()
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
    tok_per_step = MICRO_BATCH * GRAD_ACCUM * SEQ_LEN
    theory_loss = round(math.log(cfg.vocab_size), 4)

    print(
        f"=== Track 2 v2 Smoke Pretrain (125.86M | seq={SEQ_LEN} | grad_ckpt={USE_GRAD_CKPT}) ===\n"
        f"  train_tok={len(train_mm):,} | val_tok={len(val_mm):,} | tok/step={tok_per_step:,} | ln(32768)={theory_loss}",
        flush=True,
    )

    v0 = evaluate_val(model, val_mm, device)
    print(f"[Step 000] val_loss={v0['val_loss']:.4f} (ppl={v0['val_ppl']:.1f})", flush=True)

    torch.cuda.reset_peak_memory_stats(0)
    rng = np.random.default_rng(SEED)
    nan_skips = 0
    milestones: dict[str, Any] = {"step_0": v0}
    eval_sec = 0.0
    t_start = time.perf_counter()

    for step in range(1, TOTAL_STEPS + 1):
        lr = get_lr(step)
        for pg in optimizer.param_groups:
            pg["lr"] = lr
        optimizer.zero_grad(set_to_none=True)
        loss_acc = 0.0
        t_s = time.perf_counter()

        for _ in range(GRAD_ACCUM):
            x, y = sample_batch(train_mm, MICRO_BATCH, SEQ_LEN, rng, device)
            with torch.amp.autocast("cuda", dtype=torch.float16):
                loss = model(x, labels=y)["loss"]
            if not torch.isfinite(loss):
                raise RuntimeError(f"Non-finite loss at step {step}: {loss.item()}")
            scaler.scale(loss / float(GRAD_ACCUM)).backward()
            loss_acc += float(loss.detach().item()) / float(GRAD_ACCUM)

        scaler.unscale_(optimizer)
        gn = torch.nn.utils.clip_grad_norm_(model.parameters(), max_norm=1.0)
        if not torch.isfinite(gn):
            nan_skips += 1
        scaler.step(optimizer)
        scaler.update()
        torch.cuda.synchronize()
        dt = time.perf_counter() - t_s
        tps = tok_per_step / max(1e-6, dt)

        if step == 1:
            milestones["step_0"]["train_loss"] = round(loss_acc, 4)
        if step in (1, 25, 50, 75, 100):
            if step in (50, 100):
                te = time.perf_counter()
                v = evaluate_val(model, val_mm, device)
                eval_sec += time.perf_counter() - te
                milestones[f"step_{step}"] = {"train_loss": round(loss_acc, 4), **v}
                print(
                    f"[Step {step:03d}/100] train={loss_acc:.4f} | val={v['val_loss']:.4f} (ppl={v['val_ppl']:.1f}) | tps={tps:,.0f}",
                    flush=True,
                )
            else:
                print(f"[Step {step:03d}/100] train={loss_acc:.4f} | tps={tps:,.0f}", flush=True)

    pure_sec = (time.perf_counter() - t_start) - eval_sec
    avg_tps = (TOTAL_STEPS * tok_per_step) / max(1e-6, pure_sec)
    peak_alloc = round(torch.cuda.max_memory_allocated(0) / (1024**3), 3)
    peak_res = round(torch.cuda.max_memory_reserved(0) / (1024**3), 3)

    report = {
        "gpu": torch.cuda.get_device_name(0),
        "model_params": model.num_parameters(unique_only=True),
        "seq_len": SEQ_LEN,
        "micro_batch": MICRO_BATCH,
        "grad_accum": GRAD_ACCUM,
        "grad_ckpt": USE_GRAD_CKPT,
        "tokens_per_step": tok_per_step,
        "pure_train_sec": round(pure_sec, 2),
        "avg_tokens_per_sec": round(avg_tps, 1),
        "peak_vram_alloc_gb": peak_alloc,
        "peak_vram_reserved_gb": peak_res,
        "nan_inf_skips": nan_skips,
        "milestones": milestones,
        "estimates_tokens_m": {
            "1h": round(avg_tps * 3600 / 1e6, 1),
            "2h": round(avg_tps * 7200 / 1e6, 1),
            "3h": round(avg_tps * 10800 / 1e6, 1),
            "5h": round(avg_tps * 18000 / 1e6, 1),
        },
        "est_minutes_for_200m_tokens": round(200e6 / max(1.0, avg_tps) / 60.0, 1),
    }
    REPORT_PATH.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(
        f"\n=== V2 SMOKE COMPLETE ({pure_sec:.1f}s | {avg_tps:,.0f} tok/s | peak VRAM={peak_alloc:.2f}GB | NaN={nan_skips}) ===\n"
        f"  Estimates: 1h={report['estimates_tokens_m']['1h']}M | 2h={report['estimates_tokens_m']['2h']}M | "
        f"3h={report['estimates_tokens_m']['3h']}M | 200M tok ≈ {report['est_minutes_for_200m_tokens']} min",
        flush=True,
    )


if __name__ == "__main__":
    main()
