#!/usr/bin/env python3
"""
Track 2 v2 Step v2-3.4: Comprehensive Real-Hardware llama-server.exe Benchmark & v1 vs v2 Comparison.

Evaluates `scratch-qwen3-126m-v2-sft-q8_0.gguf` (full 5-part suite) and `f16.gguf` (core metrics):
  1. Tokenizer round-trip & token-ID equivalence (JA / Rust / Python / C++ / JSON)
  2. Real inference throughput (gen tok/s, prompt tok/s) & streaming TTFT (ms)
  3. Held-out 60-question 4-class router benchmark (EXACT v1 `router_val_60.jsonl` prompts):
     valid JSON rate, overall accuracy, per-class accuracy, 4x4 confusion matrix, misclassifications
  4. Contrastive Code 8-question automated verification (`sft/code_contrast_val_8.jsonl`)
  5. Two 3-turn multi-turn dialogues (anti-copy & topic switch check) + 1,000+ token long-context RAG check
  6. Clean shutdown of llama-server.exe to free VRAM 100%.
"""
from __future__ import annotations

import json
import statistics
import subprocess
import time
import urllib.request
import os
import shutil
from pathlib import Path
from typing import Any

from transformers import AutoTokenizer

ROOT = Path(os.environ.get("NOAHS_ARK_WORK_DIR", str(Path(__file__).resolve().parent)))
GGUF_DIR = ROOT / "gguf"
SFT_DIR = ROOT / "sft"
HF_DIR = SFT_DIR / "best_hf"
ROUTER_VAL_V2 = SFT_DIR / "router_val_60_v2.jsonl"
V1_ROUTER_VAL = Path(os.environ.get("NOAHS_ARK_ROUTER_VAL", str(ROOT / "eval" / "router_val_60.jsonl")))
CODE_VAL_8 = SFT_DIR / "code_contrast_val_8.jsonl"
REPORT_PATH = ROOT / "gguf_v2_eval_report.json"

SERVER_EXE = Path(os.environ.get("LLAMA_SERVER_EXE") or shutil.which("llama-server") or "llama-server")
Q8_GGUF = GGUF_DIR / "scratch-qwen3-126m-v2-sft-q8_0.gguf"
F16_GGUF = GGUF_DIR / "scratch-qwen3-126m-v2-sft-f16.gguf"

HOST = "127.0.0.1"
PORT = 1236
BASE_URL = f"http://{HOST}:{PORT}"
ALIAS = "scratch-126m-v2"

SYS_CHAT_JA = "あなたは簡潔で正確な日本語・英語の軽量AIアシスタントです。"
SYS_CODE = "あなたは簡潔なプログラミング支援アシスタントです。Rust・Python・TypeScript・C++の正確なコードを返してください。"
SYS_RAG = "あなたは文書根拠に基づいて回答するアシスタントです。与えられた<local_document>の内容のみから簡潔に答え、記載がない場合は「記載がありません」と回答してください。"

TOKENIZER_TESTS = [
    ("ja", "こんにちは！126Mパラメータ・2048トークン対応の自作SLMです。"),
    ("rust", "pub fn sum_slice(nums: &[i32]) -> i32 { nums.iter().copied().sum() }"),
    ("python", "def total_squares(nums: list[int]) -> int:\n    return sum(x * x for x in nums)"),
    ("cpp", "#include <vector>\nint calc_sum(const std::vector<int>& v) { int s = 0; for (int x : v) s += x; return s; }"),
    ("json", '{"route":"agent"}'),
]


def http_json(path: str, payload: dict[str, Any] | None = None, timeout: float = 30.0) -> dict[str, Any]:
    url = f"{BASE_URL}{path}"
    data = json.dumps(payload).encode("utf-8") if payload is not None else None
    headers = {"Content-Type": "application/json"} if data is not None else {}
    req = urllib.request.Request(url, data=data, headers=headers, method="POST" if data is not None else "GET")
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read().decode("utf-8"))


