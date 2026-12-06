#!/usr/bin/env python3
"""
Track 2 v2 Step 2: Train custom 32,768-vocab ByteLevel BPE tokenizer on v2 corpus
and benchmark compression against v1 (16k) and MiMo-9B (248k).
"""
from __future__ import annotations

import json
import time
import os
from pathlib import Path
from typing import Iterator

from tokenizers import Tokenizer, decoders, models, pre_tokenizers, processors, trainers
from transformers import AutoTokenizer, PreTrainedTokenizerFast

ROOT = Path(os.environ.get("NOAHS_ARK_WORK_DIR", str(Path(__file__).resolve().parent)))
TRAIN_TXT = ROOT / "data" / "corpus_train.txt"
TOK_DIR = ROOT / "tokenizer"
V1_TOK_DIR = Path(os.environ.get("NOAHS_ARK_COMPARE_TOK_V1", "__disabled__"))
MIMO_DIR = Path(os.environ.get("NOAHS_ARK_COMPARE_TOK_MIMO", "__disabled__"))

VOCAB_SIZE = 32768
MAX_BPE_TRAIN_BYTES = 320 * 1024 * 1024  # Train BPE on first 320 MiB shuffled corpus (fast & representative)
SPECIAL_TOKENS = [
    "<|endoftext|>",
    "<|pad|>",
    "<|im_start|>",
    "<|im_end|>",
    "<think>",
    "</think>",
]

BENCH_SAMPLES = {
    "japanese": (
        "ローカル環境で大規模言語モデルを高速に動作させるには、メモリ帯域幅と量子化精度のバランスが極めて重要です。"
        "特にハイブリッド構造では、線形状態層が長文脈の計算コストを抑えつつ、一定間隔で配置されたフルアテンション層が"
        "正確な文脈参照を担います。日本語とプログラミングコードを混在させた独自トークナイザを学習することで、"
        "小さな語彙サイズでも高い圧縮率と安定した生成品質を両立できます。"
    ),
    "rust": (
        "use std::collections::HashMap;\n"
        "use tokio::sync::RwLock;\n\n"
        "pub async fn get_or_insert(cache: &RwLock<HashMap<String, Vec<u8>>>, key: &str) -> Option<Vec<u8>> {\n"
        "    if let Some(val) = cache.read().await.get(key) {\n"
        "        return Some(val.clone());\n"
        "    }\n"
        "    let mut guard = cache.write().await;\n"
        "    guard.insert(key.to_string(), vec![1, 2, 3, 4]);\n"
        "    guard.get(key).cloned()\n"
        "}\n"
    ),
    "python": (
        "from dataclasses import dataclass\n"
        "from pathlib import Path\n"
        "import hashlib\n\n"
        "@dataclass(frozen=True)\n"
        "class FileDigest:\n"
        "    path: str\n"
        "    sha256: str\n\n"
        "def compute_digest(path: Path, chunk_size: int = 65536) -> FileDigest:\n"
        "    h = hashlib.sha256()\n"
        "    with path.open('rb') as f:\n"
        "        while block := f.read(chunk_size):\n"
        "            h.update(block)\n"
        "    return FileDigest(path=str(path), sha256=h.hexdigest())\n"
    ),
    "json": (
        '{"model": "scratch-qwen3-126m-v2", "vocab_size": 32768, "layers": 16, "hidden_size": 768, '
        '"tools": [{"name": "read_file", "arguments": {"path": "src/main.rs", "start_line": 1, "end_line": 80}}], '
        '"metrics": {"train_loss": 2.41, "val_loss": 2.55, "tokens_per_sec": 62400.5, "ok": true}}'
    ),
}


