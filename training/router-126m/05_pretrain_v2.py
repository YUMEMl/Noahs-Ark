#!/usr/bin/env python3
"""
Track 2 v2 Step v2-2: Production 175M-Token (1.0 Epoch) Pretraining for 125.86M Qwen3 v2 (2048 ctx).

Trains Qwen3V2ForCausalLM (125,856,512 unique params, vocab=32,768, max_pos=2048, rope_theta=100000)
on data/train.bin (174.85M unique tokens) for 5,340 optimizer steps (= 174,981,120 tokens, 1.001 epochs)
at seq_len=1024 with FP16 AMP + GradScaler + Fused AdamW + Warmup/Cosine LR (8e-4 -> 8e-5).

Supports seamless `--resume` from `checkpoints/pretrain_175m/latest.pt` saved every 500 steps.
"""
from __future__ import annotations

import argparse
import json
import math
import time
import os
from pathlib import Path
from typing import Any

import numpy as np
import torch
from tokenizers import Tokenizer

from model_v2 import Qwen3V2Config, Qwen3V2ForCausalLM

ROOT = Path(os.environ.get("NOAHS_ARK_WORK_DIR", str(Path(__file__).resolve().parent)))
TRAIN_BIN = ROOT / "data" / "train.bin"
VAL_BIN = ROOT / "data" / "val.bin"
TOK_JSON = ROOT / "tokenizer" / "tokenizer.json"
OUT_DIR = ROOT / "checkpoints" / "pretrain_175m"

SEQ_LEN = 1024
MICRO_BATCH = 4
GRAD_ACCUM = 8              # 32 * 1024 = 32,768 tokens/step
USE_GRAD_CKPT = False       # Configurable via CLI if VRAM constrained
TOTAL_STEPS = 5340          # 5340 * 32768 = 174,981,120 tokens (~1.001 epochs of 174.85M train.bin)
MAX_LR = 8.0e-4
MIN_LR = 8.0e-5
WARMUP_STEPS = 200          # ~6.55M tokens warmup
WEIGHT_DECAY = 0.1
GRAD_CLIP = 1.0
SEED = 42

LOG_INTERVAL = 50
VAL_INTERVAL = 500
SAMPLE_STEPS = {0, 1000, 2000, 3000, 4000, 5000, TOTAL_STEPS}
MILESTONE_STEPS = {2000, 4000, TOTAL_STEPS}
SAVE_LATEST_INTERVAL = 500

SAMPLE_PROMPTS = [
    ("ja", "日本の歴史において"),
    ("rust", "pub fn main() {\n    let mut"),
    ("python", "def binary_search(arr: list[int], target: int) -> int:\n    "),
    ("cpp", "#include <vector>\n\nint sum_vec(const std::vector<int>& v) {\n    "),
    ("en", "Once upon a time, there was a"),
]


class ShuffledEpochBlockSampler:
    """Epoch-shuffled non-overlapping 1024-token block sampler over uint16 memmap."""

    def __init__(self, mm: np.memmap, seq_len: int, seed: int = 42) -> None:
        self.mm = mm
        self.seq_len = seq_len
        self.rng = np.random.default_rng(seed)
        self.epoch = 0
        self.pos = 0
        self.starts: np.ndarray = np.empty(0, dtype=np.int64)
        self._start_new_epoch()

    def _start_new_epoch(self) -> None:
        self.epoch += 1
        offset = int(self.rng.integers(0, self.seq_len))
        max_start = len(self.mm) - self.seq_len - 1
        starts = np.arange(offset, max_start, self.seq_len, dtype=np.int64)
        self.starts = self.rng.permutation(starts)
        self.pos = 0

    def next_batch(self, batch_size: int, device: torch.device) -> tuple[torch.Tensor, torch.Tensor]:
        idx_list: list[np.ndarray] = []
        need = batch_size
        while need > 0:
            avail = len(self.starts) - self.pos
            if avail <= 0:
                self._start_new_epoch()
                avail = len(self.starts)
            take = min(need, avail)
            idx_list.append(self.starts[self.pos : self.pos + take])
            self.pos += take
            need -= take
        batch_starts = np.concatenate(idx_list) if len(idx_list) > 1 else idx_list[0]
        offsets = np.arange(self.seq_len + 1, dtype=np.int64)[None, :]
        seqs = self.mm[batch_starts[:, None] + offsets].astype(np.int64)
        x = torch.from_numpy(np.ascontiguousarray(seqs[:, :-1])).pin_memory().to(device, non_blocking=True)
        y = torch.from_numpy(np.ascontiguousarray(seqs[:, 1:])).pin_memory().to(device, non_blocking=True)
        return x, y

    def state_dict(self) -> dict[str, Any]:
        return {
            "epoch": self.epoch,
            "pos": self.pos,
            "starts": self.starts,
            "rng_state": self.rng.bit_generator.state,
        }

    def load_state_dict(self, state: dict[str, Any]) -> None:
        self.epoch = int(state["epoch"])
        self.pos = int(state["pos"])
        self.starts = np.asarray(state["starts"], dtype=np.int64)
        self.rng.bit_generator.state = state["rng_state"]


