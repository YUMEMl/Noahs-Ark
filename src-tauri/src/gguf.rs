//! Pure-Rust GGUF v2/v3 ヘッダーパーサー & 正確な VRAM / KV キャッシュ見積りエンジン
//!
//! ローカル `.gguf` ファイルの先頭または Hugging Face URL の HTTP Range（先頭 256 KB のみ）から
//! メタデータ KV を読み取り、モデル本体 + KV キャッシュ（FP16 / Q8_0 / Q4_0）+ ランタイムオーバーヘッドを算出する。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;

const GGUF_MAGIC: &[u8; 4] = b"GGUF";
const MAX_HEADER_INSPECT_BYTES: usize = 512 * 1024; // 512 KB bounded read
const MAX_KV_ENTRIES: u64 = 4096;
const MAX_STRING_LEN: u64 = 128 * 1024;
const MAX_ARRAY_LEN: u64 = 16_384;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GgufMetadata {
    pub version: u32,
    pub tensor_count: u64,
    pub architecture: String,
    pub name: String,
    pub file_type_label: String,
    pub block_count: u32,
    /// Full-Attention で KV キャッシュを実際に消費する層数（ハイブリッド SSM/Attention モデルでは block_count より小さい）
    #[serde(default)]
    pub kv_layer_count: u32,
    pub context_length: u32,
    pub embedding_length: u32,
    pub head_count: u32,
    pub head_count_kv: u32,
    pub key_length: u32,
    pub value_length: u32,
    pub has_chat_template: bool,
    pub file_size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VramFitReport {
    pub metadata: GgufMetadata,
    pub requested_ctx: u32,
    pub kv_cache_type: String,
    pub weights_gb: f64,
    pub kv_cache_gb: f64,
    pub runtime_overhead_gb: f64,
    pub total_vram_gb: f64,
    pub available_vram_gb: f64,
    /// "fits_comfortably" | "tight_fit" | "overflow"
    pub fit_status: String,
    pub recommended_ctx: u32,
    pub recommended_kv_type: String,
    pub suggested_args: String,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
enum GgufValue {
    Uint(u64),
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    BoolArray(Vec<bool>),
    ArrayLen(usize),
}

fn read_u8(cur: &mut Cursor<&[u8]>) -> Result<u8, String> {
    let mut b = [0u8; 1];
    cur.read_exact(&mut b)
        .map_err(|_| "Unexpected EOF while reading GGUF u8".to_string())?;
    Ok(b[0])
}

fn read_u16(cur: &mut Cursor<&[u8]>) -> Result<u16, String> {
    let mut b = [0u8; 2];
    cur.read_exact(&mut b)
        .map_err(|_| "Unexpected EOF while reading GGUF u16".to_string())?;
    Ok(u16::from_le_bytes(b))
}

fn read_u32(cur: &mut Cursor<&[u8]>) -> Result<u32, String> {
    let mut b = [0u8; 4];
    cur.read_exact(&mut b)
        .map_err(|_| "Unexpected EOF while reading GGUF u32".to_string())?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64(cur: &mut Cursor<&[u8]>) -> Result<u64, String> {
    let mut b = [0u8; 8];
    cur.read_exact(&mut b)
        .map_err(|_| "Unexpected EOF while reading GGUF u64".to_string())?;
    Ok(u64::from_le_bytes(b))
}

fn read_i32(cur: &mut Cursor<&[u8]>) -> Result<i32, String> {
    let mut b = [0u8; 4];
    cur.read_exact(&mut b)
        .map_err(|_| "Unexpected EOF while reading GGUF i32".to_string())?;
    Ok(i32::from_le_bytes(b))
}

fn read_i64(cur: &mut Cursor<&[u8]>) -> Result<i64, String> {
    let mut b = [0u8; 8];
    cur.read_exact(&mut b)
        .map_err(|_| "Unexpected EOF while reading GGUF i64".to_string())?;
    Ok(i64::from_le_bytes(b))
}

fn read_f32(cur: &mut Cursor<&[u8]>) -> Result<f32, String> {
    let mut b = [0u8; 4];
    cur.read_exact(&mut b)
        .map_err(|_| "Unexpected EOF while reading GGUF f32".to_string())?;
    Ok(f32::from_le_bytes(b))
}

fn read_f64(cur: &mut Cursor<&[u8]>) -> Result<f64, String> {
    let mut b = [0u8; 8];
    cur.read_exact(&mut b)
        .map_err(|_| "Unexpected EOF while reading GGUF f64".to_string())?;
    Ok(f64::from_le_bytes(b))
}

fn read_gguf_string(cur: &mut Cursor<&[u8]>) -> Result<String, String> {
    let len = read_u64(cur)?;
    if len > MAX_STRING_LEN {
        return Err(format!("GGUF string exceeds safety limit ({} bytes)", len));
    }
    let mut buf = vec![0u8; len as usize];
    cur.read_exact(&mut buf)
        .map_err(|_| "Unexpected EOF while reading GGUF string".to_string())?;
    Ok(String::from_utf8_lossy(&buf).to_string())
}

fn skip_gguf_value(cur: &mut Cursor<&[u8]>, val_type: u32, depth: u8) -> Result<(), String> {
    if depth > 4 {
        return Err("GGUF array nesting too deep".to_string());
    }
    match val_type {
        0 | 1 | 7 => {
            let _ = read_u8(cur)?;
        }
        2 | 3 => {
            let _ = read_u16(cur)?;
        }
        4..=6 => {
            let _ = read_u32(cur)?;
        }
        8 => {
            let len = read_u64(cur)?;
            if len > MAX_STRING_LEN * 8 {
                return Err("GGUF string payload exceeds skip cap".to_string());
            }
            let pos = cur.position().saturating_add(len);
            if pos > cur.get_ref().len() as u64 {
                return Err("Truncated GGUF string".to_string());
            }
            cur.set_position(pos);
        }
        9 => {
            let elem_type = read_u32(cur)?;
            let count = read_u64(cur)?;
            if count > MAX_ARRAY_LEN * 16 {
                return Err("GGUF array too large for header slice".to_string());
            }
            // 固定長配列は O(1) ジャンプでスキップ（tokenizer トークン配列等での高速化）
            let fixed_elem_size: Option<u64> = match elem_type {
                0 | 1 | 7 => Some(1),
                2 | 3 => Some(2),
                4..=6 => Some(4),
                10..=12 => Some(8),
                _ => None,
            };
            if let Some(sz) = fixed_elem_size {
                let jump = count.saturating_mul(sz);
                let pos = cur.position().saturating_add(jump);
                if pos > cur.get_ref().len() as u64 {
                    return Err("Truncated GGUF fixed array".to_string());
                }
                cur.set_position(pos);
            } else {
                for _ in 0..count {
                    skip_gguf_value(cur, elem_type, depth + 1)?;
                }
            }
        }
        10..=12 => {
            let _ = read_u64(cur)?;
        }
        other => return Err(format!("Unknown GGUF value type: {}", other)),
    }
    Ok(())
}

fn read_gguf_value(cur: &mut Cursor<&[u8]>, val_type: u32) -> Result<GgufValue, String> {
    match val_type {
        0 => Ok(GgufValue::Uint(read_u8(cur)? as u64)),
        1 => Ok(GgufValue::Int((read_u8(cur)? as i8) as i64)),
        2 => Ok(GgufValue::Uint(read_u16(cur)? as u64)),
        3 => Ok(GgufValue::Int((read_u16(cur)? as i16) as i64)),
        4 => Ok(GgufValue::Uint(read_u32(cur)? as u64)),
        5 => Ok(GgufValue::Int(read_i32(cur)? as i64)),
        6 => Ok(GgufValue::Float(read_f32(cur)? as f64)),
        7 => Ok(GgufValue::Bool(read_u8(cur)? != 0)),
        8 => Ok(GgufValue::Str(read_gguf_string(cur)?)),
        9 => {
            let elem_type = read_u32(cur)?;
            let count = read_u64(cur)?;
            // 小規模 bool 配列（attention.recurrent_layers 等）は実値を保持してハイブリッド層数を厳密算出
            if elem_type == 7 && count <= 512 {
                let mut flags = Vec::with_capacity(count as usize);
                for _ in 0..count {
                    flags.push(read_u8(cur)? != 0);
                }
                return Ok(GgufValue::BoolArray(flags));
            }
            let fixed_elem_size: Option<u64> = match elem_type {
                0 | 1 | 7 => Some(1),
                2 | 3 => Some(2),
                4..=6 => Some(4),
                10..=12 => Some(8),
                _ => None,
            };
            if let Some(sz) = fixed_elem_size {
                let pos = cur.position().saturating_add(count.saturating_mul(sz));
                if pos > cur.get_ref().len() as u64 {
                    return Err("Truncated GGUF array".to_string());
                }
                cur.set_position(pos);
            } else {
                for _ in 0..count.min(MAX_ARRAY_LEN) {
                    skip_gguf_value(cur, elem_type, 1)?;
                }
                if count > MAX_ARRAY_LEN {
                    return Err("Large string array reached slice boundary".to_string());
                }
            }
            Ok(GgufValue::ArrayLen(count as usize))
        }
        10 => Ok(GgufValue::Uint(read_u64(cur)?)),
        11 => Ok(GgufValue::Int(read_i64(cur)?)),
        12 => Ok(GgufValue::Float(read_f64(cur)?)),
        other => Err(format!("Unsupported GGUF value type: {}", other)),
    }
}

pub fn file_type_to_label(ft: u32) -> String {
    match ft {
        0 => "F32",
        1 => "F16",
        2 => "Q4_0",
        3 => "Q4_1",
        7 => "Q8_0",
        8 => "Q5_0",
        9 => "Q5_1",
        10 => "Q2_K",
        11 => "Q3_K_S",
        12 => "Q3_K_M",
        13 => "Q3_K_L",
        14 => "Q4_K_S",
        15 => "Q4_K_M",
        16 => "Q5_K_S",
        17 => "Q5_K_M",
        18 => "Q6_K",
        19 => "IQ2_XXS",
        20 => "IQ2_XS",
        21 => "IQ3_XXS",
        22 => "IQ1_S",
        23 => "IQ4_NL",
        24 => "IQ3_S",
        25 => "IQ2_S",
        26 | 30 => "IQ4_XS",
        27 => "IQ3_M",
        28 => "IQ1_M",
        29 => "BF16",
        31 => "IQ4_NL",
        32 => "BF16",
        _ => "UNKNOWN",
    }
    .to_string()
}

/// 主力 GGUF と補助 GGUF（`mmproj` Vision プロジェクタまたは投機デコード用 `draft`/`dflash`）の
/// ヘッダーメタデータ互換性を高速検査する（先頭 64 KB のみ読み取り、判定不能時は `None` を返す）。
pub fn inspect_gguf_companion_compat(
    main_path: &Path,
    companion_path: &Path,
    is_mmproj: bool,
) -> Option<bool> {
    const PEEK_BYTES: usize = 64 * 1024;
    let read_head_kv = |p: &Path| -> Option<HashMap<String, GgufValue>> {
        let mut f = File::open(p).ok()?;
        let mut buf = vec![0u8; PEEK_BYTES];
        let mut read_total = 0usize;
        while read_total < PEEK_BYTES {
            match f.read(&mut buf[read_total..]) {
                Ok(0) => break,
                Ok(n) => read_total += n,
                Err(_) => return None,
            }
        }
        buf.truncate(read_total);
        if buf.len() < 24 || &buf[0..4] != GGUF_MAGIC {
            return None;
        }
        let mut cur = Cursor::new(buf.as_slice());
        cur.set_position(4);
        let version = read_u32(&mut cur).ok()?;
        if !(2..=3).contains(&version) {
            return None;
        }
        let _tensor_count = read_u64(&mut cur).ok()?;
        let kv_count = read_u64(&mut cur).ok()?;
        if kv_count > MAX_KV_ENTRIES {
            return None;
        }
        let mut kv = HashMap::new();
        for _ in 0..kv_count {
            let Ok(key) = read_gguf_string(&mut cur) else {
                break;
            };
            let Ok(val_type) = read_u32(&mut cur) else {
                break;
            };
            let wanted = key == "general.architecture"
                || key.ends_with(".embedding_length")
                || key == "clip.vision.projection_dim"
                || key == "clip.projector_type";
            if wanted {
                match read_gguf_value(&mut cur, val_type) {
                    Ok(v) => {
                        kv.insert(key, v);
                    }
                    Err(_) => break,
                }
            } else if skip_gguf_value(&mut cur, val_type, 0).is_err() {
                break;
            }
        }
        Some(kv)
    };

    let main_kv = read_head_kv(main_path)?;
    let comp_kv = read_head_kv(companion_path)?;

    let get_str = |map: &HashMap<String, GgufValue>, k: &str| -> Option<String> {
        match map.get(k) {
            Some(GgufValue::Str(s)) => Some(s.to_ascii_lowercase()),
            _ => None,
        }
    };
    let get_u32 = |map: &HashMap<String, GgufValue>, k: &str| -> Option<u32> {
        match map.get(k) {
            Some(GgufValue::Uint(v)) => u32::try_from(*v).ok(),
            Some(GgufValue::Int(v)) if *v >= 0 => u32::try_from(*v).ok(),
            _ => None,
        }
    };

    let main_arch = get_str(&main_kv, "general.architecture")?;
    let comp_arch = get_str(&comp_kv, "general.architecture")?;
    if main_arch == "clip" {
        return Some(false);
    }

    if is_mmproj {
        if comp_arch != "clip" {
            return Some(false);
        }
        if let Some(proj_type) = get_str(&comp_kv, "clip.projector_type") {
            let arch_mismatch = (proj_type.contains("qwen") && !main_arch.contains("qwen"))
                || (proj_type.contains("gemma") && !main_arch.contains("gemma"))
                || (proj_type.contains("internvl")
                    && !main_arch.contains("qwen")
                    && !main_arch.contains("intern")
                    && !main_arch.contains("llama"));
            if arch_mismatch {
                return Some(false);
            }
        }
        let main_emb = get_u32(&main_kv, &format!("{}.embedding_length", main_arch));
        let proj_dim = get_u32(&comp_kv, "clip.vision.projection_dim");
        if let (Some(me), Some(pd)) = (main_emb, proj_dim) {
            if me > 0 && pd > 0 {
                return Some(me == pd);
            }
        }
        None
    } else {
        if comp_arch == "clip" {
            return Some(false);
        }
        if comp_arch.contains("dflash") {
            let main_emb = get_u32(&main_kv, &format!("{}.embedding_length", main_arch));
            let comp_emb = get_u32(&comp_kv, &format!("{}.embedding_length", comp_arch));
            if let (Some(me), Some(ce)) = (main_emb, comp_emb) {
                if me > 0 && ce > 0 {
                    return Some(me == ce);
                }
            }
            return None;
        }
        fn arch_group(a: &str) -> &str {
            if a.starts_with("qwen") {
                "qwen"
            } else if a.starts_with("gemma") {
                "gemma"
            } else if a.starts_with("deepseek") {
                "deepseek"
            } else if a.starts_with("phi") {
                "phi"
            } else if a == "llama" || a.starts_with("mistral") {
                "llama"
            } else {
                a
            }
        }
        Some(arch_group(&main_arch) == arch_group(&comp_arch))
    }
}

/// メモリ上の GGUF 先頭スライスからメタデータを安全に抽出する（トークナイザー巨大配列で切れても取得済み KV を活用）
pub fn parse_gguf_header_bytes(bytes: &[u8], total_file_size: u64) -> Result<GgufMetadata, String> {
    if bytes.len() < 24 {
        return Err("File is too small to be a valid GGUF binary.".to_string());
    }
    if &bytes[0..4] != GGUF_MAGIC {
        return Err("Invalid GGUF magic header (expected 'GGUF').".to_string());
    }

    let mut cur = Cursor::new(bytes);
    cur.set_position(4);
    let version = read_u32(&mut cur)?;
    if !(2..=3).contains(&version) {
        return Err(format!("Unsupported GGUF version: {}", version));
    }
    let tensor_count = read_u64(&mut cur)?;
    let kv_count = read_u64(&mut cur)?;
    if kv_count > MAX_KV_ENTRIES {
        return Err(format!("GGUF KV count too high: {}", kv_count));
    }

    let mut kv: HashMap<String, GgufValue> = HashMap::new();
    for _ in 0..kv_count {
        let Ok(key) = read_gguf_string(&mut cur) else {
            break;
        };
        let Ok(val_type) = read_u32(&mut cur) else {
            break;
        };
        // 巨大 tokenizer.ggml.tokens 文字列配列は先頭スライスを越えることが多いので安全にスキップ・終了
        let is_wanted = key.starts_with("general.")
            || key.ends_with(".block_count")
            || key.ends_with(".context_length")
            || key.ends_with(".embedding_length")
            || key.ends_with(".attention.head_count")
            || key.ends_with(".attention.head_count_kv")
            || key.ends_with(".attention.key_length")
            || key.ends_with(".attention.value_length")
            || key.ends_with(".attention.recurrent_layers")
            || key.ends_with(".full_attention_interval")
            || key.ends_with(".nextn_predict_layers")
            || key == "tokenizer.chat_template";

        if is_wanted {
            match read_gguf_value(&mut cur, val_type) {
                Ok(v) => {
                    kv.insert(key, v);
                }
                Err(_) => break,
            }
        } else if skip_gguf_value(&mut cur, val_type, 0).is_err() {
            // スライス範囲外（通常 tokenizer.ggml.tokens 到達時）なら既に主要モデル KV は取得済みなので終了
            break;
        }
    }

    let get_str = |k: &str| -> Option<String> {
        match kv.get(k) {
            Some(GgufValue::Str(s)) => Some(s.clone()),
            _ => None,
        }
    };
    let get_u32 = |k: &str| -> Option<u32> {
        match kv.get(k) {
            Some(GgufValue::Uint(v)) => u32::try_from(*v).ok(),
            Some(GgufValue::Int(v)) if *v >= 0 => u32::try_from(*v).ok(),
            _ => None,
        }
    };

    let architecture = get_str("general.architecture").unwrap_or_else(|| "llama".to_string());
    let name = get_str("general.name").unwrap_or_else(|| "Unknown GGUF Model".to_string());
    let file_type_label = get_u32("general.file_type")
        .map(file_type_to_label)
        .unwrap_or_else(|| "UNKNOWN".to_string());

    let block_count = get_u32(&format!("{}.block_count", architecture)).unwrap_or(32);
    let nextn_layers = get_u32(&format!("{}.nextn_predict_layers", architecture)).unwrap_or(0);
    let active_blocks = block_count.saturating_sub(nextn_layers).max(1);
    let kv_layer_count = if let Some(GgufValue::BoolArray(flags)) =
        kv.get(&format!("{}.attention.recurrent_layers", architecture))
    {
        let active_slice = &flags[..flags.len().min(active_blocks as usize)];
        let non_recurrent = active_slice.iter().filter(|&&is_rec| !is_rec).count() as u32;
        non_recurrent.max(1)
    } else if let Some(interval) = get_u32(&format!("{}.full_attention_interval", architecture)) {
        if interval > 1 {
            (active_blocks / interval).max(1)
        } else {
            active_blocks
        }
    } else {
        active_blocks
    };
    let context_length = get_u32(&format!("{}.context_length", architecture)).unwrap_or(8192);
    let embedding_length =
        get_u32(&format!("{}.embedding_length", architecture)).unwrap_or(4096);
    let head_count = get_u32(&format!("{}.attention.head_count", architecture)).unwrap_or(32);
    let head_count_kv =
        get_u32(&format!("{}.attention.head_count_kv", architecture)).unwrap_or(head_count.max(1));
    let default_head_dim = embedding_length.checked_div(head_count).unwrap_or(128);
    let key_length = get_u32(&format!("{}.attention.key_length", architecture))
        .unwrap_or(default_head_dim.max(64));
    let value_length = get_u32(&format!("{}.attention.value_length", architecture))
        .unwrap_or(key_length);
    let has_chat_template = kv.contains_key("tokenizer.chat_template");

    Ok(GgufMetadata {
        version,
        tensor_count,
        architecture,
        name,
        file_type_label,
        block_count,
        kv_layer_count,
        context_length,
        embedding_length,
        head_count,
        head_count_kv,
        key_length,
        value_length,
        has_chat_template,
        file_size_bytes: total_file_size,
    })
}

/// ローカル GGUF ファイルの先頭 512 KB のみ読み取ってメタデータを抽出する
pub fn inspect_local_gguf(path: &Path) -> Result<GgufMetadata, String> {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return Err("[SECURITY_BLOCKED] Invalid local GGUF path.".to_string());
    }
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
        return Err("[SECURITY_BLOCKED] UNC paths are prohibited for GGUF inspection.".to_string());
    }
    if !trimmed.to_ascii_lowercase().ends_with(".gguf") {
        return Err("[SECURITY_BLOCKED] Only .gguf files can be inspected.".to_string());
    }
    if crate::tools::is_symlink_or_junction(path) {
        return Err(format!(
            "[SECURITY_BLOCKED] Symlink or junction GGUF target is prohibited: {}",
            path.display()
        ));
    }
    let meta = std::fs::metadata(path)
        .map_err(|e| format!("Failed to stat GGUF file '{}': {}", path.display(), e))?;
    let total_size = meta.len();
    let mut f = File::open(path)
        .map_err(|e| format!("Failed to open GGUF file '{}': {}", path.display(), e))?;
    let to_read = (total_size as usize).min(MAX_HEADER_INSPECT_BYTES);
    let mut buf = vec![0u8; to_read];
    f.read_exact(&mut buf)
        .map_err(|e| format!("Failed to read GGUF header: {}", e))?;
    parse_gguf_header_bytes(&buf, total_size)
}

/// リモート URL（Hugging Face 等）の先頭 256 KB のみを HTTP Range で先読みし、本体をダウンロードせずに VRAM 見積りを行う
pub async fn inspect_remote_gguf(
    client: &reqwest::Client,
    url: &str,
) -> Result<GgufMetadata, String> {
    crate::hub::validate_hub_download_url(url)?;
    let resp = client
        .get(url)
        .header(reqwest::header::RANGE, "bytes=0-262143")
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("Failed to fetch remote GGUF header: {}", e))?;

    if !resp.status().is_success() && resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        return Err(format!(
            "Remote GGUF header request failed with HTTP {}",
            resp.status()
        ));
    }

    // Content-Range: bytes 0-262143/7516192768 から全体サイズを正確に取得
    let total_size = resp
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.rsplit('/').next())
        .and_then(|n| n.trim().parse::<u64>().ok())
        .or_else(|| {
            resp.headers()
                .get(reqwest::header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|n| n.trim().parse::<u64>().ok())
        })
        .unwrap_or(0);

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed to read remote GGUF bytes: {}", e))?;
    let effective_size = total_size.max(bytes.len() as u64);
    parse_gguf_header_bytes(&bytes, effective_size)
}