def stream_chat(messages: list[dict[str, str]], max_tokens: int = 160, temperature: float = 0.2) -> dict[str, Any]:
    url = f"{BASE_URL}/v1/chat/completions"
    payload = {
        "model": ALIAS,
        "messages": messages,
        "max_tokens": max_tokens,
        "temperature": temperature,
        "top_p": 0.9,
        "stream": True,
        "stream_options": {"include_usage": True},
    }
    data = json.dumps(payload).encode("utf-8")
    req = urllib.request.Request(url, data=data, headers={"Content-Type": "application/json"}, method="POST")

    t0 = time.perf_counter()
    ttft_ms: float | None = None
    chunks: list[str] = []
    finish_reason: str | None = None
    timings: dict[str, Any] | None = None
    usage: dict[str, Any] | None = None

    with urllib.request.urlopen(req, timeout=60.0) as resp:
        for raw_line in resp:
            line = raw_line.decode("utf-8", errors="replace").strip()
            if not line.startswith("data:"):
                continue
            body = line[5:].strip()
            if body == "[DONE]":
                break
            obj = json.loads(body)
            if obj.get("timings"):
                timings = obj["timings"]
            if obj.get("usage"):
                usage = obj["usage"]
            choices = obj.get("choices") or []
            if choices:
                delta = choices[0].get("delta") or {}
                c = delta.get("content")
                if c:
                    if ttft_ms is None:
                        ttft_ms = (time.perf_counter() - t0) * 1000.0
                    chunks.append(c)
                if choices[0].get("finish_reason"):
                    finish_reason = choices[0]["finish_reason"]

    total_ms = (time.perf_counter() - t0) * 1000.0
    return {
        "text": "".join(chunks),
        "finish_reason": finish_reason,
        "ttft_ms": round(ttft_ms if ttft_ms is not None else total_ms, 2),
        "total_ms": round(total_ms, 2),
        "timings": timings,
        "usage": usage,
    }


def start_server(gguf_path: Path) -> subprocess.Popen:
    cmd = [
        str(SERVER_EXE),
        "-m", str(gguf_path),
        "-ngl", "99",
        "-c", "2048",
        "--jinja",
        "--host", HOST,
        "--port", str(PORT),
        "--alias", ALIAS,
    ]
    proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    deadline = time.time() + 45.0
    while time.time() < deadline:
        if proc.poll() is not None:
            raise RuntimeError(f"llama-server exited prematurely (code {proc.returncode})")
        try:
            if http_json("/health", None, timeout=2.0).get("status") == "ok":
                return proc
        except Exception:
            time.sleep(0.3)
    proc.terminate()
    raise TimeoutError(f"llama-server failed to start for {gguf_path}")


def stop_server(proc: subprocess.Popen | None) -> None:
    if proc is None:
        return
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=10.0)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=5.0)


def check_tokenizer_equivalence(hf_tok: Any) -> dict[str, Any]:
    cases = []
    all_id = True
    all_rt = True
    for tag, text in TOKENIZER_TESTS:
        hf_ids = hf_tok.encode(text, add_special_tokens=False)
        gguf_ids = http_json("/tokenize", {"content": text, "add_special": False})["tokens"]
        gguf_detok = http_json("/detokenize", {"tokens": gguf_ids})["content"]
        id_ok = (hf_ids == gguf_ids)
        rt_ok = (gguf_detok == text)
        all_id = all_id and id_ok
        all_rt = all_rt and rt_ok
        cases.append({
            "tag": tag,
            "hf_len": len(hf_ids),
            "gguf_len": len(gguf_ids),
            "token_ids_exact_match": id_ok,
            "detokenize_exact_match": rt_ok,
        })
    return {"all_token_ids_exact_match": all_id, "all_detokenize_exact_match": all_rt, "cases": cases}


