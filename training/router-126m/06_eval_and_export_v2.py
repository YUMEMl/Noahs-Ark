#!/usr/bin/env python3
"""
Track 2 v2 Step v2-2 Post-Training Evaluation, SVG Learning Curve, and HF Qwen3 Export (2048 ctx).
"""
from __future__ import annotations

import json
import math
import shutil
import os
from pathlib import Path
from typing import Any

import numpy as np
import torch
from safetensors.torch import save_file as save_safetensors
from tokenizers import Tokenizer
from transformers import AutoModelForCausalLM, AutoTokenizer

from model_v2 import Qwen3V2Config, Qwen3V2ForCausalLM

ROOT = Path(os.environ.get("NOAHS_ARK_WORK_DIR", str(Path(__file__).resolve().parent)))
CKPT_DIR = ROOT / "checkpoints" / "pretrain_175m"
HF_EXPORT_DIR = ROOT / "checkpoints" / "pretrain_175m_hf"
TOK_DIR = ROOT / "tokenizer"
VAL_TXT = ROOT / "data" / "corpus_val.txt"
METRICS_JSONL = CKPT_DIR / "metrics.jsonl"
SUMMARY_JSON = CKPT_DIR / "train_summary.json"
EVAL_REPORT_JSON = ROOT / "pretrain_v2_175m_eval_report.json"
CURVE_SVG = ROOT / "pretrain_v2_175m_curve.svg"

SEQ_LEN = 1024

EVAL_PROMPTS = [
    ("ja_wiki", "日本の歴史において、江戸時代は"),
    ("rust", "pub fn binary_search(arr: &[i32], target: i32) -> Option<usize> {\n    "),
    ("python", "def merge_sort(arr: list[int]) -> list[int]:\n    "),
    ("cpp", "#include <vector>\n\nint max_elem(const std::vector<int>& v) {\n    "),
    ("typescript", "export async function fetchUser(id: string): Promise<"),
    ("en_story", "Once upon a time, a little girl named Lily found a"),
]


def classify_doc_domain(text: str) -> str:
    sample = text[:800]
    jp_chars = sum(1 for c in sample if ("\u3040" <= c <= "\u30ff") or ("\u4e00" <= c <= "\u9fff"))
    if jp_chars / max(1, len(sample)) > 0.15:
        return "japanese"
    if any(k in sample for k in ("#include ", "std::", "int main(", "namespace ", "nullptr")):
        return "code_cpp"
    if any(k in sample for k in ("fn ", "pub fn", "impl ", "let mut", "use std::", "#[derive")):
        return "code_rust"
    if any(k in sample for k in ("def ", "import ", "from ", "__init__", "self.")):
        return "code_python"
    if any(k in sample for k in ("interface ", "const ", "export ", "=> {", ": string", ": number")):
        return "code_typescript"
    return "english_edu"


