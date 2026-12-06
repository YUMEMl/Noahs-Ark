#!/usr/bin/env python3
"""
Track 2 v2 Step 1: Collect ~800 MiB high-purity corpus (45% JP / 35% Code / 20% EN Edu)
for 125.86M Qwen3 v2 (2048 ctx, 32k vocab).

Downloads open Hugging Face datasets into data/raw_cache (optionally reusing NOAHS_ARK_SHARED_CACHE).
"""
from __future__ import annotations

import hashlib
import json
import random
import re
import time
import os
from pathlib import Path
from typing import Any, Iterator

import pyarrow.parquet as pq
from huggingface_hub import hf_hub_download

ROOT = Path(os.environ.get("NOAHS_ARK_WORK_DIR", str(Path(__file__).resolve().parent)))
DATA_DIR = ROOT / "data"
CACHE_DIR = DATA_DIR / "raw_cache"
V1_CACHE_DIR = Path(os.environ.get("NOAHS_ARK_SHARED_CACHE", str(CACHE_DIR)))

DOC_SEP = "\x0c"

# Target budgets in UTF-8 bytes (~800 MiB total: JP 360 MiB / Code 280 MiB / EN 160 MiB)
MB = 1024 * 1024

CTRL_RE = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]")
MULTI_NL_RE = re.compile(r"\n{3,}")


def clean_text(raw: str, is_code: bool = False) -> str | None:
    if not raw or not isinstance(raw, str):
        return None
    txt = raw.replace("\r\n", "\n").replace("\r", "\n")
    txt = CTRL_RE.sub("", txt).strip()
    if len(txt) < 120:
        return None
    if is_code:
        if len(txt) > 40_000:
            return None
        lines = txt.split("\n")
        if len(lines) < 5:
            return None
        if max(len(ln) for ln in lines[:200]) > 400:
            return None
    else:
        txt = MULTI_NL_RE.sub("\n\n", txt)
        if len(txt) > 80_000:
            txt = txt[:80_000].rsplit("\n", 1)[0].strip()
    if len(txt) < 120:
        return None
    return txt


def doc_fingerprint(txt: str) -> bytes:
    head = re.sub(r"\s+", " ", txt[:512]).encode("utf-8", errors="ignore")
    tail = re.sub(r"\s+", " ", txt[-128:]).encode("utf-8", errors="ignore")
    return hashlib.blake2b(head + b"|" + tail, digest_size=12).digest()


def iter_parquet_column(path: Path, col: str) -> Iterator[str]:
    pf = pq.ParquetFile(path)
    for rg in range(pf.num_row_groups):
        tbl = pf.read_row_group(rg, columns=[col])
        for val in tbl.column(0).to_pylist():
            if isinstance(val, str):
                yield val


def iter_jsonl_field(path: Path, field: str) -> Iterator[str]:
    with path.open("r", encoding="utf-8", errors="replace") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            try:
                obj = json.loads(line)
            except json.JSONDecodeError:
                continue
            val = obj.get(field)
            if isinstance(val, str):
                yield val


def resolve_cached_or_download(repo_id: str, filename: str) -> Path:
    sub = repo_id.replace("/", "__")
    v1_candidate = V1_CACHE_DIR / sub / filename
    if v1_candidate.exists() and v1_candidate.stat().st_size > 0:
        return v1_candidate
    return Path(
        hf_hub_download(
            repo_id=repo_id,
            filename=filename,
            repo_type="dataset",
            local_dir=str(CACHE_DIR / sub),
        )
    )


def collect_source(
    name: str,
    domain: str,
    repo_id: str,
    filenames: list[str],
    col: str,
    is_parquet: bool,
    is_code: bool,
    budget_bytes: int,
    seen_hashes: set[bytes],
) -> tuple[list[tuple[str, str]], dict[str, Any]]:
    t0 = time.perf_counter()
    docs: list[tuple[str, str]] = []
    total_bytes = 0
    total_chars = 0
    dupes = 0
    filtered = 0
    used_files: list[str] = []

    for fn in filenames:
        if total_bytes >= budget_bytes:
            break
        print(f"[fetch] {name}: {repo_id} :: {fn} ...", flush=True)
        local_path = resolve_cached_or_download(repo_id, fn)
        used_files.append(fn)
        it = iter_parquet_column(local_path, col) if is_parquet else iter_jsonl_field(local_path, col)
        for raw in it:
            cleaned = clean_text(raw, is_code=is_code)
            if cleaned is None:
                filtered += 1
                continue
            fp = doc_fingerprint(cleaned)
            if fp in seen_hashes:
                dupes += 1
                continue
            seen_hashes.add(fp)
            b_len = len(cleaned.encode("utf-8"))
            docs.append((domain, cleaned))
            total_bytes += b_len
            total_chars += len(cleaned)
            if total_bytes >= budget_bytes:
                break

    stat = {
        "name": name,
        "domain": domain,
        "repo_id": repo_id,
        "files_used": used_files,
        "docs": len(docs),
        "chars": total_chars,
        "bytes": total_bytes,
        "mb": round(total_bytes / MB, 2),
        "dupes_skipped": dupes,
        "filtered_skipped": filtered,
        "elapsed_sec": round(time.perf_counter() - t0, 1),
    }
    print(
        f"  -> {name}: {stat['docs']:,} docs | {stat['mb']:.2f} MiB | {stat['chars']:,} chars "
        f"(dupes={dupes}, filtered={filtered}, {stat['elapsed_sec']}s)",
        flush=True,
    )
    return docs, stat


