//! noahs-ark-fit — GGUF ヘッダー事前 VRAM / KV キャッシュ診断 & ローカル推論ベンチマーク CLI
//!
//! 使い方:
//!   noahs-ark-fit inspect <file.gguf | https://huggingface.co/.../model.gguf> [--ctx 16384] [--kv q8_0] [--vram-gb 12]
//!   noahs-ark-fit scan <models-dir> [--ctx 16384] [--kv q8_0] [--vram-gb 12]
//!   noahs-ark-fit bench --url http://127.0.0.1:1235 --model noahs-ark-9b

use futures::StreamExt;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug, Clone, Serialize)]
pub struct FitSummary {
    pub name: String,
    pub architecture: String,
    pub quant: String,
    pub layers: u32,
    pub kv_layers: u32,
    pub context_length: u32,
    pub kv_heads: u32,
    pub weights_gb: f64,
    pub kv_cache_gb: f64,
    pub total_vram_gb: f64,
    pub available_vram_gb: f64,
    pub verdict: String,
    pub suggested_cmd: String,
}

fn read_u32(c: &mut Cursor<&[u8]>) -> Result<u32, String> {
    let mut b = [0u8; 4];
    c.read_exact(&mut b).map_err(|_| "EOF u32".to_string())?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64(c: &mut Cursor<&[u8]>) -> Result<u64, String> {
    let mut b = [0u8; 8];
    c.read_exact(&mut b).map_err(|_| "EOF u64".to_string())?;
    Ok(u64::from_le_bytes(b))
}

fn read_str(c: &mut Cursor<&[u8]>) -> Result<String, String> {
    let len = read_u64(c)?;
    if len > 128 * 1024 {
        return Err("GGUF string too large".to_string());
    }
    let mut buf = vec![0u8; len as usize];
    c.read_exact(&mut buf).map_err(|_| "EOF str".to_string())?;
    Ok(String::from_utf8_lossy(&buf).to_string())
}

fn skip_val(c: &mut Cursor<&[u8]>, t: u32) -> Result<(), String> {
    match t {
        0 | 1 | 7 => {
            let next = c.position().saturating_add(1);
            if next > c.get_ref().len() as u64 {
                return Err("Header slice boundary".to_string());
            }
            c.set_position(next);
        }
        2 | 3 => {
            let next = c.position().saturating_add(2);
            if next > c.get_ref().len() as u64 {
                return Err("Header slice boundary".to_string());
            }
            c.set_position(next);
        }
        4..=6 => {
            let next = c.position().saturating_add(4);
            if next > c.get_ref().len() as u64 {
                return Err("Header slice boundary".to_string());
            }
            c.set_position(next);
        }
        10..=12 => {
            let next = c.position().saturating_add(8);
            if next > c.get_ref().len() as u64 {
                return Err("Header slice boundary".to_string());
            }
            c.set_position(next);
        }
        8 => {
            let len = read_u64(c)?;
            let next = c.position().saturating_add(len);
            if next > c.get_ref().len() as u64 {
                return Err("Header slice boundary".to_string());
            }
            c.set_position(next);
        }
        9 => {
            let et = read_u32(c)?;
            let cnt = read_u64(c)?;
            if et == 8 {
                // general.tags 等の小規模文字列配列を安全にスキップ（巨大 vocab 配列は境界で停止）
                if cnt > 4096 {
                    return Err("Large string array boundary".to_string());
                }
                for _ in 0..cnt {
                    skip_val(c, 8)?;
                }
                return Ok(());
            }
            let sz: u64 = match et {
                0 | 1 | 7 => 1,
                2 | 3 => 2,
                4..=6 => 4,
                10..=12 => 8,
                _ => return Err("Non-scalar array boundary".to_string()),
            };
            let next = c.position().saturating_add(cnt.saturating_mul(sz));
            if next > c.get_ref().len() as u64 {
                return Err("Header slice boundary".to_string());
            }
            c.set_position(next);
        }
        _ => return Err("Unknown GGUF type".to_string()),
    }
    Ok(())
}

pub fn parse_and_fit(
    bytes: &[u8],
    file_size_bytes: u64,
    ctx: u32,
    kv_type: &str,
    vram_gb: f64,
) -> Result<FitSummary, String> {
    if bytes.len() < 24 || &bytes[0..4] != b"GGUF" {
        return Err("Not a valid GGUF binary".to_string());
    }
    let mut cur = Cursor::new(bytes);
    cur.set_position(4);
    let ver = read_u32(&mut cur)?;
    if !(2..=3).contains(&ver) {
        return Err(format!("Unsupported GGUF version {}", ver));
    }
    let _tensors = read_u64(&mut cur)?;
    let kv_count = read_u64(&mut cur)?.min(4096);

    let mut strings: HashMap<String, String> = HashMap::new();
    let mut uints: HashMap<String, u32> = HashMap::new();
    let mut recurrent_flags: Option<Vec<bool>> = None;

    for _ in 0..kv_count {
        let Ok(key) = read_str(&mut cur) else { break };
        let Ok(vt) = read_u32(&mut cur) else { break };
        if vt == 8
            && (key == "general.architecture" || key == "general.name")
        {
            if let Ok(s) = read_str(&mut cur) {
                strings.insert(key, s);
            } else {
                break;
            }
        } else if vt == 4
            && (key == "general.file_type"
                || key.ends_with(".block_count")
                || key.ends_with(".context_length")
                || key.ends_with(".embedding_length")
                || key.ends_with(".attention.head_count")
                || key.ends_with(".attention.head_count_kv")
                || key.ends_with(".attention.key_length")
                || key.ends_with(".attention.value_length")
                || key.ends_with(".full_attention_interval")
                || key.ends_with(".nextn_predict_layers"))
        {
            if let Ok(v) = read_u32(&mut cur) {
                uints.insert(key, v);
            } else {
                break;
            }
        } else if vt == 9 && key.ends_with(".attention.recurrent_layers") {
            let Ok(et) = read_u32(&mut cur) else { break };
            let Ok(cnt) = read_u64(&mut cur) else { break };
            if et == 7 && cnt <= 512 {
                let mut flags = Vec::with_capacity(cnt as usize);
                let mut ok = true;
                for _ in 0..cnt {
                    let mut b = [0u8; 1];
                    if cur.read_exact(&mut b).is_err() {
                        ok = false;
                        break;
                    }
                    flags.push(b[0] != 0);
                }
                if ok {
                    recurrent_flags = Some(flags);
                } else {
                    break;
                }
            } else {
                break;
            }
        } else if skip_val(&mut cur, vt).is_err() {
            break;
        }
    }

    let arch = strings
        .get("general.architecture")
        .cloned()
        .unwrap_or_else(|| "llama".to_string());
    let name = strings
        .get("general.name")
        .cloned()
        .unwrap_or_else(|| "GGUF Model".to_string());
    let layers = uints.get(&format!("{}.block_count", arch)).copied().unwrap_or(32);
    let nextn = uints.get(&format!("{}.nextn_predict_layers", arch)).copied().unwrap_or(0);
    let active_layers = layers.saturating_sub(nextn).max(1);
    let kv_layers = if let Some(flags) = recurrent_flags.as_ref() {
        let slice = &flags[..flags.len().min(active_layers as usize)];
        (slice.iter().filter(|&&r| !r).count() as u32).max(1)
    } else if let Some(interval) = uints.get(&format!("{}.full_attention_interval", arch)).copied() {
        if interval > 1 {
            (active_layers / interval).max(1)
        } else {
            active_layers
        }
    } else {
        active_layers
    };
    let context_length = uints
        .get(&format!("{}.context_length", arch))
        .copied()
        .unwrap_or(8192);
    let embd = uints.get(&format!("{}.embedding_length", arch)).copied().unwrap_or(4096);
    let heads = uints.get(&format!("{}.attention.head_count", arch)).copied().unwrap_or(32);
    let kv_heads = uints
        .get(&format!("{}.attention.head_count_kv", arch))
        .copied()
        .unwrap_or(heads.max(1));
    let klen = uints
        .get(&format!("{}.attention.key_length", arch))
        .copied()
        .unwrap_or((embd / heads.max(1)).max(64));
    let vlen = uints
        .get(&format!("{}.attention.value_length", arch))
        .copied()
        .unwrap_or(klen);
    let quant = match uints.get("general.file_type").copied() {
        Some(1) => "F16",
        Some(7) => "Q8_0",
        Some(15) => "Q4_K_M",
        Some(17) => "Q5_K_M",
        Some(18) => "Q6_K",
        Some(26 | 30) => "IQ4_XS",
        Some(31) => "IQ4_NL",
        Some(29 | 32) => "BF16",
        _ => "GGUF",
    }
    .to_string();

    let bpe = match kv_type.to_ascii_lowercase().as_str() {
        "q4_0" => 18.0 / 32.0,
        "q4_1" => 20.0 / 32.0,
        "q5_0" => 22.0 / 32.0,
        "q8_0" => 34.0 / 32.0,
        "f16" | "bf16" => 2.0,
        _ => 34.0 / 32.0,
    };
    let gib = 1024.0 * 1024.0 * 1024.0;
    let weights_gb = file_size_bytes as f64 / gib;
    let kv_cache_gb =
        (kv_layers as f64 * ctx as f64 * kv_heads as f64 * (klen + vlen) as f64 * bpe) / gib;
    let is_hybrid = kv_layers < layers;
    let long_ctx_compute = if ctx > 32768 {
        ((ctx - 32768) as f64 / 229_376.0) * 0.95
    } else {
        0.0
    };
    let overhead = (0.55 + weights_gb * 0.05).clamp(0.55, 1.25)
        + if is_hybrid { 0.06 } else { 0.0 }
        + long_ctx_compute;
    let total = weights_gb + kv_cache_gb + overhead;
    let verdict = if total <= vram_gb * 0.85 {
        "FITS_COMFORTABLY"
    } else if total <= vram_gb * 0.97 {
        "TIGHT_FIT"
    } else {
        "OVERFLOW"
    }
    .to_string();

    Ok(FitSummary {
        name: name.clone(),
        architecture: arch,
        quant,
        layers,
        kv_layers,
        context_length,
        kv_heads,
        weights_gb: (weights_gb * 100.0).round() / 100.0,
        kv_cache_gb: (kv_cache_gb * 100.0).round() / 100.0,
        total_vram_gb: (total * 100.0).round() / 100.0,
        available_vram_gb: vram_gb,
        verdict,
        suggested_cmd: format!(
            "llama-server -m \"{}\" -c {} -ngl 99 -fa on -ctk {} -ctv {} --jinja -np 1 --port 1235",
            name.replace('"', ""),
            ctx,
            kv_type,
            kv_type
        ),
    })
}

fn detect_nvidia_vram_gb() -> Option<f64> {
    let out = std::process::Command::new("nvidia-smi")
        .args(["--query-gpu=memory.total", "--format=csv,noheader,nounits"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    let mb: f64 = s.lines().next()?.trim().parse().ok()?;
    Some((mb / 1024.0 * 10.0).round() / 10.0)
}

pub async fn run_bench(url: &str, model: &str) -> Result<(u128, usize, f64), String> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .build()
        .map_err(|e| e.to_string())?;
    let endpoint = format!("{}/v1/chat/completions", url.trim_end_matches('/'));
    let started = Instant::now();
    let resp = client
        .post(&endpoint)
        .json(&json!({
            "model": model,
            "stream": true,
            "max_tokens": 64,
            "temperature": 0.0,
            "messages": [{"role": "user", "content": "Count from 1 to 20 separated by spaces."}]
        }))
        .send()
        .await
        .map_err(|e| format!("Bench request failed: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("Bench HTTP {}", resp.status()));
    }
    let mut stream = resp.bytes_stream();
    let mut ttft_ms: Option<u128> = None;
    let mut chunks = 0usize;
    while let Some(Ok(bytes)) = stream.next().await {
        let s = String::from_utf8_lossy(&bytes);
        for line in s.lines() {
            if let Some(data) = line.strip_prefix("data: ") {
                if data.trim() == "[DONE]" {
                    continue;
                }
                if let Ok(v) = serde_json::from_str::<Value>(data) {
                    if v.pointer("/choices/0/delta/content")
                        .and_then(|c| c.as_str())
                        .map(|c| !c.is_empty())
                        .unwrap_or(false)
                    {
                        if ttft_ms.is_none() {
                            ttft_ms = Some(started.elapsed().as_millis());
                        }
                        chunks += 1;
                    }
                }
            }
        }
    }
    let total_secs = started.elapsed().as_secs_f64().max(0.001);
    Ok((ttft_ms.unwrap_or(0), chunks, chunks as f64 / total_secs))
}

const ALLOWED_REMOTE_HOSTS: &[&str] = &[
    "huggingface.co",
    "hf.co",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

pub fn validate_remote_gguf_url(raw: &str) -> Result<reqwest::Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return Err("[SECURITY_BLOCKED] Remote GGUF URL is empty or invalid.".to_string());
    }
    let parsed = reqwest::Url::parse(trimmed).map_err(|e| format!("Invalid URL: {}", e))?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "URL missing host".to_string())?
        .to_ascii_lowercase();

    #[cfg(test)]
    if parsed.scheme() == "http" && matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1") {
        return Ok(parsed);
    }

    if parsed.scheme() != "https" {
        return Err("[SECURITY_BLOCKED] Only HTTPS URLs are permitted for remote GGUF inspection.".to_string());
    }
    let allowed = ALLOWED_REMOTE_HOSTS
        .iter()
        .any(|h| host == *h || host.ends_with(&format!(".{}", h)))
        || host.ends_with(".hf.co")
        || host.ends_with(".huggingface.co")
        || host.ends_with(".githubusercontent.com");
    if !allowed {
        return Err(format!(
            "[SECURITY_BLOCKED] Host '{}' is not in the GGUF inspection allowlist (huggingface.co / github.com).",
            host
        ));
    }
    Ok(parsed)
}