def benchmark_speed(n_runs: int = 5) -> dict[str, Any]:
    _ = stream_chat(
        [{"role": "system", "content": SYS_CODE}, {"role": "user", "content": "Rustでフィボナッチ数のn番目を返す関数fibを書いてください。"}],
        max_tokens=128,
        temperature=0.2,
    )
    ttfts, gen_tps, prompt_tps = [], [], []
    prompts = [
        (SYS_CODE, "Rustでソート済みスライスの二分探索binary_searchを書いてください。"),
        (SYS_CODE, "Pythonで単語の出現回数を辞書で返す関数word_freqを書いてください。"),
        (SYS_CHAT_JA, "Rustの所有権と借用について簡潔に説明してください。"),
        (SYS_CODE, "C++でソート済みvectorの二分探索binary_searchを書いてください。"),
        (SYS_CHAT_JA, "HTTPとHTTPSの違いを1文で教えてください。"),
    ]
    for i in range(n_runs):
        sp, up = prompts[i % len(prompts)]
        r = stream_chat([{"role": "system", "content": sp}, {"role": "user", "content": up}], max_tokens=128, temperature=0.2)
        ttfts.append(r["ttft_ms"])
        if r["timings"]:
            if r["timings"].get("predicted_per_second"):
                gen_tps.append(float(r["timings"]["predicted_per_second"]))
            if r["timings"].get("prompt_per_second"):
                prompt_tps.append(float(r["timings"]["prompt_per_second"]))
    return {
        "runs": n_runs,
        "ttft_ms_median": round(statistics.median(ttfts), 2),
        "ttft_ms_mean": round(statistics.mean(ttfts), 2),
        "gen_tok_s_median": round(statistics.median(gen_tps), 1) if gen_tps else None,
        "gen_tok_s_mean": round(statistics.mean(gen_tps), 1) if gen_tps else None,
        "prompt_tok_s_median": round(statistics.median(prompt_tps), 1) if prompt_tps else None,
    }


def eval_router_60_api(router_items: list[dict[str, Any]]) -> dict[str, Any]:
    classes = ["chat", "code", "rag", "agent"]
    cm = {g: {p: 0 for p in classes + ["invalid"]} for g in classes}
    valid_json = 0
    correct = 0
    errors = []
    lats = []

    for rec in router_items:
        sys_p = rec["messages"][0]["content"] if "messages" in rec else rec["system"]
        user_p = rec["messages"][1]["content"] if "messages" in rec else rec["user"]
        gt = rec["sub"]
        t0 = time.perf_counter()
        resp = http_json(
            "/v1/chat/completions",
            {
                "model": ALIAS,
                "messages": [{"role": "system", "content": sys_p}, {"role": "user", "content": user_p}],
                "max_tokens": 24,
                "temperature": 0.0,
            },
        )
        lats.append((time.perf_counter() - t0) * 1000.0)
        pred_text = (resp["choices"][0]["message"]["content"] or "").strip()
        pred_cls = "invalid"
        try:
            obj = json.loads(pred_text)
            if isinstance(obj, dict) and set(obj.keys()) == {"route"} and obj["route"] in classes:
                valid_json += 1
                pred_cls = obj["route"]
        except Exception:
            pass
        cm[gt][pred_cls] += 1
        if pred_cls == gt:
            correct += 1
        else:
            errors.append({"gt": gt, "pred": pred_cls, "raw": pred_text, "user": user_p})

    n = len(router_items)
    per_class = {
        c: {"correct": cm[c][c], "total": sum(cm[c].values()), "accuracy_pct": round(100.0 * cm[c][c] / max(1, sum(cm[c].values())), 1)}
        for c in classes
    }
    return {
        "n": n,
        "valid_json_count": valid_json,
        "valid_json_rate_pct": round(100.0 * valid_json / max(1, n), 2),
        "correct": correct,
        "overall_accuracy_pct": round(100.0 * correct / max(1, n), 2),
        "median_latency_ms": round(statistics.median(lats), 2),
        "per_class": per_class,
        "confusion_matrix": cm,
        "misclassified": errors,
    }


