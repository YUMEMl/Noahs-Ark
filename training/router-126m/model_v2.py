#!/usr/bin/env python3
"""
Track 2 v2: Pure PyTorch From-Scratch 125.86M Qwen3-Compatible Transformer (2048 ctx).

Upgrades over v1 (51.92M / 512 ctx / 16k vocab):
  - 2.42x capacity: 125,856,512 unique params (hidden=768, layers=16, heads=12, kv_heads=4, ffn=2048)
  - 4x native context: max_position_embeddings=2048, rope_theta=100000.0 (no 512 ctx cap in llama.cpp!)
  - 2x custom vocab: vocab_size=32,768 (still fits np.uint16, stronger JP & code compression)
  - Built-in activation gradient checkpointing (`use_reentrant=False`) for RTX 4070 Ti 12GB / RTX 2080 Ti 11GB FP16 safety

Zero imports or inheritance from `transformers` model classes; 100% state_dict compatible with
Hugging Face `Qwen3ForCausalLM` and llama.cpp GGUF conversion.
"""
from __future__ import annotations

import math
from dataclasses import asdict, dataclass
from typing import Optional

import torch
import torch.nn as nn
import torch.nn.functional as F
from torch.utils.checkpoint import checkpoint


@dataclass
class Qwen3V2Config:
    vocab_size: int = 32768
    hidden_size: int = 768
    num_hidden_layers: int = 16
    num_attention_heads: int = 12
    num_key_value_heads: int = 4
    head_dim: int = 64
    intermediate_size: int = 2048
    max_position_embeddings: int = 2048
    rope_theta: float = 100000.0
    rms_norm_eps: float = 1e-6
    tie_word_embeddings: bool = True
    initializer_range: float = 0.02

    def __post_init__(self) -> None:
        assert self.num_attention_heads * self.head_dim == self.hidden_size, (
            f"num_attention_heads ({self.num_attention_heads}) * head_dim ({self.head_dim}) != hidden_size ({self.hidden_size})"
        )
        assert self.num_attention_heads % self.num_key_value_heads == 0, (
            "num_attention_heads must be divisible by num_key_value_heads"
        )

    def to_hf_qwen3_config_dict(self) -> dict:
        d = asdict(self)
        return {
            "architectures": ["Qwen3ForCausalLM"],
            "model_type": "qwen3",
            "attention_bias": False,
            "attention_dropout": 0.0,
            "bos_token_id": None,
            "eos_token_id": 0,
            "pad_token_id": 1,
            "hidden_act": "silu",
            "use_cache": True,
            "use_sliding_window": False,
            **d,
        }


class RMSNorm(nn.Module):
    """RMSNorm computed strictly in float32 for FP16 AMP numerical safety."""

    def __init__(self, dim: int, eps: float = 1e-6) -> None:
        super().__init__()
        self.eps = eps
        self.weight = nn.Parameter(torch.ones(dim))

    def forward(self, x: torch.Tensor) -> torch.Tensor:
        orig_dtype = x.dtype
        x_f32 = x.to(torch.float32)
        inv_rms = torch.rsqrt(x_f32.pow(2).mean(dim=-1, keepdim=True) + self.eps)
        out = (x_f32 * inv_rms) * self.weight.to(torch.float32)
        return out.to(orig_dtype)


class RotaryEmbedding(nn.Module):
    """Precomputed float32 RoPE cos/sin cache (theta=100000 for 2048+ ctx)."""

    def __init__(self, head_dim: int, max_seq_len: int, theta: float = 100000.0) -> None:
        super().__init__()
        assert head_dim % 2 == 0
        self.head_dim = head_dim
        self.max_seq_len = max_seq_len
        self.theta = theta

        inv_freq = 1.0 / (theta ** (torch.arange(0, head_dim, 2, dtype=torch.float32) / head_dim))
        self.register_buffer("inv_freq", inv_freq, persistent=False)
        self._build_cache(max_seq_len)

    def _build_cache(self, seq_len: int) -> None:
        positions = torch.arange(seq_len, dtype=torch.float32, device=self.inv_freq.device)
        freqs = torch.outer(positions, self.inv_freq)
        emb = torch.cat([freqs, freqs], dim=-1)
        self.register_buffer("cos_cached", emb.cos(), persistent=False)
        self.register_buffer("sin_cached", emb.sin(), persistent=False)

    def get_cos_sin(self, seq_len: int, past_len: int = 0) -> tuple[torch.Tensor, torch.Tensor]:
        need = past_len + seq_len
        if need > self.cos_cached.shape[0]:
            self._build_cache(need)
        cos = self.cos_cached[past_len:need]
        sin = self.sin_cached[past_len:need]
        return cos.unsqueeze(0).unsqueeze(0), sin.unsqueeze(0).unsqueeze(0)


