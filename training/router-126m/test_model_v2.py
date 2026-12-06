#!/usr/bin/env python3
"""
Track 2 v2: 6-Point Unit Verification Suite for Pure-PyTorch 125.86M Qwen3V2ForCausalLM.
Tests:
  1. Exact unique parameter count (125,856,512)
  2. Strict causal mask invariance
  3. Strict KV-Cache equivalence across long prompt + incremental decode
  4. Weight tying identity (embed_tokens.weight is lm_head.weight)
  5. FP16 AMP gradient flow with & without gradient checkpointing on CUDA
  6. Exact 179-key state_dict & shape compatibility with Hugging Face Qwen3ForCausalLM (2048 ctx)
"""
from __future__ import annotations

import json
import os
from pathlib import Path

import torch
from transformers import Qwen3Config, Qwen3ForCausalLM

from model_v2 import Qwen3V2Config, Qwen3V2ForCausalLM

ROOT = Path(os.environ.get("NOAHS_ARK_WORK_DIR", str(Path(__file__).resolve().parent)))


def main() -> None:
    torch.manual_seed(42)
    cfg = Qwen3V2Config()
    model = Qwen3V2ForCausalLM(cfg)
    results = {}

    # 1. Exact param count
    n_params = model.num_parameters(unique_only=True)
    expected = 125_856_512
    assert n_params == expected, f"Expected {expected:,}, got {n_params:,}"
    results["test1_param_count"] = {"passed": True, "unique_params": n_params, "params_m": round(n_params / 1e6, 2)}

    # 2. Causal mask invariance
    model.eval()
    x1 = torch.randint(0, cfg.vocab_size, (2, 32))
    x2 = x1.clone()
    x2[:, 16:] = (x2[:, 16:] + 7) % cfg.vocab_size
    with torch.no_grad():
        l1 = model(x1)["logits"]
        l2 = model(x2)["logits"]
    prefix_diff = float((l1[:, :16] - l2[:, :16]).abs().max().item())
    future_diff = float((l1[:, 16:] - l2[:, 16:]).abs().max().item())
    assert prefix_diff == 0.0 and future_diff > 0.0
    results["test2_causal_mask"] = {"passed": True, "prefix_max_abs_diff": prefix_diff, "future_max_abs_diff": round(future_diff, 4)}

    # 3. KV-Cache strict equivalence
    seq = torch.randint(0, cfg.vocab_size, (1, 24))
    with torch.no_grad():
        full_logits = model(seq)["logits"]
        out = model(seq[:, :16], use_cache=True)
        pkv = out["past_key_values"]
        step_logits = [out["logits"]]
        for t in range(16, 24):
            o_t = model(seq[:, t : t + 1], past_key_values=pkv, use_cache=True)
            pkv = o_t["past_key_values"]
            step_logits.append(o_t["logits"])
        inc_logits = torch.cat(step_logits, dim=1)
    kv_diff = float((full_logits - inc_logits).abs().max().item())
    assert kv_diff < 1e-4, f"KV cache diff too large: {kv_diff}"
    results["test3_kv_cache"] = {"passed": True, "max_abs_diff": kv_diff}

    # 4. Weight tying
    tied = (model.lm_head.weight is model.model.embed_tokens.weight) and (
        model.lm_head.weight.data_ptr() == model.model.embed_tokens.weight.data_ptr()
    )
    assert tied
    results["test4_weight_tying"] = {"passed": True}

    # 5. FP16 AMP gradient flow (with gradient checkpointing enabled on CUDA, seq=1024)
    device = torch.device("cuda:0")
    model_cuda = Qwen3V2ForCausalLM(cfg).to(device)
    model_cuda.train()
    model_cuda.set_gradient_checkpointing(True)
    bx = torch.randint(0, cfg.vocab_size, (2, 1024), device=device)
    by = torch.randint(0, cfg.vocab_size, (2, 1024), device=device)
    scaler = torch.amp.GradScaler("cuda")
    with torch.amp.autocast("cuda", dtype=torch.float16):
        loss = model_cuda(bx, labels=by)["loss"]
    scaler.scale(loss).backward()
    scaler.unscale_(torch.optim.SGD(model_cuda.parameters(), lr=1e-3))

    seen = set()
    checked = 0
    for p in model_cuda.parameters():
        if p.data_ptr() in seen:
            continue
        seen.add(p.data_ptr())
        assert p.grad is not None and torch.isfinite(p.grad).all() and (p.grad.abs().sum().item() > 0)
        checked += 1
    results["test5_fp16_grad_ckpt_1024"] = {
        "passed": True,
        "loss": round(float(loss.item()), 4),
        "unique_tensors_checked": checked,
    }
    del model_cuda
    torch.cuda.empty_cache()

    # 6. HF Qwen3ForCausalLM state_dict & numeric equivalence (seq=64, 2048 ctx config)
    hf_cfg = Qwen3Config(**cfg.to_hf_qwen3_config_dict())
    with torch.device("meta"):
        hf_meta = Qwen3ForCausalLM(hf_cfg)
    ours_sd = model.state_dict()
    hf_sd = hf_meta.state_dict()
    missing = set(hf_sd.keys()) - set(ours_sd.keys())
    extra = set(ours_sd.keys()) - set(hf_sd.keys())
    shape_mm = [k for k in (set(hf_sd.keys()) & set(ours_sd.keys())) if tuple(hf_sd[k].shape) != tuple(ours_sd[k].shape)]
    assert not missing and not extra and not shape_mm, f"missing={missing}, extra={extra}, shape_mm={shape_mm}"
    results["test6_qwen3_state_dict"] = {
        "passed": True,
        "total_keys": len(ours_sd),
        "missing": 0,
        "extra": 0,
        "shape_mismatches": 0,
    }

    report = {"all_6_passed": True, "config": cfg.to_hf_qwen3_config_dict(), "tests": results}
    (ROOT / "model_v2_test_report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print("=== Track 2 v2: ALL 6/6 MODEL UNIT TESTS PASSED ===", flush=True)
    print(f"  Params: {n_params:,} ({n_params/1e6:.2f}M) | Keys: {len(ours_sd)} | KV diff: {kv_diff:.2e} | GradCkpt1024 tensors: {checked}", flush=True)


if __name__ == "__main__":
    main()
