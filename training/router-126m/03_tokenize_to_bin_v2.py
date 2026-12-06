#!/usr/bin/env python3
"""
Track 2 v2 Step 3: Fast parallel batch tokenization of corpus_train.txt & corpus_val.txt
into flat np.uint16 binary files (data/train.bin, data/val.bin) with <|endoftext|> (id=0) boundaries.
"""
from __future__ import annotations

import json
import time
import os
from pathlib import Path
from typing import Iterator

import numpy as np
from tokenizers import Tokenizer

ROOT = Path(os.environ.get("NOAHS_ARK_WORK_DIR", str(Path(__file__).resolve().parent)))
DATA_DIR = ROOT / "data"
TOK_JSON = ROOT / "tokenizer" / "tokenizer.json"

EOS_ID = 0
BATCH_DOCS = 256


def iter_docs(path: Path) -> Iterator[str]:
    buf: list[str] = []
    with path.open("r", encoding="utf-8") as f:
        for line in f:
            if "\x0c" in line:
                parts = line.split("\x0c")
                buf.append(parts[0])
                doc = "".join(buf).strip()
                if doc:
                    yield doc
                buf = [parts[-1]]
                for mid in parts[1:-1]:
                    m = mid.strip()
                    if m:
                        yield m
            else:
                buf.append(line)
    last = "".join(buf).strip()
    if last:
        yield last


def tokenize_file(tok: Tokenizer, src: Path, dst: Path) -> dict:
    t0 = time.perf_counter()
    total_tokens = 0
    total_docs = 0
    max_id = 0

    with dst.open("wb") as out_f:
        batch: list[str] = []
        for doc in iter_docs(src):
            batch.append(doc)
            if len(batch) >= BATCH_DOCS:
                encs = tok.encode_batch(batch)
                chunks = []
                for e in encs:
                    ids = e.ids
                    if ids:
                        mx = max(ids)
                        if mx > max_id:
                            max_id = mx
                        chunks.append(np.array(ids, dtype=np.uint16))
                        chunks.append(np.array([EOS_ID], dtype=np.uint16))
                        total_tokens += len(ids) + 1
                        total_docs += 1
                if chunks:
                    np.concatenate(chunks).tofile(out_f)
                batch.clear()
        if batch:
            encs = tok.encode_batch(batch)
            chunks = []
            for e in encs:
                ids = e.ids
                if ids:
                    mx = max(ids)
                    if mx > max_id:
                        max_id = mx
                    chunks.append(np.array(ids, dtype=np.uint16))
                    chunks.append(np.array([EOS_ID], dtype=np.uint16))
                    total_tokens += len(ids) + 1
                    total_docs += 1
            if chunks:
                np.concatenate(chunks).tofile(out_f)

    elapsed = round(time.perf_counter() - t0, 1)
    size_bytes = dst.stat().st_size
    assert size_bytes == total_tokens * 2
    assert max_id < 32768
    return {
        "source": str(src),
        "output": str(dst),
        "docs": total_docs,
        "tokens": total_tokens,
        "tokens_m": round(total_tokens / 1e6, 2),
        "max_token_id": max_id,
        "bin_mb": round(size_bytes / (1024 * 1024), 2),
        "elapsed_sec": elapsed,
        "tok_per_sec": round(total_tokens / max(0.01, elapsed), 1),
    }


def main() -> None:
    tok = Tokenizer.from_file(str(TOK_JSON))
    print("=== Track 2 v2 Step 3: Tokenizing v2 corpus to uint16 binaries ===", flush=True)
    tr = tokenize_file(tok, DATA_DIR / "corpus_train.txt", DATA_DIR / "train.bin")
    va = tokenize_file(tok, DATA_DIR / "corpus_val.txt", DATA_DIR / "val.bin")
    stats = {
        "dtype": "uint16",
        "eos_token_id": EOS_ID,
        "train": tr,
        "val": va,
        "total_tokens": tr["tokens"] + va["tokens"],
        "total_tokens_m": round((tr["tokens"] + va["tokens"]) / 1e6, 2),
    }
    (DATA_DIR / "bin_stats.json").write_text(json.dumps(stats, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"  Train: {tr['tokens']:,} tok ({tr['bin_mb']} MiB in {tr['elapsed_sec']}s)", flush=True)
    print(f"  Val  : {va['tokens']:,} tok ({va['bin_mb']} MiB in {va['elapsed_sec']}s)", flush=True)
    print(f"  Total: {stats['total_tokens']:,} tok ({stats['total_tokens_m']}M)", flush=True)


if __name__ == "__main__":
    main()