def rotate_half(x: torch.Tensor) -> torch.Tensor:
    half = x.shape[-1] // 2
    return torch.cat((-x[..., half:], x[..., :half]), dim=-1)


def apply_rope(
    q: torch.Tensor, k: torch.Tensor, cos: torch.Tensor, sin: torch.Tensor
) -> tuple[torch.Tensor, torch.Tensor]:
    q_dtype, k_dtype = q.dtype, k.dtype
    qf = q.to(torch.float32)
    kf = k.to(torch.float32)
    q_rot = (qf * cos) + (rotate_half(qf) * sin)
    k_rot = (kf * cos) + (rotate_half(kf) * sin)
    return q_rot.to(q_dtype), k_rot.to(k_dtype)


class Qwen3Attention(nn.Module):
    """Grouped-Query Attention (12Q / 4KV) with per-head QK-Norm, RoPE, SDPA, KV-Cache."""

    def __init__(self, cfg: Qwen3V2Config) -> None:
        super().__init__()
        self.num_heads = cfg.num_attention_heads
        self.num_kv_heads = cfg.num_key_value_heads
        self.num_kv_groups = self.num_heads // self.num_kv_heads
        self.head_dim = cfg.head_dim
        self.hidden_size = cfg.hidden_size

        self.q_proj = nn.Linear(cfg.hidden_size, self.num_heads * self.head_dim, bias=False)
        self.k_proj = nn.Linear(cfg.hidden_size, self.num_kv_heads * self.head_dim, bias=False)
        self.v_proj = nn.Linear(cfg.hidden_size, self.num_kv_heads * self.head_dim, bias=False)
        self.o_proj = nn.Linear(self.num_heads * self.head_dim, cfg.hidden_size, bias=False)

        self.q_norm = RMSNorm(self.head_dim, eps=cfg.rms_norm_eps)
        self.k_norm = RMSNorm(self.head_dim, eps=cfg.rms_norm_eps)

    def forward(
        self,
        x: torch.Tensor,
        cos: torch.Tensor,
        sin: torch.Tensor,
        past_kv: Optional[tuple[torch.Tensor, torch.Tensor]] = None,
        use_cache: bool = False,
    ) -> tuple[torch.Tensor, Optional[tuple[torch.Tensor, torch.Tensor]]]:
        bsz, seq_len, _ = x.shape

        q = self.q_proj(x).view(bsz, seq_len, self.num_heads, self.head_dim)
        k = self.k_proj(x).view(bsz, seq_len, self.num_kv_heads, self.head_dim)
        v = self.v_proj(x).view(bsz, seq_len, self.num_kv_heads, self.head_dim)

        q = self.q_norm(q).transpose(1, 2)
        k = self.k_norm(k).transpose(1, 2)
        v = v.transpose(1, 2)

        q, k = apply_rope(q, k, cos, sin)

        if past_kv is not None:
            past_k, past_v = past_kv
            k = torch.cat([past_k, k], dim=2)
            v = torch.cat([past_v, v], dim=2)

        present_kv = (k, v) if use_cache else None

        if self.num_kv_groups > 1:
            k_attn = k.repeat_interleave(self.num_kv_groups, dim=1)
            v_attn = v.repeat_interleave(self.num_kv_groups, dim=1)
        else:
            k_attn, v_attn = k, v

        if past_kv is None:
            attn_out = F.scaled_dot_product_attention(q, k_attn, v_attn, is_causal=(seq_len > 1))
        elif seq_len == 1:
            attn_out = F.scaled_dot_product_attention(q, k_attn, v_attn, is_causal=False)
        else:
            total_k = k_attn.shape[2]
            past_len = total_k - seq_len
            q_pos = torch.arange(past_len, total_k, device=x.device).unsqueeze(1)
            k_pos = torch.arange(0, total_k, device=x.device).unsqueeze(0)
            causal_mask = k_pos <= q_pos
            attn_out = F.scaled_dot_product_attention(q, k_attn, v_attn, attn_mask=causal_mask)

        attn_out = attn_out.transpose(1, 2).contiguous().view(bsz, seq_len, self.hidden_size)
        return self.o_proj(attn_out), present_kv