def main() -> None:
    t_all = time.perf_counter()
    DATA_DIR.mkdir(parents=True, exist_ok=True)
    CACHE_DIR.mkdir(parents=True, exist_ok=True)

    seen_hashes: set[bytes] = set()
    all_docs: list[tuple[str, str]] = []
    source_stats: list[dict[str, Any]] = []

    sources = [
        (
            "ja_wikipedia",
            "japanese",
            "wikimedia/wikipedia",
            [
                "20231101.ja/train-00001-of-00015.parquet",
                "20231101.ja/train-00000-of-00015.parquet",
                "20231101.ja/train-00002-of-00015.parquet",
                "20231101.ja/train-00003-of-00015.parquet",
            ],
            "text",
            True,
            False,
            360 * MB,
        ),
        ("code_rust", "code", "bigcode/the-stack-smol-xl", ["data/rust/data.json"], "content", False, True, 75 * MB),
        ("code_python", "code", "bigcode/the-stack-smol-xl", ["data/python/data.json"], "content", False, True, 75 * MB),
        ("code_typescript", "code", "bigcode/the-stack-smol-xl", ["data/typescript/data.json"], "content", False, True, 70 * MB),
        ("code_cpp", "code", "bigcode/the-stack-smol-xl", ["data/c++/data.json"], "content", False, True, 60 * MB),
        (
            "en_cosmopedia",
            "english_edu",
            "HuggingFaceTB/cosmopedia-100k",
            ["data/train-00000-of-00002.parquet", "data/train-00001-of-00002.parquet"],
            "text",
            True,
            False,
            120 * MB,
        ),
        (
            "en_tinystories",
            "english_edu",
            "roneneldan/TinyStories",
            ["data/train-00000-of-00004-2d5a1467fff1081b.parquet"],
            "text",
            True,
            False,
            40 * MB,
        ),
    ]

    for spec in sources:
        docs, st = collect_source(*spec, seen_hashes=seen_hashes)
        all_docs.extend(docs)
        source_stats.append(st)

    rng = random.Random(2026)
    by_domain: dict[str, list[str]] = {}
    for dom, txt in all_docs:
        by_domain.setdefault(dom, []).append(txt)

    train_docs: list[str] = []
    val_docs: list[str] = []
    domain_summary: dict[str, dict[str, Any]] = {}
    grand_bytes = sum(st["bytes"] for st in source_stats)

    for dom, texts in sorted(by_domain.items()):
        rng.shuffle(texts)
        n_val = max(100, int(round(len(texts) * 0.015)))  # 1.5% val (~12 MiB, ~3M tokens)
        v_list = texts[:n_val]
        t_list = texts[n_val:]
        val_docs.extend(v_list)
        train_docs.extend(t_list)
        dom_bytes = sum(len(x.encode("utf-8")) for x in texts)
        dom_chars = sum(len(x) for x in texts)
        domain_summary[dom] = {
            "docs": len(texts),
            "train_docs": len(t_list),
            "val_docs": len(v_list),
            "chars": dom_chars,
            "bytes": dom_bytes,
            "mb": round(dom_bytes / MB, 2),
            "ratio_pct": round(dom_bytes / max(1, grand_bytes) * 100.0, 2),
        }

    rng.shuffle(train_docs)
    rng.shuffle(val_docs)

    train_path = DATA_DIR / "corpus_train.txt"
    val_path = DATA_DIR / "corpus_val.txt"
    print(f"\nWriting {train_path} ({len(train_docs):,} docs) & {val_path} ({len(val_docs):,} docs)...", flush=True)

    with train_path.open("w", encoding="utf-8", newline="\n") as f:
        for i, d in enumerate(train_docs):
            if i > 0:
                f.write(f"\n{DOC_SEP}\n")
            f.write(d)
    with val_path.open("w", encoding="utf-8", newline="\n") as f:
        for i, d in enumerate(val_docs):
            if i > 0:
                f.write(f"\n{DOC_SEP}\n")
            f.write(d)

    stats = {
        "total_docs": len(all_docs),
        "train_docs": len(train_docs),
        "val_docs": len(val_docs),
        "train_bytes": train_path.stat().st_size,
        "val_bytes": val_path.stat().st_size,
        "total_bytes": train_path.stat().st_size + val_path.stat().st_size,
        "total_mb": round((train_path.stat().st_size + val_path.stat().st_size) / MB, 2),
        "doc_separator": "\\x0c",
        "by_domain": domain_summary,
        "sources": source_stats,
        "elapsed_sec": round(time.perf_counter() - t_all, 1),
    }
    (DATA_DIR / "corpus_stats.json").write_text(json.dumps(stats, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"=== V2 CORPUS READY: {stats['total_mb']:.2f} MiB | {stats['total_docs']:,} docs ({stats['elapsed_sec']}s) ===", flush=True)
    for dom, ds in domain_summary.items():
        print(f"  {dom:12s}: {ds['mb']:6.2f} MiB ({ds['ratio_pct']:5.2f}%) | {ds['docs']:,} docs", flush=True)


if __name__ == "__main__":
    main()