def eval_contrastive_code_8(code_items: list[dict[str, Any]]) -> dict[str, Any]:
    results = []
    passed_cnt = 0
    for rec in code_items:
        r = stream_chat(
            [{"role": "system", "content": rec["system"]}, {"role": "user", "content": rec["user"]}],
            max_tokens=160,
            temperature=0.0,
        )
        txt = r["text"]
        has_req = any(tok in txt for tok in rec["must_contain_any"])
        has_bad = any(tok in txt for tok in rec["must_not_contain"])
        clean_stop = (r["finish_reason"] == "stop")
        ok = has_req and (not has_bad) and clean_stop
        if ok:
            passed_cnt += 1
        results.append({
            "id": rec["id"],
            "lang": rec["lang"],
            "user": rec["user"],
            "response": txt,
            "finish_reason": r["finish_reason"],
            "has_required_op": has_req,
            "has_forbidden_op": has_bad,
            "passed": ok,
        })
    return {
        "total": len(code_items),
        "passed": passed_cnt,
        "pass_rate_pct": round(100.0 * passed_cnt / max(1, len(code_items)), 1),
        "cases": results,
    }


def eval_multiturn_and_long_ctx(hf_tok: Any) -> dict[str, Any]:
    scenarios = [
        {
            "name": "mt_chat_topic_switch",
            "system": SYS_CHAT_JA,
            "turns": [
                "こんにちは！自己紹介を短くお願いします。",
                "HTTPとHTTPSの違いを1文で教えてください。",
                "話が変わりますが、次の情報をname, age, city, roleのJSONにしてください：高橋翼（29歳、札幌在住、開発者）",
            ],
        },
        {
            "name": "mt_code_contrastive_refine",
            "system": SYS_CODE,
            "turns": [
                "Rustでスライス&[i32]の合計値を返す関数sum_sliceを書いてください。",
                "関数名をsum_sqにして、今度は単純合計ではなく各要素の2乗和を返すように書き換えてください。",
                "ありがとう、よくわかりました！",
            ],
        },
    ]
    mt_results = []
    for sc in scenarios:
        msgs = [{"role": "system", "content": sc["system"]}]
        turns_out = []
        prev_replies: list[str] = []
        all_clean = True
        any_copy = False
        for u in sc["turns"]:
            msgs.append({"role": "user", "content": u})
            r = stream_chat(msgs, max_tokens=160, temperature=0.1)
            ans = r["text"].strip()
            is_copy = any(ans == p for p in prev_replies)
            any_copy = any_copy or is_copy
            all_clean = all_clean and (r["finish_reason"] == "stop")
            turns_out.append({
                "user": u,
                "assistant": ans,
                "finish_reason": r["finish_reason"],
                "copied_previous_reply": is_copy,
                "ttft_ms": r["ttft_ms"],
            })
            prev_replies.append(ans)
            msgs.append({"role": "assistant", "content": ans})
        mt_results.append({
            "name": sc["name"],
            "all_clean_stop": all_clean,
            "no_turn_copy": not any_copy,
            "turns": turns_out,
        })

    # 1,000+ token long-context needle RAG test (verifying 2048 ctx works without cap or collapse)
    filler_para = (
        "システム運用においては定期的なバックアップ検証、監視メトリクスの可視化、依存ライブラリの脆弱性監査、"
        "およびステージング環境での事前負荷試験が不可欠です。障害発生時には影響範囲を速やかに特定し、"
        "ロールバック手順に従ってサービスを安定状態へ復帰させることが最優先となります。"
    )
    long_doc = (
        "<local_document title=\"HyperionCore 技術仕様書 (v3.2.0)\">\n"
        + "\n\n".join(f"セクション {i}: {filler_para} {filler_para}" for i in range(1, 6))
        + "\n\nセクション 6 (重要パラメータ):\n"
        + "HyperionCore の標準待受ポートは TCP 9443 です。API 認証方式は Ed25519 JWT を採用し、"
        + "単一ノードの最大同時接続数は 4096接続、リクエストタイムアウト上限は 45秒、監査ログ保持期間は 180日 です。\n\n"
        + "\n\n".join(f"セクション {i}: {filler_para} {filler_para}" for i in range(7, 12))
        + "\n</local_document>\n\n質問: HyperionCoreの標準待受ポート番号と監査ログ保持期間を教えてください。"
    )
    prompt_tokens = len(hf_tok.encode(long_doc, add_special_tokens=False))
    r_long = stream_chat(
        [{"role": "system", "content": SYS_RAG}, {"role": "user", "content": long_doc}],
        max_tokens=128,
        temperature=0.0,
    )
    long_ok = ("9443" in r_long["text"]) and ("180" in r_long["text"]) and (r_long["finish_reason"] == "stop")
    return {
        "multiturn_scenarios": mt_results,
        "long_context_1000plus": {
            "prompt_tokens_approx": prompt_tokens,
            "prompt_tokens_server": (r_long["usage"] or {}).get("prompt_tokens"),
            "response": r_long["text"],
            "finish_reason": r_long["finish_reason"],
            "ttft_ms": r_long["ttft_ms"],
            "extracted_both_facts": long_ok,
        },
    }