@torch.inference_mode()
def eval_domain_ppl(model: Qwen3V2ForCausalLM, tok: Tokenizer, device: torch.device) -> dict[str, dict[str, Any]]:
    raw = VAL_TXT.read_text(encoding="utf-8", errors="ignore")
    docs = [d for d in raw.split("\x0c") if d.strip()]
    buckets: dict[str, list[int]] = {
        "japanese": [],
        "code_rust": [],
        "code_python": [],
        "code_typescript": [],
        "code_cpp": [],
        "english_edu": [],
    }
    for d in docs:
        dom = classify_doc_domain(d)
        ids = tok.encode(d).ids
        ids.append(0)
        buckets[dom].extend(ids)

    results: dict[str, dict[str, Any]] = {}
    model.eval()
    for dom, ids in buckets.items():
        n_chunks = min(32, (len(ids) - 1) // SEQ_LEN)
        if n_chunks <= 0:
            results[dom] = {"tokens_eval": 0, "chunks": 0, "loss": None, "ppl": None}
            continue
        arr = np.array(ids[: n_chunks * SEQ_LEN + 1], dtype=np.int64)
        losses = []
        bs = 4
        for i in range(0, n_chunks, bs):
            end = min(n_chunks, i + bs)
            xs, ys = [], []
            for c in range(i, end):
                s = c * SEQ_LEN
                xs.append(arr[s : s + SEQ_LEN])
                ys.append(arr[s + 1 : s + 1 + SEQ_LEN])
            x = torch.from_numpy(np.stack(xs)).to(device)
            y = torch.from_numpy(np.stack(ys)).to(device)
            with torch.amp.autocast("cuda", dtype=torch.float16):
                loss = model(x, labels=y)["loss"]
            losses.append(float(loss.item()) * (end - i))
        mean_loss = sum(losses) / n_chunks
        results[dom] = {
            "tokens_eval": n_chunks * SEQ_LEN,
            "total_val_tokens": len(ids),
            "chunks": n_chunks,
            "loss": round(mean_loss, 4),
            "ppl": round(math.exp(min(20.0, mean_loss)), 2),
        }
    return results


def write_svg_learning_curve(metrics: list[dict[str, Any]], out_svg: Path) -> bool:
    t_pts = [(r["tokens_seen"] / 1e6, r["train_loss"], r["lr"]) for r in metrics if "train_loss" in r]
    v_pts = [(r["tokens_seen"] / 1e6, r["val_loss"], r["val_ppl"]) for r in metrics if "val_loss" in r]
    if not t_pts or not v_pts:
        return False
    W, H = 1120, 440
    max_x = max(p[0] for p in t_pts) or 175.0
    all_loss = [p[1] for p in t_pts] + [p[1] for p in v_pts]
    y_min_l = max(0.0, math.floor(min(all_loss) * 2.0) / 2.0 - 0.2)
    y_max_l = math.ceil(max(all_loss) * 2.0) / 2.0 + 0.2

    def panel_poly(pts, x0, y0, pw, ph, ymin, ymax):
        span = max(1e-6, ymax - ymin)
        return " ".join(f"{x0 + (xv / max_x) * pw:.1f},{y0 + ph - ((yv - ymin) / span) * ph:.1f}" for xv, yv in pts)

    x0, y0, pw, ph, x1 = 70, 45, 450, 320, 620
    train_poly = panel_poly([(x, y) for x, y, _ in t_pts], x0, y0, pw, ph, y_min_l, y_max_l)
    val_poly = panel_poly([(x, y) for x, y, _ in v_pts], x0, y0, pw, ph, y_min_l, y_max_l)
    v_sub = [p for p in v_pts if p[0] > 0.1] or v_pts
    p_min = max(1.0, math.floor(min(p[2] for p in v_sub) * 0.9))
    p_max = math.ceil(max(p[2] for p in v_sub) * 1.05)
    ppl_poly = panel_poly([(x, ppl) for x, _, ppl in v_sub], x1, y0, pw, ph, p_min, p_max)
    lr_max = max(p[2] for p in t_pts) * 1.1 or 1e-3
    lr_poly = panel_poly([(x, lr) for x, _, lr in t_pts], x1, y0, pw, ph, 0.0, lr_max)

    lines = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">',
        '<rect width="100%" height="100%" fill="#0f172a"/>',
        '<style>text{font-family:Segoe UI,Arial,sans-serif;fill:#e2e8f0;font-size:12px}.title{font-size:15px;font-weight:bold;fill:#f8fafc}.grid{stroke:#334155;stroke-dasharray:4 4;stroke-width:1}</style>',
        f'<text class="title" x="{x0}" y="26">125.86M Qwen3 v2 (2048 ctx) Pretraining: Loss (175M tok)</text>',
        f'<text class="title" x="{x1}" y="26">Validation Perplexity &amp; Cosine LR Schedule</text>',
    ]
    for px0, ymin, ymax, yfmt in ((x0, y_min_l, y_max_l, "{:.1f}"), (x1, p_min, p_max, "{:.0f}")):
        lines.append(f'<rect x="{px0}" y="{y0}" width="{pw}" height="{ph}" fill="#1e293b" stroke="#475569"/>')
        for k in range(6):
            frac = k / 5.0
            gy = y0 + ph - frac * ph
            yv = ymin + frac * (ymax - ymin)
            lines.append(f'<line class="grid" x1="{px0}" y1="{gy:.1f}" x2="{px0+pw}" y2="{gy:.1f}"/>')
            lines.append(f'<text x="{px0-8}" y="{gy+4:.1f}" text-anchor="end">{yfmt.format(yv)}</text>')
        for k in range(6):
            frac = k / 5.0
            gx = px0 + frac * pw
            xv = frac * max_x
            lines.append(f'<line class="grid" x1="{gx:.1f}" y1="{y0}" x2="{gx:.1f}" y2="{y0+ph}"/>')
            lines.append(f'<text x="{gx:.1f}" y="{y0+ph+18}" text-anchor="middle">{xv:.0f}M</text>')
        lines.append(f'<text x="{px0+pw/2:.1f}" y="{y0+ph+38}" text-anchor="middle">Tokens Seen (Millions)</text>')
    lines.append(f'<polyline fill="none" stroke="#38bdf8" stroke-width="2" points="{train_poly}"/>')
    lines.append(f'<polyline fill="none" stroke="#f43f5e" stroke-width="2.5" points="{val_poly}"/>')
    lines.append(f'<polyline fill="none" stroke="#10b981" stroke-width="2.5" points="{ppl_poly}"/>')
    lines.append(f'<polyline fill="none" stroke="#fbbf24" stroke-width="1.6" stroke-dasharray="5 3" points="{lr_poly}"/>')
    lines.append(f'<text x="{x0+pw-140}" y="{y0+22}" fill="#38bdf8">— Train Loss</text>')
    lines.append(f'<text x="{x0+pw-140}" y="{y0+40}" fill="#f43f5e">— Val Loss</text>')
    lines.append(f'<text x="{x1+pw-170}" y="{y0+22}" fill="#10b981">— Val PPL (Step &gt;= 500)</text>')
    lines.append(f'<text x="{x1+pw-170}" y="{y0+40}" fill="#fbbf24">-- LR (peak {lr_max/1.1:.1e})</text>')
    lines.append("</svg>")
    out_svg.write_text("\n".join(lines), encoding="utf-8")
    return True