fn kv_bytes_per_element(kv_cache_type: &str) -> f64 {
    match kv_cache_type.trim().to_ascii_lowercase().as_str() {
        "q4_0" => 18.0 / 32.0, // GGML block_q4_0 = 18 B / 32 elems = 0.5625
        "q4_1" => 20.0 / 32.0, // 0.625
        "q5_0" => 22.0 / 32.0, // 0.6875
        "q5_1" => 24.0 / 32.0, // 0.75
        "q8_0" => 34.0 / 32.0, // GGML block_q8_0 = 34 B / 32 elems = 1.0625
        "f16" | "bf16" => 2.0,
        "f32" => 4.0,
        _ => 34.0 / 32.0,
    }
}

fn estimate_runtime_overhead_gb(weights_gb: f64, ctx: u32, is_hybrid: bool) -> f64 {
    // ベース CUDA コンテキスト + 計算グラフ（長文 128K〜256K では Flash-Attn 計算バッファが増加）
    let base = (0.55 + weights_gb * 0.05).clamp(0.55, 1.25);
    let ssm_state_gb = if is_hybrid { 0.06 } else { 0.0 };
    let long_ctx_compute_gb = if ctx > 32768 {
        ((ctx - 32768) as f64 / 229_376.0) * 0.95
    } else {
        0.0
    };
    base + ssm_state_gb + long_ctx_compute_gb
}