pub fn build_safe_fit_http_client() -> reqwest::Client {
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error(std::io::Error::other(
                "[SECURITY_BLOCKED] Too many redirects.",
            ));
        }
        match validate_remote_gguf_url(attempt.url().as_str()) {
            Ok(_) => attempt.follow(),
            Err(reason) => attempt.error(std::io::Error::other(reason)),
        }
    });
    let mut builder = reqwest::Client::builder()
        .redirect(policy)
        .no_proxy()
        .connect_timeout(std::time::Duration::from_secs(15));
    let env_http = std::env::var("HTTP_PROXY")
        .or_else(|_| std::env::var("http_proxy"))
        .ok()
        .filter(|s| !s.trim().is_empty());
    let env_https = std::env::var("HTTPS_PROXY")
        .or_else(|_| std::env::var("https_proxy"))
        .ok()
        .filter(|s| !s.trim().is_empty());
    if env_http.is_some() || env_https.is_some() {
        builder = builder.proxy(reqwest::Proxy::custom(move |url| {
            let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
            if matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1" | "[::1]") {
                return None;
            }
            match url.scheme() {
                "https" => env_https.clone().or_else(|| env_http.clone()),
                "http" => env_http.clone(),
                _ => None,
            }
        }));
    }
    builder
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

fn collect_ggufs(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                collect_ggufs(&p, out);
            } else if p
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("gguf"))
                .unwrap_or(false)
            {
                out.push(p);
            }
        }
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        println!(
            "noahs-ark-fit v{}\nCommands:\n  inspect <path-or-url> [--ctx 16384] [--kv q8_0] [--vram-gb 12]\n  scan <models-dir> [--ctx 16384] [--kv q8_0] [--vram-gb 12]\n  bench --url http://127.0.0.1:1235 --model noahs-ark-9b",
            env!("CARGO_PKG_VERSION")
        );
        return;
    }

    let mut ctx = 16384u32;
    let mut kv = "q8_0".to_string();
    let mut vram_opt: Option<f64> = None;
    let mut url = "http://127.0.0.1:1235".to_string();
    let mut model = "noahs-ark-9b".to_string();

    for i in 0..args.len() {
        match args[i].as_str() {
            "--ctx" if i + 1 < args.len() => ctx = args[i + 1].parse().unwrap_or(ctx),
            "--kv" if i + 1 < args.len() => kv = args[i + 1].clone(),
            "--vram-gb" if i + 1 < args.len() => vram_opt = args[i + 1].parse().ok(),
            "--url" if i + 1 < args.len() => url = args[i + 1].clone(),
            "--model" if i + 1 < args.len() => model = args[i + 1].clone(),
            _ => {}
        }
    }
    let vram_gb = vram_opt.or_else(detect_nvidia_vram_gb).unwrap_or(12.0);

    match args[0].as_str() {
        "inspect" => {
            let Some(target) = args.get(1) else {
                eprintln!("Usage: noahs-ark-fit inspect <path-or-url>");
                std::process::exit(1);
            };
            let res = if target.starts_with("http://") || target.starts_with("https://") {
                match validate_remote_gguf_url(target) {
                    Err(e) => Err(e),
                    Ok(_) => {
                        let client = build_safe_fit_http_client();
                        match client
                            .get(target)
                            .header("Range", "bytes=0-262143")
                            .timeout(std::time::Duration::from_secs(20))
                            .send()
                            .await
                        {
                            Ok(resp) if resp.status().is_success() || resp.status() == reqwest::StatusCode::PARTIAL_CONTENT => {
                                let total = resp
                                    .headers()
                                    .get("content-range")
                                    .and_then(|v| v.to_str().ok())
                                    .and_then(|s| s.rsplit('/').next())
                                    .and_then(|n| n.parse::<u64>().ok())
                                    .unwrap_or(0);
                                let bytes = resp.bytes().await.unwrap_or_default();
                                let capped = &bytes[..bytes.len().min(512 * 1024)];
                                parse_and_fit(capped, total.max(capped.len() as u64), ctx, &kv, vram_gb)
                            }
                            Ok(resp) => Err(format!("Remote GGUF HTTP {}", resp.status())),
                            Err(e) => Err(e.to_string()),
                        }
                    }
                }
            } else {
                let p = Path::new(target);
                let sz = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
                let mut f = File::open(p).expect("open gguf");
                let mut buf = vec![0u8; (sz as usize).min(512 * 1024)];
                f.read_exact(&mut buf).expect("read gguf header");
                parse_and_fit(&buf, sz, ctx, &kv, vram_gb)
            };
            match res {
                Ok(summary) => println!("{}", serde_json::to_string_pretty(&summary).unwrap()),
                Err(err) => {
                    eprintln!("Error: {}", err);
                    std::process::exit(1);
                }
            }
        }
        "scan" => {
            let Some(dir) = args.get(1) else {
                eprintln!("Usage: noahs-ark-fit scan <models-dir>");
                std::process::exit(1);
            };
            let mut files = Vec::new();
            collect_ggufs(Path::new(dir), &mut files);
            for path in files {
                if let (Ok(meta), Ok(mut f)) = (std::fs::metadata(&path), File::open(&path)) {
                    let mut buf = vec![0u8; (meta.len() as usize).min(512 * 1024)];
                    if f.read_exact(&mut buf).is_ok() {
                        if let Ok(fit) = parse_and_fit(&buf, meta.len(), ctx, &kv, vram_gb) {
                            println!(
                                "{:<16} {:>5.2}GB/{:.1}GB  {:<8} {}",
                                fit.verdict,
                                fit.total_vram_gb,
                                fit.available_vram_gb,
                                fit.quant,
                                path.display()
                            );
                        }
                    }
                }
            }
        }
        "bench" => match run_bench(&url, &model).await {
            Ok((ttft, chunks, tps)) => {
                println!(
                    "TTFT: {} ms | Chunks: {} | Throughput: {:.1} chunks/s",
                    ttft, chunks, tps
                );
            }
            Err(err) => {
                eprintln!("Benchmark failed: {}", err);
                std::process::exit(1);
            }
        },
        other => {
            eprintln!("Unknown subcommand: {}", other);
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn fits_synthetic_gguf_header_on_12gb_vs_8gb_gpu() {
        let mut raw = Vec::new();
        raw.extend_from_slice(b"GGUF");
        raw.extend_from_slice(&3u32.to_le_bytes());
        raw.extend_from_slice(&100u64.to_le_bytes());
        raw.extend_from_slice(&4u64.to_le_bytes());
        for (k, v) in [("general.architecture", "qwen3"), ("general.name", "Ark-9B")] {
            raw.extend_from_slice(&(k.len() as u64).to_le_bytes());
            raw.extend_from_slice(k.as_bytes());
            raw.extend_from_slice(&8u32.to_le_bytes());
            raw.extend_from_slice(&(v.len() as u64).to_le_bytes());
            raw.extend_from_slice(v.as_bytes());
        }
        for (k, v) in [("qwen3.block_count", 32u32), ("qwen3.attention.head_count_kv", 8u32)] {
            raw.extend_from_slice(&(k.len() as u64).to_le_bytes());
            raw.extend_from_slice(k.as_bytes());
            raw.extend_from_slice(&4u32.to_le_bytes());
            raw.extend_from_slice(&v.to_le_bytes());
        }
        let sz = 7u64 * 1024 * 1024 * 1024;
        let fit12 = parse_and_fit(&raw, sz, 16384, "q8_0", 12.0).unwrap();
        assert_eq!(fit12.verdict, "FITS_COMFORTABLY");
        let fit8 = parse_and_fit(&raw, sz, 32768, "f16", 8.0).unwrap();
        assert_eq!(fit8.verdict, "OVERFLOW");
    }

    #[tokio::test]
    async fn e2e_bench_measures_streaming_sse_tokens() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut b = [0u8; 2048];
            let _ = s.read(&mut b).await;
            let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"1 \"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"2 \"}}]}\n\ndata: [DONE]\n\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                sse.len(),
                sse
            );
            let _ = s.write_all(resp.as_bytes()).await;
        });

        let (_ttft, chunks, tps) = run_bench(&format!("http://127.0.0.1:{}", port), "m")
            .await
            .unwrap();
        assert_eq!(chunks, 2);
        assert!(tps > 0.0);
    }

    #[test]
    fn v301_security_fit_url_allowlist_blocks_ssrf_and_plaintext_http() {
        assert!(validate_remote_gguf_url(
            "https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF/resolve/main/Noahs-Ark-9B-Q6_K.gguf"
        )
        .is_ok());
        assert!(validate_remote_gguf_url(
            "https://cas-bridge.xethub.hf.co/model/blob.gguf"
        )
        .is_ok());
        assert!(validate_remote_gguf_url("http://169.254.169.254/latest/meta-data").is_err());
        assert!(validate_remote_gguf_url("http://huggingface.co/a.gguf").is_err());
        assert!(validate_remote_gguf_url("https://evil.example.com/model.gguf").is_err());
        assert!(validate_remote_gguf_url("file:///C:/Windows/win.ini").is_err());
    }

    #[test]
    fn hybrid_qwen35_256k_uses_full_attention_layer_count_only() {
        let mut raw = Vec::new();
        raw.extend_from_slice(b"GGUF");
        raw.extend_from_slice(&3u32.to_le_bytes());
        raw.extend_from_slice(&379u64.to_le_bytes());
        raw.extend_from_slice(&11u64.to_le_bytes());
        for (k, v) in [("general.architecture", "qwen35"), ("general.name", "Noah's Ark 9B")] {
            raw.extend_from_slice(&(k.len() as u64).to_le_bytes());
            raw.extend_from_slice(k.as_bytes());
            raw.extend_from_slice(&8u32.to_le_bytes());
            raw.extend_from_slice(&(v.len() as u64).to_le_bytes());
            raw.extend_from_slice(v.as_bytes());
        }
        for (k, v) in [
            ("general.file_type", 30u32),
            ("qwen35.block_count", 33u32),
            ("qwen35.nextn_predict_layers", 1u32),
            ("qwen35.full_attention_interval", 4u32),
            ("qwen35.context_length", 262_144u32),
            ("qwen35.attention.head_count", 16u32),
            ("qwen35.attention.head_count_kv", 4u32),
            ("qwen35.attention.key_length", 256u32),
            ("qwen35.attention.value_length", 256u32),
        ] {
            raw.extend_from_slice(&(k.len() as u64).to_le_bytes());
            raw.extend_from_slice(k.as_bytes());
            raw.extend_from_slice(&4u32.to_le_bytes());
            raw.extend_from_slice(&v.to_le_bytes());
        }
        let iq4_sz = 5_259_349_152u64;
        let fit = parse_and_fit(&raw, iq4_sz, 262_144, "q4_0", 11.0).unwrap();
        assert_eq!(fit.quant, "IQ4_XS");
        assert_eq!(fit.kv_layers, 8);
        assert_eq!(fit.context_length, 262_144);
        assert!((fit.kv_cache_gb - 2.25).abs() <= 0.02);
        assert_eq!(fit.verdict, "FITS_COMFORTABLY");
    }
}