def export_and_verify_hf(model: Qwen3V2ForCausalLM, cfg: Qwen3V2Config, export_dir: Path, device: torch.device) -> dict[str, Any]:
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
    (export_dir / "config.json").write_text(json.dumps(hf_cfg, ensure_ascii=False, indent=2), encoding="utf-8")
    for fname in ("tokenizer.json", "tokenizer_config.json"):
        src = TOK_DIR / fname
        if src.exists():
            shutil.copy2(src, export_dir / fname)

    hf_tok = AutoTokenizer.from_pretrained(str(export_dir))
    hf_model = AutoModelForCausalLM.from_pretrained(str(export_dir), dtype=torch.float32).to(device).eval()

    scratch_eval = Qwen3V2ForCausalLM(cfg)
    scratch_eval.load_state_dict({k: v.to(torch.float32) for k, v in sd_save.items()}, strict=False)
    if cfg.tie_word_embeddings:
        scratch_eval.lm_head.weight = scratch_eval.model.embed_tokens.weight
    scratch_eval = scratch_eval.to(device).eval()

    ids = hf_tok.encode("日本の歴史において、pub fn main() { println!(\"hello v2\"); }", add_special_tokens=False)
    inp = torch.tensor([ids], dtype=torch.long, device=device)
    with torch.inference_mode():
        ls = scratch_eval(inp)["logits"].to(torch.float32)
        lh = hf_model(inp).logits.to(torch.float32)
        max_diff = float((ls - lh).abs().max().item())
        top1_match = bool(torch.equal(ls.argmax(dim=-1), lh.argmax(dim=-1)))

    return {
        "export_dir": str(export_dir),
        "safetensors_mb": round((export_dir / "model.safetensors").stat().st_size / (1024**2), 2),
        "hf_model_class": type(hf_model).__name__,
        "max_position_embeddings": hf_model.config.max_position_embeddings,
        "logits_max_abs_diff": max_diff,
        "top1_exact_match": top1_match,
        "passed": (max_diff < 1e-4) and top1_match,
    }


def main() -> None:
    device = torch.device("cuda:0")
    summary = json.loads(SUMMARY_JSON.read_text(encoding="utf-8"))
    metrics = [json.loads(l) for l in METRICS_JSONL.read_text(encoding="utf-8").splitlines() if l.strip()]
    plotted = write_svg_learning_curve(metrics, CURVE_SVG)

    ckpt_path = CKPT_DIR / "best.pt"
    ckpt = torch.load(ckpt_path, map_location=device, weights_only=False)
    cfg = Qwen3V2Config(**ckpt["config"])
    model = Qwen3V2ForCausalLM(cfg).to(device)
    model.load_state_dict(ckpt["model_state_dict"], strict=True)
    if cfg.tie_word_embeddings:
        model.lm_head.weight = model.model.embed_tokens.weight
    model.eval()

    tok = Tokenizer.from_file(str(TOK_DIR / "tokenizer.json"))
    domain_ppl = eval_domain_ppl(model, tok, device)

    gens = []
    for tag, prompt in EVAL_PROMPTS:
        ids = tok.encode(prompt).ids
        inp = torch.tensor([ids], dtype=torch.long, device=device)
        torch.manual_seed(2026)
        out_s = model.generate(inp, max_new_tokens=96, temperature=0.7, top_p=0.9, eos_token_id=0)
        gens.append({"tag": tag, "prompt": prompt, "sampled_t07": tok.decode(out_s[0].tolist(), skip_special_tokens=False)})

    hf_verify = export_and_verify_hf(model, cfg, HF_EXPORT_DIR, device)
    report = {
        "checkpoint": str(ckpt_path),
        "meta": ckpt["meta"],
        "train_summary": summary,
        "curve_svg": str(CURVE_SVG) if plotted else None,
        "domain_val_ppl": domain_ppl,
        "generations": gens,
        "hf_export_verification": hf_verify,
    }
    EVAL_REPORT_JSON.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print("=== STEP V2-2 EVAL & HF EXPORT COMPLETE ===", flush=True)
    print(f"  Best: step {ckpt['meta']['step']} | val_loss={ckpt['meta']['val_loss']} | val_ppl={ckpt['meta']['val_ppl']}", flush=True)
    for dom, d in domain_ppl.items():
        print(f"    - {dom:16s}: loss={d['loss']} | ppl={d['ppl']}", flush=True)
    print(f"  HF Export: {hf_verify['safetensors_mb']} MB | max_diff={hf_verify['logits_max_abs_diff']:.2e} | PASSED={hf_verify['passed']}", flush=True)


if __name__ == "__main__":
    main()