def run_suite(gguf_path: Path, hf_tok: Any, rtr_v2: list[dict[str, Any]], rtr_v1: list[dict[str, Any]], code8: list[dict[str, Any]], full: bool) -> dict[str, Any]:
    print(f"\n=== Starting llama-server (2048 ctx) for {gguf_path.name} ===", flush=True)
    proc = None
    try:
        proc = start_server(gguf_path)
        meta_models = http_json("/v1/models", None)
        tok_eq = check_tokenizer_equivalence(hf_tok)
        speed = benchmark_speed(n_runs=5)
        rtr_res_v2 = eval_router_60_api(rtr_v2)
        rtr_res_v1 = eval_router_60_api(rtr_v1) if full else None
        code8_res = eval_contrastive_code_8(code8) if full else None
        mt_long_res = eval_multiturn_and_long_ctx(hf_tok) if full else None
        print(
            f"  [{gguf_path.name}] n_ctx={meta_models['data'][0]['meta']['n_ctx']} | "
            f"tok_match={tok_eq['all_token_ids_exact_match']}/{tok_eq['all_detokenize_exact_match']} | "
            f"gen={speed['gen_tok_s_median']} tok/s | TTFT={speed['ttft_ms_median']} ms | "
            f"rtr60_v2={rtr_res_v2['overall_accuracy_pct']}% ({rtr_res_v2['correct']}/60, json={rtr_res_v2['valid_json_rate_pct']}%)",
            flush=True,
        )
        if full and code8_res and mt_long_res:
            print(
                f"    code_contrast_8={code8_res['passed']}/{code8_res['total']} ({code8_res['pass_rate_pct']}%) | "
                f"long_ctx({mt_long_res['long_context_1000plus']['prompt_tokens_server']} tok)={mt_long_res['long_context_1000plus']['extracted_both_facts']} | "
                f"rtr60_v1sys={rtr_res_v1['overall_accuracy_pct']}%",
                flush=True,
            )
        return {
            "gguf_file": str(gguf_path),
            "size_mb": round(gguf_path.stat().st_size / (1024**2), 2),
            "server_meta": meta_models["data"][0]["meta"],
            "tokenizer_equivalence": tok_eq,
            "speed": speed,
            "router_val_60_v2": rtr_res_v2,
            "router_val_60_v1_sys": rtr_res_v1,
            "code_contrast_8": code8_res,
            "multiturn_and_long_ctx": mt_long_res,
        }
    finally:
        stop_server(proc)
        time.sleep(1.0)


def main() -> None:
    hf_tok = AutoTokenizer.from_pretrained(str(HF_DIR))
    rtr_v2 = [json.loads(l) for l in ROUTER_VAL_V2.read_text(encoding="utf-8").splitlines() if l.strip()]
    rtr_v1 = [json.loads(l) for l in V1_ROUTER_VAL.read_text(encoding="utf-8").splitlines() if l.strip()]
    code8 = [json.loads(l) for l in CODE_VAL_8.read_text(encoding="utf-8").splitlines() if l.strip()]

    res_q8 = run_suite(Q8_GGUF, hf_tok, rtr_v2, rtr_v1, code8, full=True)
    res_f16 = run_suite(F16_GGUF, hf_tok, rtr_v2, rtr_v1, code8, full=False)

    report = {"server_exe": str(SERVER_EXE), "alias": ALIAS, "q8_0": res_q8, "f16": res_f16}
    REPORT_PATH.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"\n=== ALL V2 GGUF BENCHMARKS COMPLETE -> {REPORT_PATH} ===", flush=True)


if __name__ == "__main__":
    main()