class Qwen3MLP(nn.Module):
    """SwiGLU FFN."""

    def __init__(self, cfg: Qwen3V2Config) -> None:
        super().__init__()
        self.gate_proj = nn.Linear(cfg.hidden_size, cfg.intermediate_size, bias=False)
        self.up_proj = nn.Linear(cfg.hidden_size, cfg.intermediate_size, bias=False)
        self.down_proj = nn.Linear(cfg.intermediate_size, cfg.hidden_size, bias=False)

    def forward(self, x: torch.Tensor) -> torch.Tensor:
        return self.down_proj(F.silu(self.gate_proj(x)) * self.up_proj(x))


class Qwen3DecoderLayer(nn.Module):
    def __init__(self, cfg: Qwen3V2Config) -> None:
        super().__init__()
        self.input_layernorm = RMSNorm(cfg.hidden_size, eps=cfg.rms_norm_eps)
        self.self_attn = Qwen3Attention(cfg)
        self.post_attention_layernorm = RMSNorm(cfg.hidden_size, eps=cfg.rms_norm_eps)
        self.mlp = Qwen3MLP(cfg)

    def forward(
        self,
        x: torch.Tensor,
        cos: torch.Tensor,
        sin: torch.Tensor,
        past_kv: Optional[tuple[torch.Tensor, torch.Tensor]] = None,
        use_cache: bool = False,
    ) -> tuple[torch.Tensor, Optional[tuple[torch.Tensor, torch.Tensor]]]:
        h, present_kv = self.self_attn(
            self.input_layernorm(x), cos, sin, past_kv=past_kv, use_cache=use_cache
        )
        x = x + h
        x = x + self.mlp(self.post_attention_layernorm(x))
        return x, present_kv


class Qwen3V2Backbone(nn.Module):
    def __init__(self, cfg: Qwen3V2Config) -> None:
        super().__init__()
        self.cfg = cfg
        self.embed_tokens = nn.Embedding(cfg.vocab_size, cfg.hidden_size)
        self.layers = nn.ModuleList([Qwen3DecoderLayer(cfg) for _ in range(cfg.num_hidden_layers)])
        self.norm = RMSNorm(cfg.hidden_size, eps=cfg.rms_norm_eps)
        self.rotary_emb = RotaryEmbedding(
            head_dim=cfg.head_dim,
            max_seq_len=cfg.max_position_embeddings,
            theta=cfg.rope_theta,
        )
        self.gradient_checkpointing = False

    def forward(
        self,
        input_ids: torch.Tensor,
        past_key_values: Optional[list[tuple[torch.Tensor, torch.Tensor]]] = None,
        use_cache: bool = False,
    ) -> tuple[torch.Tensor, Optional[list[tuple[torch.Tensor, torch.Tensor]]]]:
        _, seq_len = input_ids.shape
        past_len = past_key_values[0][0].shape[2] if past_key_values is not None else 0
        cos, sin = self.rotary_emb.get_cos_sin(seq_len=seq_len, past_len=past_len)

        h = self.embed_tokens(input_ids)
        next_kvs: list[tuple[torch.Tensor, torch.Tensor]] = []

        use_ckpt = self.gradient_checkpointing and self.training and (not use_cache)
        for idx, layer in enumerate(self.layers):
            if use_ckpt:
                def _layer_fn(hidden_in: torch.Tensor, c: torch.Tensor, s: torch.Tensor, lyr=layer) -> torch.Tensor:
                    out_h, _ = lyr(hidden_in, c, s, past_kv=None, use_cache=False)
                    return out_h
                h = checkpoint(_layer_fn, h, cos, sin, use_reentrant=False)
            else:
                layer_past = past_key_values[idx] if past_key_values is not None else None
                h, present_kv = layer(h, cos, sin, past_kv=layer_past, use_cache=use_cache)
                if use_cache and present_kv is not None:
                    next_kvs.append(present_kv)

        h = self.norm(h)
        return h, (next_kvs if use_cache else None)