def iter_clean_docs(path: Path, max_bytes: int) -> Iterator[str]:
    buf: list[str] = []
    acc_bytes = 0
    with path.open("r", encoding="utf-8") as f:
        for line in f:
            if "\x0c" in line:
                parts = line.split("\x0c")
                buf.append(parts[0])
                doc = "".join(buf).strip()
                if doc:
                    acc_bytes += len(doc.encode("utf-8"))
                    yield doc
                    if acc_bytes >= max_bytes:
                        return
                buf = [parts[-1]]
                for mid in parts[1:-1]:
                    m = mid.strip()
                    if m:
                        acc_bytes += len(m.encode("utf-8"))
                        yield m
                        if acc_bytes >= max_bytes:
                            return
            else:
                buf.append(line)
    last = "".join(buf).strip()
    if last and acc_bytes < max_bytes:
        yield last


def main() -> None:
    t0 = time.perf_counter()
    TOK_DIR.mkdir(parents=True, exist_ok=True)
    print(f"=== Track 2 v2 Step 2: Training 32k ByteLevel BPE (vocab_size={VOCAB_SIZE}) ===", flush=True)

    tok = Tokenizer(models.BPE(unk_token=None))
    tok.pre_tokenizer = pre_tokenizers.ByteLevel(add_prefix_space=False)
    tok.decoder = decoders.ByteLevel()
    tok.post_processor = processors.ByteLevel(trim_offsets=False)

    trainer = trainers.BpeTrainer(
        vocab_size=VOCAB_SIZE,
        min_frequency=2,
        show_progress=True,
        initial_alphabet=pre_tokenizers.ByteLevel.alphabet(),
        special_tokens=SPECIAL_TOKENS,
    )
    tok.train_from_iterator(iter_clean_docs(TRAIN_TXT, MAX_BPE_TRAIN_BYTES), trainer=trainer)

    tok_json = TOK_DIR / "tokenizer.json"
    tok.save(str(tok_json))

    hf_tok = PreTrainedTokenizerFast(
        tokenizer_file=str(tok_json),
        eos_token="<|endoftext|>",
        pad_token="<|pad|>",
        unk_token=None,
        bos_token=None,
        additional_special_tokens=["<|im_start|>", "<|im_end|>", "<think>", "</think>"],
        clean_up_tokenization_spaces=False,
    )
    hf_tok.save_pretrained(str(TOK_DIR))

    reloaded = AutoTokenizer.from_pretrained(str(TOK_DIR))
    actual_vocab = len(reloaded)
    special_ids = {s: reloaded.convert_tokens_to_ids(s) for s in SPECIAL_TOKENS}
    print(f"Trained & verified 32k tokenizer in {time.perf_counter()-t0:.1f}s | vocab={actual_vocab} | special={special_ids}", flush=True)

    v1_tok = AutoTokenizer.from_pretrained(str(V1_TOK_DIR))
    mimo_tok = AutoTokenizer.from_pretrained(str(MIMO_DIR))

    comparisons = {}
    for name, text in BENCH_SAMPLES.items():
        v2_ids = reloaded.encode(text, add_special_tokens=False)
        decoded = reloaded.decode(v2_ids, skip_special_tokens=False)
        assert decoded == text, f"Round-trip mismatch on {name}!"

        v1_ids = v1_tok.encode(text, add_special_tokens=False)
        mimo_ids = mimo_tok.encode(text, add_special_tokens=False)
        chars = len(text)
        utf8_bytes = len(text.encode("utf-8"))
        comparisons[name] = {
            "chars": chars,
            "utf8_bytes": utf8_bytes,
            "v2_32k_tokens": len(v2_ids),
            "v2_32k_chars_per_tok": round(chars / max(1, len(v2_ids)), 3),
            "v1_16k_tokens": len(v1_ids),
            "mimo_248k_tokens": len(mimo_ids),
            "ratio_v2_vs_v1": round(len(v2_ids) / max(1, len(v1_ids)), 3),
            "ratio_v2_vs_mimo": round(len(v2_ids) / max(1, len(mimo_ids)), 3),
        }

    report = {
        "vocab_size_actual": actual_vocab,
        "special_token_ids": special_ids,
        "round_trip_lossless_all": True,
        "train_elapsed_sec": round(time.perf_counter() - t0, 1),
        "comparisons": comparisons,
    }
    (TOK_DIR / "tokenizer_report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps(report, ensure_ascii=False, indent=2), flush=True)


if __name__ == "__main__":
    main()
