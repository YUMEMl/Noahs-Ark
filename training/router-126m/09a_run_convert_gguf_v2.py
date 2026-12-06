#!/usr/bin/env python3
"""
In-memory pre-tokenizer wrapper for llama.cpp convert_hf_to_gguf.py (v2 32k ByteLevel BPE).
Binds TextModel.get_vocab_base_pre -> 'gpt-2' without touching the llama.cpp repository.
"""
from __future__ import annotations

import sys
import os
from pathlib import Path

LLAMA_REPO = Path(os.environ.get("LLAMA_CPP_REPO", "llama.cpp"))
if not LLAMA_REPO.is_dir():
    raise SystemExit(f"Set LLAMA_CPP_REPO to your llama.cpp checkout (not found: {LLAMA_REPO})")
sys.path.insert(0, str(LLAMA_REPO))

import convert_hf_to_gguf  # type: ignore  # noqa: E402
from conversion.base import TextModel  # type: ignore  # noqa: E402

_orig_get_vocab_base_pre = TextModel.get_vocab_base_pre


def _custom_get_vocab_base_pre(self, tokenizer) -> str:
    try:
        return _orig_get_vocab_base_pre(self, tokenizer)
    except NotImplementedError:
        print("[wrapper] Custom 32k ByteLevel(use_regex=True) tokenizer -> setting tokenizer.ggml.pre = 'gpt-2'", flush=True)
        return "gpt-2"


TextModel.get_vocab_base_pre = _custom_get_vocab_base_pre

if __name__ == "__main__":
    convert_hf_to_gguf.main()