class Qwen3V2ForCausalLM(nn.Module):
    """Pure PyTorch 125.86M Qwen3-compatible Causal LM (2048 ctx)."""

    def __init__(self, cfg: Qwen3V2Config) -> None:
        super().__init__()
        self.config = cfg
        self.model = Qwen3V2Backbone(cfg)
        self.lm_head = nn.Linear(cfg.hidden_size, cfg.vocab_size, bias=False)

        self._init_weights()
        if cfg.tie_word_embeddings:
            self.lm_head.weight = self.model.embed_tokens.weight

    def set_gradient_checkpointing(self, enabled: bool) -> None:
        self.model.gradient_checkpointing = enabled

    def _init_weights(self) -> None:
        std = self.config.initializer_range
        residual_std = std / math.sqrt(2.0 * self.config.num_hidden_layers)
        for name, module in self.named_modules():
            if isinstance(module, nn.Linear):
                s = residual_std if (name.endswith("o_proj") or name.endswith("down_proj")) else std
                nn.init.normal_(module.weight, mean=0.0, std=s)
            elif isinstance(module, nn.Embedding):
                nn.init.normal_(module.weight, mean=0.0, std=std)
            elif isinstance(module, RMSNorm):
                nn.init.ones_(module.weight)

    def num_parameters(self, unique_only: bool = True) -> int:
        if not unique_only:
            return sum(p.numel() for p in self.parameters())
        seen: set[int] = set()
        total = 0
        for p in self.parameters():
            ptr = p.data_ptr()
            if ptr not in seen:
                seen.add(ptr)
                total += p.numel()
        return total

    def forward(
        self,
        input_ids: torch.Tensor,
        labels: Optional[torch.Tensor] = None,
        past_key_values: Optional[list[tuple[torch.Tensor, torch.Tensor]]] = None,
        use_cache: bool = False,
    ) -> dict[str, object]:
        hidden, next_kvs = self.model(
            input_ids=input_ids, past_key_values=past_key_values, use_cache=use_cache
        )
        logits = self.lm_head(hidden)
        loss = None
        if labels is not None:
            loss = F.cross_entropy(
                logits.to(torch.float32).view(-1, self.config.vocab_size),
                labels.view(-1),
                ignore_index=-100,
            )
        return {"logits": logits, "loss": loss, "past_key_values": next_kvs}

    @torch.inference_mode()
    def generate(
        self,
        input_ids: torch.Tensor,
        max_new_tokens: int = 64,
        temperature: float = 0.8,
        top_p: float = 0.9,
        eos_token_id: Optional[int] = 0,
    ) -> torch.Tensor:
        self.eval()
        cur = input_ids
        out = self.forward(cur, use_cache=True)
        past_kv = out["past_key_values"]
        next_logits = out["logits"][:, -1, :].to(torch.float32)

        generated = [cur]
        for _ in range(max_new_tokens):
            if temperature <= 0.0:
                next_tok = torch.argmax(next_logits, dim=-1, keepdim=True)
            else:
                scaled = next_logits / temperature
                probs = F.softmax(scaled, dim=-1)
                if 0.0 < top_p < 1.0:
                    sorted_probs, sorted_idx = torch.sort(probs, descending=True, dim=-1)
                    cdf = torch.cumsum(sorted_probs, dim=-1)
                    mask = (cdf - sorted_probs) > top_p
                    sorted_probs = sorted_probs.masked_fill(mask, 0.0)
                    sorted_probs = sorted_probs / sorted_probs.sum(dim=-1, keepdim=True).clamp_min(1e-12)
                    sampled = torch.multinomial(sorted_probs, num_samples=1)
                    next_tok = torch.gather(sorted_idx, -1, sampled)
                else:
                    next_tok = torch.multinomial(probs, num_samples=1)

            generated.append(next_tok)
            if eos_token_id is not None and int(next_tok[0, 0].item()) == eos_token_id:
                break
            step_out = self.forward(next_tok, past_key_values=past_kv, use_cache=True)
            past_kv = step_out["past_key_values"]
            next_logits = step_out["logits"][:, -1, :].to(torch.float32)

        return torch.cat(generated, dim=1)
