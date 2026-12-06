# Noah's Ark Router 126M — Full-Scratch Training Pipeline

Reproducible end-to-end PyTorch pipeline used to train **[Noah's Ark Router 126M](https://huggingface.co/y0mes/Noahs-Ark-Router-126M)** completely from scratch on consumer 11–12 GB GPUs (**RTX 4070 Ti 12 GB / RTX 2080 Ti 11 GB**).

- **Architecture**: Pure PyTorch Qwen3-compatible Transformer (`125.86M` params, `n_embd=768`, GQA + QK-Norm + SwiGLU + RoPE, `2,048` context window)
- **Tokenizer**: Custom `32,768`-vocab ByteLevel BPE trained from scratch (100% HF ↔ GGUF token-ID & detokenize equivalence)
- **Pretraining**: `175M` tokens (`~709 MiB` deduplicated open corpus: Japanese Wikipedia, Rust/Python/TypeScript/C++ from The Stack Smol XL, Cosmopedia-100k, TinyStories) — `0` NaN/Inf, HF `Qwen3ForCausalLM` export verified (`max_diff = 5.25e-06`)
- **SFT & Intent Routing**: Multi-turn dialogues, short `<local_document>` RAG, contrastive Rust/Python/TS/C++ pairs, and 4-class JSON intent routing (`chat` / `code` / `rag` / `agent`) with strict zero-leak verification against `eval/router_val_60.jsonl`

![Pretraining Loss Curve](pretrain_v2_175m_curve.svg)

## Verified Results (RTX 4070 Ti 12 GB / RTX 2080 Ti 11 GB)

| Model | Size | Router Val (`eval/router_val_60.jsonl`) | Valid JSON | Median Latency | Gen Speed |
| --- | ---: | ---: | ---: | ---: | ---: |
| `Noahs-Ark-Router-126M-F16.gguf` | 241.4 MB | **96.7% (58/60)** | 100.0% | **20.7 ms** (TTFT 24.8 ms) | 437.5 tok/s |
| `Noahs-Ark-Router-126M-Q8_0.gguf` | 128.9 MB | **95.0% (57/60)** | 100.0% | **21.8 ms** (TTFT 21.2 ms) | 515.2 tok/s |

## Reproducible 9-Step Pipeline

```powershell
cd training/router-126m
pip install -r requirements.txt

# 0. Unit-test the pure PyTorch 125.86M Qwen3 model (forward/backward/HF parity)
python test_model_v2.py

# 1. Collect & deduplicate ~709 MiB open corpus (JP / Code / EN Edu)
python 01_prepare_corpus_v2.py

# 2. Train custom 32k ByteLevel BPE tokenizer
python 02_train_tokenizer_v2.py

# 3. Tokenize corpus to binary uint16 shards
python 03_tokenize_to_bin_v2.py

# 4. Run 100-step FP16 smoke test (~5.4 GB VRAM)
python 04_smoke_pretrain_v2.py

# 5. Full 175M-token pretraining (2048 ctx)
python 05_pretrain_v2.py

# 6. Evaluate domain PPL & export to Hugging Face Qwen3ForCausalLM format
python 06_eval_and_export_v2.py

# 7. Build multi-turn + contrastive code + 4-class router SFT dataset (zero-leak checked)
python 07_build_sft_data_v2.py

# 8. Run Full SFT & export best HF checkpoint
python 08_train_sft_v2.py

# 9. Convert to F16 & Q8_0 GGUF via llama.cpp
$env:LLAMA_CPP_REPO = "path\to\llama.cpp"
.\09_convert_gguf_v2.ps1

# 10. Evaluate GGUF tokenizer parity, latency, and 60-question router benchmark
$env:LLAMA_SERVER_EXE = "path\to\llama-server.exe"
python 10_eval_gguf_v2.py
```

## Optional Environment Variables

- `NOAHS_ARK_WORK_DIR`: Override output directory for data/checkpoints (defaults to `training/router-126m`).
- `NOAHS_ARK_ROUTER_VAL`: Override held-out router evaluation JSONL path (defaults to `eval/router_val_60.jsonl`).
- `LLAMA_CPP_REPO` / `LLAMA_SERVER_EXE`: Paths to your local `llama.cpp` checkout and `llama-server` binary.

## License

Released under the [MIT License](../../LICENSE).