/// 抽出済み GGUF メタデータから正確な重み + KV キャッシュ + ランタイム VRAM と適合判定を算出する
pub fn estimate_vram_fit(
    metadata: GgufMetadata,
    requested_ctx: u32,
    kv_cache_type: &str,
    available_vram_gb: f64,
) -> VramFitReport {
    let ctx = requested_ctx.clamp(512, metadata.context_length.max(512));
    let kv_norm = if kv_cache_type.trim().is_empty() {
        "q8_0"
    } else {
        kv_cache_type.trim()
    };
    let bpe = kv_bytes_per_element(kv_norm);

    let gib = 1024.0 * 1024.0 * 1024.0;
    let weights_gb = (metadata.file_size_bytes as f64) / gib;
    let effective_kv_layers = if metadata.kv_layer_count > 0 {
        metadata.kv_layer_count
    } else {
        metadata.block_count.max(1)
    };
    let is_hybrid = effective_kv_layers < metadata.block_count;

    // KV Cache = kv_layers * ctx * head_count_kv * (key_length + value_length) * bytes_per_elem
    let kv_bytes = (effective_kv_layers as f64)
        * (ctx as f64)
        * (metadata.head_count_kv as f64)
        * ((metadata.key_length + metadata.value_length) as f64)
        * bpe;
    let kv_cache_gb = kv_bytes / gib;

    let runtime_overhead_gb = estimate_runtime_overhead_gb(weights_gb, ctx, is_hybrid);
    let total_vram_gb = weights_gb + kv_cache_gb + runtime_overhead_gb;
    let avail = available_vram_gb.max(1.0);

    let fit_status = if total_vram_gb <= avail * 0.85 {
        "fits_comfortably"
    } else if total_vram_gb <= avail * 0.97 {
        "tight_fit"
    } else {
        "overflow"
    }
    .to_string();

    // 収まる最大の推奨コンテキスト長（最大 256K）と KV 量子化を自動算出
    let (recommended_ctx, recommended_kv_type) = {
        let mut best_ctx = 4096u32;
        let mut best_kv = "q8_0".to_string();
        'outer: for kv_cand in ["q8_0", "q4_0"] {
            let bpe_c = kv_bytes_per_element(kv_cand);
            for &ctx_cand in &[262_144u32, 131_072, 65_536, 32_768, 16_384, 8_192, 4_096, 2_048] {
                if ctx_cand > metadata.context_length.max(2048) {
                    continue;
                }
                let kv_c = (effective_kv_layers as f64)
                    * (ctx_cand as f64)
                    * (metadata.head_count_kv as f64)
                    * ((metadata.key_length + metadata.value_length) as f64)
                    * bpe_c
                    / gib;
                let overhead_c = estimate_runtime_overhead_gb(weights_gb, ctx_cand, is_hybrid);
                if weights_gb + kv_c + overhead_c <= avail * 0.92 {
                    best_ctx = ctx_cand;
                    best_kv = kv_cand.to_string();
                    break 'outer;
                }
            }
        }
        (best_ctx, best_kv)
    };

    let suggested_args = format!(
        "llama-server -m \"{}\" -c {} -ngl 99 -fa on -ctk {} -ctv {} --jinja -np 1 --port 1235",
        metadata.name.replace('"', ""),
        recommended_ctx,
        recommended_kv_type,
        recommended_kv_type
    );

    VramFitReport {
        metadata,
        requested_ctx: ctx,
        kv_cache_type: kv_norm.to_string(),
        weights_gb: (weights_gb * 100.0).round() / 100.0,
        kv_cache_gb: (kv_cache_gb * 100.0).round() / 100.0,
        runtime_overhead_gb: (runtime_overhead_gb * 100.0).round() / 100.0,
        total_vram_gb: (total_vram_gb * 100.0).round() / 100.0,
        available_vram_gb: (avail * 100.0).round() / 100.0,
        fit_status,
        recommended_ctx,
        recommended_kv_type,
        suggested_args,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_str(out: &mut Vec<u8>, s: &str) {
        out.extend_from_slice(&(s.len() as u64).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_synthetic_gguf_bytes(
        arch: &str,
        name: &str,
        layers: u32,
        ctx: u32,
        embd: u32,
        heads: u32,
        kv_heads: u32,
        file_type: u32,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"GGUF");
        out.extend_from_slice(&3u32.to_le_bytes()); // v3
        out.extend_from_slice(&200u64.to_le_bytes()); // tensors
        out.extend_from_slice(&9u64.to_le_bytes()); // 9 KV entries

        // 1. general.architecture (string=8)
        push_str(&mut out, "general.architecture");
        out.extend_from_slice(&8u32.to_le_bytes());
        push_str(&mut out, arch);
        // 2. general.name
        push_str(&mut out, "general.name");
        out.extend_from_slice(&8u32.to_le_bytes());
        push_str(&mut out, name);
        // 3. general.file_type (u32=4)
        push_str(&mut out, "general.file_type");
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&file_type.to_le_bytes());
        // 4. block_count
        push_str(&mut out, &format!("{}.block_count", arch));
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&layers.to_le_bytes());
        // 5. context_length
        push_str(&mut out, &format!("{}.context_length", arch));
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&ctx.to_le_bytes());
        // 6. embedding_length
        push_str(&mut out, &format!("{}.embedding_length", arch));
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&embd.to_le_bytes());
        // 7. head_count
        push_str(&mut out, &format!("{}.attention.head_count", arch));
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&heads.to_le_bytes());
        // 8. head_count_kv
        push_str(&mut out, &format!("{}.attention.head_count_kv", arch));
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&kv_heads.to_le_bytes());
        // 9. tokenizer.chat_template
        push_str(&mut out, "tokenizer.chat_template");
        out.extend_from_slice(&8u32.to_le_bytes());
        push_str(&mut out, "{% for m in messages %}{{ m.content }}{% endfor %}");
        out
    }

    #[test]
    fn parses_synthetic_gguf_v3_and_estimates_vram_fit_accurately() {
        let bytes = build_synthetic_gguf_bytes(
            "qwen3",
            "Noahs-Ark-9B-Q6_K",
            32,
            32768,
            4096,
            32,
            8,
            18, // Q6_K
        );
        let size_7gb = 7u64 * 1024 * 1024 * 1024;
        let meta = parse_gguf_header_bytes(&bytes, size_7gb).unwrap();
        assert_eq!(meta.version, 3);
        assert_eq!(meta.architecture, "qwen3");
        assert_eq!(meta.name, "Noahs-Ark-9B-Q6_K");
        assert_eq!(meta.file_type_label, "Q6_K");
        assert_eq!(meta.block_count, 32);
        assert_eq!(meta.head_count_kv, 8);
        assert_eq!(meta.key_length, 128);
        assert!(meta.has_chat_template);

        // 12 GB GPU (RTX 4070 Ti) @ 32K Q8_0 → fits comfortably
        let report_12g = estimate_vram_fit(meta.clone(), 32768, "q8_0", 12.0);
        assert_eq!(report_12g.fit_status, "fits_comfortably");
        assert!(report_12g.total_vram_gb > 7.5 && report_12g.total_vram_gb < 11.0);
        assert_eq!(report_12g.recommended_ctx, 32768);

        // 8 GB GPU @ 32K FP16 → overflow, recommends tighter context/Q4_0
        let report_8g = estimate_vram_fit(meta, 32768, "f16", 8.0);
        assert_eq!(report_8g.fit_status, "overflow");
        assert!(report_8g.total_vram_gb > 8.0);
    }

    #[test]
    fn rejects_invalid_magic_and_truncated_headers() {
        assert!(parse_gguf_header_bytes(b"NOPE123456789012345678901234", 100).is_err());
        assert!(parse_gguf_header_bytes(b"GGUF", 4).is_err());
    }

    #[test]
    fn computes_exact_hybrid_qwen35_256k_kv_cache_and_recommendations() {
        // Noah's Ark 9B (qwen35) と同一のハイブリッド構造: 33 block (MTP 1) + full_attention_interval=4 → KV 8 層
        let mut out = Vec::new();
        out.extend_from_slice(b"GGUF");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&379u64.to_le_bytes());
        out.extend_from_slice(&13u64.to_le_bytes());

        let push_str_kv = |buf: &mut Vec<u8>, k: &str, v: &str| {
            push_str(buf, k);
            buf.extend_from_slice(&8u32.to_le_bytes());
            push_str(buf, v);
        };
        let push_u32_kv = |buf: &mut Vec<u8>, k: &str, v: u32| {
            push_str(buf, k);
            buf.extend_from_slice(&4u32.to_le_bytes());
            buf.extend_from_slice(&v.to_le_bytes());
        };

        push_str_kv(&mut out, "general.architecture", "qwen35");
        push_str_kv(&mut out, "general.name", "Noah's Ark 9B");
        push_u32_kv(&mut out, "general.file_type", 30); // IQ4_XS
        push_u32_kv(&mut out, "qwen35.block_count", 33);
        push_u32_kv(&mut out, "qwen35.nextn_predict_layers", 1);
        push_u32_kv(&mut out, "qwen35.full_attention_interval", 4);
        push_u32_kv(&mut out, "qwen35.context_length", 262_144);
        push_u32_kv(&mut out, "qwen35.embedding_length", 4096);
        push_u32_kv(&mut out, "qwen35.attention.head_count", 16);
        push_u32_kv(&mut out, "qwen35.attention.head_count_kv", 4);
        push_u32_kv(&mut out, "qwen35.attention.key_length", 256);
        push_u32_kv(&mut out, "qwen35.attention.value_length", 256);
        // recurrent_layers: [1,1,1,0]*8 + [0] (MTP)
        push_str(&mut out, "qwen35.attention.recurrent_layers");
        out.extend_from_slice(&9u32.to_le_bytes()); // array
        out.extend_from_slice(&7u32.to_le_bytes()); // bool
        out.extend_from_slice(&33u64.to_le_bytes());
        for i in 0..32 {
            out.push(if i % 4 == 3 { 0u8 } else { 1u8 });
        }
        out.push(0u8); // MTP layer

        let iq4_size = 5_259_349_152u64;
        let meta = parse_gguf_header_bytes(&out, iq4_size).unwrap();
        assert_eq!(meta.file_type_label, "IQ4_XS");
        assert_eq!(meta.block_count, 33);
        assert_eq!(meta.kv_layer_count, 8);
        assert_eq!(meta.context_length, 262_144);

        // 128K Q8_0 KV = 8 * 131072 * 4 * 512 * (34/32) = 2176 MiB = 2.125 GiB → rounded 2.13 GB
        let rep_128k = estimate_vram_fit(meta.clone(), 131_072, "q8_0", 11.0);
        assert!((rep_128k.kv_cache_gb - 2.13).abs() <= 0.02);

        // 256K Q4_0 KV = 2304 MiB = 2.25 GiB → IQ4_XS on 11 GB fits comfortably!
        let rep_256k_q4 = estimate_vram_fit(meta.clone(), 262_144, "q4_0", 11.0);
        assert!((rep_256k_q4.kv_cache_gb - 2.25).abs() <= 0.02);
        assert_eq!(rep_256k_q4.fit_status, "fits_comfortably");

        // 16 GB GPU なら 256K Q8_0 を自動推奨できる
        let rep_16g = estimate_vram_fit(meta, 262_144, "q8_0", 16.0);
        assert_eq!(rep_16g.recommended_ctx, 262_144);
        assert_eq!(rep_16g.recommended_kv_type, "q8_0");
    }
}