@torch.inference_mode()
def evaluate_val(
    model: Qwen3V2ForCausalLM,
    val_mm: np.memmap,
    device: torch.device,
    eval_bs: int = 8,
    n_batches: int = 32,
) -> dict[str, float]:
    """Deterministic validation over 32 fixed batches (262,144 tokens)."""
    model.eval()
    max_start = len(val_mm) - SEQ_LEN - 1
    total_seqs = n_batches * eval_bs
    stride = max(1, max_start // total_seqs)
    starts = np.arange(0, total_seqs * stride, stride, dtype=np.int64)[:total_seqs]
    offsets = np.arange(SEQ_LEN + 1, dtype=np.int64)[None, :]

    losses: list[float] = []
    for b in range(n_batches):
        s_batch = starts[b * eval_bs : (b + 1) * eval_bs]
        seqs = val_mm[s_batch[:, None] + offsets].astype(np.int64)
        x = torch.from_numpy(np.ascontiguousarray(seqs[:, :-1])).to(device, non_blocking=True)
        y = torch.from_numpy(np.ascontiguousarray(seqs[:, 1:])).to(device, non_blocking=True)
        with torch.amp.autocast("cuda", dtype=torch.float16):
            loss = model(x, labels=y)["loss"]
        losses.append(float(loss.item()))

    mean_loss = sum(losses) / len(losses)
    model.train()
    return {
        "val_loss": round(mean_loss, 4),
        "val_ppl": round(math.exp(min(20.0, mean_loss)), 2),
        "val_tokens": total_seqs * SEQ_LEN,
    }


def sample_generations(
    model: Qwen3V2ForCausalLM,
    tok: Tokenizer,
    device: torch.device,
    step: int,
    max_new: int = 64,
) -> dict[str, Any]:
    torch.manual_seed(777)
    outputs = []
    for tag, prompt in SAMPLE_PROMPTS:
        ids = tok.encode(prompt).ids
        inp = torch.tensor([ids], dtype=torch.long, device=device)
        gen = model.generate(inp, max_new_tokens=max_new, temperature=0.75, top_p=0.9, eos_token_id=0)
        text = tok.decode(gen[0].tolist(), skip_special_tokens=False)
        outputs.append({"tag": tag, "prompt": prompt, "output": text})
    model.train()
    return {"step": step, "tokens_seen": step * 32768, "samples": outputs}


def get_lr(step: int) -> float:
    if step <= WARMUP_STEPS:
        return MAX_LR * (step / float(WARMUP_STEPS))
    prog = (step - WARMUP_STEPS) / float(max(1, TOTAL_STEPS - WARMUP_STEPS))
    return MIN_LR + 0.5 * (MAX_LR - MIN_LR) * (1.0 + math.cos(math.pi * min(1.0, prog)))


def append_jsonl(path: Path, obj: dict[str, Any]) -> None:
    with path.open("a", encoding="utf-8") as f:
        f.write(json.dumps(obj, ensure_ascii=False) + "\n")


def save_model_weights(path: Path, model: Qwen3V2ForCausalLM, meta: dict[str, Any]) -> None:
    tmp = path.with_suffix(".pt.tmp")
    torch.save({"config": model.config.__dict__, "model_state_dict": model.state_dict(), "meta": meta}, tmp)
    tmp.replace(path)


def save_full_checkpoint(
    path: Path,
    model: Qwen3V2ForCausalLM,
    optimizer: torch.optim.Optimizer,
    scaler: torch.amp.GradScaler,
    sampler: ShuffledEpochBlockSampler,
    meta: dict[str, Any],
) -> None:
    tmp = path.with_suffix(".pt.tmp")
    torch.save(
        {
            "config": model.config.__dict__,
            "model_state_dict": model.state_dict(),
            "optimizer_state_dict": optimizer.state_dict(),
            "scaler_state_dict": scaler.state_dict(),
            "sampler_state_dict": sampler.state_dict(),
            "meta": meta,
        },
        tmp,
    )
    tmp.replace(path)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--resume", action="store_true")
    parser.add_argument("--grad-ckpt", action="store_true", default=False)
    parser.add_argument("--micro-batch", type=int, default=MICRO_BATCH)
    parser.add_argument("--grad-accum", type=int, default=GRAD_ACCUM)
    args = parser.parse_args()

    mb = args.micro_batch
    ga = args.grad_accum
    use_ckpt = args.grad_ckpt
    tokens_per_step = mb * ga * SEQ_LEN
    assert tokens_per_step == 32768, f"Expected 32768 tok/step, got {tokens_per_step}"

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    metrics_path = OUT_DIR / "metrics.jsonl"
    samples_path = OUT_DIR / "samples.jsonl"
    summary_path = OUT_DIR / "train_summary.json"
    latest_path = OUT_DIR / "latest.pt"
    best_path = OUT_DIR / "best.pt"

    torch.manual_seed(SEED)
    torch.cuda.manual_seed_all(SEED)
    torch.backends.cuda.matmul.allow_tf32 = False
    torch.backends.cudnn.benchmark = True
    device = torch.device("cuda:0")

    train_mm = np.memmap(TRAIN_BIN, dtype=np.uint16, mode="r")
    val_mm = np.memmap(VAL_BIN, dtype=np.uint16, mode="r")
    tok = Tokenizer.from_file(str(TOK_JSON))

    cfg = Qwen3V2Config()
    model = Qwen3V2ForCausalLM(cfg).to(device)
    model.set_gradient_checkpointing(use_ckpt)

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
    sampler = ShuffledEpochBlockSampler(train_mm, SEQ_LEN, seed=SEED)

    total_tokens = TOTAL_STEPS * tokens_per_step
    start_step = 0
    best_val_loss = float("inf")
    best_step = 0
    nan_inf_skips = 0
    prior_train_sec = 0.0
    val_history: list[dict[str, Any]] = []

    if args.resume and latest_path.exists():
        print(f"Resuming from {latest_path} ...", flush=True)
        ckpt = torch.load(latest_path, map_location=device, weights_only=False)
        model.load_state_dict(ckpt["model_state_dict"], strict=True)
        if cfg.tie_word_embeddings:
            model.lm_head.weight = model.model.embed_tokens.weight
        optimizer.load_state_dict(ckpt["optimizer_state_dict"])
        scaler.load_state_dict(ckpt["scaler_state_dict"])
        sampler.load_state_dict(ckpt["sampler_state_dict"])
        meta = ckpt["meta"]
        start_step = int(meta["step"])
        best_val_loss = float(meta["best_val_loss"])
        best_step = int(meta["best_step"])
        nan_inf_skips = int(meta["nan_inf_skips"])
        prior_train_sec = float(meta["pure_train_sec"])
        val_history = list(meta.get("val_history", []))
        print(f"Resumed at step={start_step}/{TOTAL_STEPS}, best_val={best_val_loss:.4f} (step {best_step})", flush=True)
    else:
        if metrics_path.exists():
            metrics_path.unlink()
        if samples_path.exists():
            samples_path.unlink()

    print(
        f"=== Track 2 v2 Step v2-2: Production Pretraining (125.86M Qwen3 v2, 2048 ctx) ===\n"
        f"  GPU: {torch.cuda.get_device_name(0)} | grad_ckpt={use_ckpt} | mb={mb} ga={ga}\n"
        f"  Params: {model.num_parameters(unique_only=True):,} | Train: {len(train_mm):,} tok | Val: {len(val_mm):,} tok\n"
        f"  Steps: {TOTAL_STEPS:,} | Target: {total_tokens:,} tok ({total_tokens/len(train_mm):.3f} ep) | LR: {MAX_LR:.1e}->{MIN_LR:.1e}",
        flush=True,
    )

    if start_step == 0:
        v0 = evaluate_val(model, val_mm, device)
        best_val_loss = v0["val_loss"]
        best_step = 0
        rec0 = {
            "step": 0,
            "tokens_seen": 0,
            "epoch": 0.0,
            "lr": 0.0,
            "val_loss": v0["val_loss"],
            "val_ppl": v0["val_ppl"],
            "pure_train_sec": 0.0,
        }
        val_history.append(rec0)
        append_jsonl(metrics_path, rec0)
        append_jsonl(samples_path, sample_generations(model, tok, device, step=0))
        print(f"[Step 0000/{TOTAL_STEPS}] val_loss={v0['val_loss']:.4f} (ppl={v0['val_ppl']:.1f})", flush=True)

    torch.cuda.reset_peak_memory_stats(0)
    t_run_start = time.perf_counter()
    eval_and_io_sec = 0.0
    win_losses: list[float] = []
    win_gnorms: list[float] = []
    win_step_sec = 0.0
    win_steps = 0
    consecutive_inf = 0

    for step in range(start_step + 1, TOTAL_STEPS + 1):
        lr = get_lr(step)
        for pg in optimizer.param_groups:
            pg["lr"] = lr

        optimizer.zero_grad(set_to_none=True)
        step_loss_acc = 0.0
        t_s = time.perf_counter()

        for _ in range(ga):
            x, y = sampler.next_batch(mb, device)
            with torch.amp.autocast("cuda", dtype=torch.float16):
                loss = model(x, labels=y)["loss"]
            if not torch.isfinite(loss):
                raise RuntimeError(f"Non-finite train loss at step {step}: {loss.item()}")
            scaler.scale(loss / float(ga)).backward()
            step_loss_acc += float(loss.detach().item()) / float(ga)

        scaler.unscale_(optimizer)
        gn = torch.nn.utils.clip_grad_norm_(model.parameters(), max_norm=GRAD_CLIP)
        if not torch.isfinite(gn):
            nan_inf_skips += 1
            consecutive_inf += 1
            if consecutive_inf >= 10:
                raise RuntimeError(f"Aborted: {consecutive_inf} consecutive inf/nan grad steps at step {step}")
        else:
            consecutive_inf = 0
            win_gnorms.append(float(gn.item()))

        scaler.step(optimizer)
        scaler.update()
        torch.cuda.synchronize()

        dt = time.perf_counter() - t_s
        win_losses.append(step_loss_acc)
        win_step_sec += dt
        win_steps += 1

        tokens_seen = step * tokens_per_step
        epoch_frac = tokens_seen / float(len(train_mm))
        pure_elapsed = prior_train_sec + (time.perf_counter() - t_run_start) - eval_and_io_sec

        do_log = (step % LOG_INTERVAL == 0) or (step == 1) or (step == TOTAL_STEPS)
        do_val = (step % VAL_INTERVAL == 0) or (step == TOTAL_STEPS)
        do_sample = step in SAMPLE_STEPS
        do_milestone = step in MILESTONE_STEPS
        do_latest = (step % SAVE_LATEST_INTERVAL == 0) or (step == TOTAL_STEPS)

        if do_log or do_val:
            mean_train = sum(win_losses) / len(win_losses)
            mean_gn = (sum(win_gnorms) / len(win_gnorms)) if win_gnorms else None
            win_tps = (win_steps * tokens_per_step) / max(1e-6, win_step_sec)
            rec: dict[str, Any] = {
                "step": step,
                "tokens_seen": tokens_seen,
                "epoch": round(epoch_frac, 4),
                "lr": round(lr, 6),
                "train_loss": round(mean_train, 4),
                "train_ppl": round(math.exp(min(20.0, mean_train)), 2),
                "grad_norm": round(mean_gn, 4) if mean_gn is not None else None,
                "tokens_per_sec": round(win_tps, 1),
                "pure_train_sec": round(pure_elapsed, 1),
                "nan_inf_skips": nan_inf_skips,
            }

            if do_val:
                t_io = time.perf_counter()
                v = evaluate_val(model, val_mm, device)
                rec["val_loss"] = v["val_loss"]
                rec["val_ppl"] = v["val_ppl"]
                val_history.append(
                    {
                        "step": step,
                        "tokens_seen": tokens_seen,
                        "epoch": round(epoch_frac, 4),
                        "train_loss": rec["train_loss"],
                        "val_loss": v["val_loss"],
                        "val_ppl": v["val_ppl"],
                        "pure_train_sec": round(pure_elapsed, 1),
                    }
                )
                is_best = v["val_loss"] < best_val_loss
                if is_best:
                    best_val_loss = v["val_loss"]
                    best_step = step
                    save_model_weights(
                        best_path,
                        model,
                        {
                            "step": step,
                            "tokens_seen": tokens_seen,
                            "epoch": round(epoch_frac, 4),
                            "val_loss": v["val_loss"],
                            "val_ppl": v["val_ppl"],
                            "train_loss": rec["train_loss"],
                        },
                    )
                eval_and_io_sec += time.perf_counter() - t_io
                eta_min = ((TOTAL_STEPS - step) * tokens_per_step / max(1.0, win_tps)) / 60.0
                mark = " *BEST*" if is_best else ""
                print(
                    f"[Step {step:04d}/{TOTAL_STEPS} | {tokens_seen/1e6:6.2f}M tok | ep {epoch_frac:.2f}] "
                    f"train={rec['train_loss']:.4f} | val={v['val_loss']:.4f} (ppl={v['val_ppl']:.2f}){mark} | "
                    f"tps={win_tps:,.0f} | lr={lr:.2e} | ETA={eta_min:.1f}m",
                    flush=True,
                )
            elif step % 200 == 0 or step == 1:
                eta_min = ((TOTAL_STEPS - step) * tokens_per_step / max(1.0, win_tps)) / 60.0
                print(
                    f"[Step {step:04d}/{TOTAL_STEPS} | {tokens_seen/1e6:6.2f}M tok | ep {epoch_frac:.2f}] "
                    f"train={rec['train_loss']:.4f} (ppl={rec['train_ppl']:.1f}) | gnorm={rec['grad_norm']} | "
                    f"tps={win_tps:,.0f} | lr={lr:.2e} | ETA={eta_min:.1f}m",
                    flush=True,
                )

            append_jsonl(metrics_path, rec)
            win_losses.clear()
            win_gnorms.clear()
            win_step_sec = 0.0
            win_steps = 0

        if do_sample:
            t_io = time.perf_counter()
            append_jsonl(samples_path, sample_generations(model, tok, device, step=step))
            eval_and_io_sec += time.perf_counter() - t_io

        if do_milestone:
            t_io = time.perf_counter()
            m_name = "final.pt" if step == TOTAL_STEPS else f"step_{step:04d}.pt"
            save_model_weights(
                OUT_DIR / m_name,
                model,
                {"step": step, "tokens_seen": tokens_seen, "epoch": round(epoch_frac, 4), "best_val_loss": best_val_loss, "best_step": best_step},
            )
            eval_and_io_sec += time.perf_counter() - t_io

        if do_latest:
            t_io = time.perf_counter()
            pure_now = prior_train_sec + (time.perf_counter() - t_run_start) - eval_and_io_sec
            save_full_checkpoint(
                latest_path,
                model,
                optimizer,
                scaler,
                sampler,
                {
                    "step": step,
                    "tokens_seen": tokens_seen,
                    "best_val_loss": best_val_loss,
                    "best_step": best_step,
                    "nan_inf_skips": nan_inf_skips,
                    "pure_train_sec": round(pure_now, 2),
                    "val_history": val_history,
                },
            )
            eval_and_io_sec += time.perf_counter() - t_io

    total_pure_sec = prior_train_sec + (time.perf_counter() - t_run_start) - eval_and_io_sec
    avg_tps = total_tokens / max(1e-6, total_pure_sec)
    peak_alloc = round(torch.cuda.max_memory_allocated(0) / (1024**3), 3)
    peak_res = round(torch.cuda.max_memory_reserved(0) / (1024**3), 3)

    summary = {
        "gpu": torch.cuda.get_device_name(0),
        "model_params": model.num_parameters(unique_only=True),
        "seq_len": SEQ_LEN,
        "micro_batch": mb,
        "grad_accum": ga,
        "grad_ckpt": use_ckpt,
        "tokens_per_step": tokens_per_step,
        "total_steps": TOTAL_STEPS,
        "total_tokens": total_tokens,
        "epochs_completed": round(total_tokens / float(len(train_mm)), 4),
        "max_lr": MAX_LR,
        "min_lr": MIN_LR,
        "warmup_steps": WARMUP_STEPS,
        "pure_train_sec": round(total_pure_sec, 2),
        "pure_train_min": round(total_pure_sec / 60.0, 2),
        "eval_and_io_sec": round(eval_and_io_sec, 2),
        "avg_tokens_per_sec": round(avg_tps, 1),
        "peak_vram_alloc_gb": peak_alloc,
        "peak_vram_reserved_gb": peak_res,
        "nan_inf_skips": nan_inf_skips,
        "best_step": best_step,
        "best_val_loss": best_val_loss,
        "best_val_ppl": round(math.exp(min(20.0, best_val_loss)), 2),
        "final_val_loss": val_history[-1]["val_loss"],
        "final_val_ppl": val_history[-1]["val_ppl"],
        "val_history": val_history,
    }
    summary_path.write_text(json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")
    print(
        f"\n=== STEP V2-2 PRETRAINING COMPLETE ===\n"
        f"  Pure train: {total_pure_sec/60.0:.2f} min ({avg_tps:,.0f} tok/s) | Peak VRAM: {peak_alloc:.3f}GB | NaN: {nan_inf_skips}\n"
        f"  Best Val: {best_val_loss:.4f} (PPL {summary['best_val_ppl']:.2f}) at step {best_step}",
        flush=True,
    )


if __name__ == "__main__":
    main()
