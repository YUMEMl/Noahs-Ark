//! noahs-ark-voice — 本体 16 MB 軽量性を壊さないオプトイン完全オフライン音声サイドカー
//!
//! 機能:
//! - `GET  /health` : 接続済みの Whisper / VOICEVOX / OpenAI 互換 TTS 状態を返却
//! - `POST /tts`    : `{"text":"こんにちは","speaker":3}` → VOICEVOX (:50021) 経由で WAV バイナリを返却
//! - `POST /stt`    : `{"wavPath":"..."}` → ローカル `whisper-cli` を安全呼び出しして日本語/英語文字起こし JSON を返却

use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::Command;

#[derive(Debug, Clone)]
pub struct VoiceConfig {
    pub bind_addr: String,
    pub voicevox_url: String,
    pub whisper_bin: Option<String>,
    pub whisper_model: Option<String>,
}

impl Default for VoiceConfig {
    fn default() -> Self {
        Self {
            bind_addr: "127.0.0.1:1242".to_string(),
            voicevox_url: "http://127.0.0.1:50021".to_string(),
            whisper_bin: std::env::var("NOAHS_ARK_WHISPER_BIN").ok(),
            whisper_model: std::env::var("NOAHS_ARK_WHISPER_MODEL").ok(),
        }
    }
}

/// VOICEVOX ローカル API (`audio_query` → `synthesis`) で完全オフライン日本語 WAV 音声を合成
pub async fn synthesize_voicevox_wav(
    client: &reqwest::Client,
    voicevox_url: &str,
    text: &str,
    speaker: u32,
) -> Result<Vec<u8>, String> {
    let clean = text.trim();
    if clean.is_empty() {
        return Err("TTS text must not be empty.".to_string());
    }
    let base = voicevox_url.trim_end_matches('/');
    let query_resp = client
        .post(format!("{}/audio_query", base))
        .query(&[("text", clean), ("speaker", &speaker.to_string())])
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("VOICEVOX audio_query failed: {}", e))?;
    if !query_resp.status().is_success() {
        return Err(format!("VOICEVOX audio_query HTTP {}", query_resp.status()));
    }
    let query_json = query_resp.text().await.map_err(|e| e.to_string())?;

    let synth_resp = client
        .post(format!("{}/synthesis", base))
        .query(&[("speaker", &speaker.to_string())])
        .header("Content-Type", "application/json")
        .body(query_json)
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| format!("VOICEVOX synthesis failed: {}", e))?;
    if !synth_resp.status().is_success() {
        return Err(format!("VOICEVOX synthesis HTTP {}", synth_resp.status()));
    }
    synth_resp
        .bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|e| e.to_string())
}

/// ローカル `whisper-cli` を引数配列で安全起動し、WAV ファイルをオフライン文字起こし
pub async fn transcribe_with_whisper_cli(
    whisper_bin: &str,
    whisper_model: &str,
    wav_path: &str,
    language: &str,
) -> Result<String, String> {
    if !Path::new(wav_path).is_file() {
        return Err(format!("WAV file not found: {}", wav_path));
    }
    let lang = if matches!(language, "ja" | "en" | "auto") {
        language
    } else {
        "auto"
    };
    let out = Command::new(whisper_bin)
        .args(["-m", whisper_model, "-f", wav_path, "-l", lang, "-nt"])
        .output()
        .await
        .map_err(|e| format!("Failed spawning whisper-cli: {}", e))?;
    if !out.status.success() {
        return Err(format!(
            "whisper-cli failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

async fn handle_conn(mut stream: TcpStream, client: reqwest::Client, cfg: Arc<VoiceConfig>) {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let mut hend = None;
    let mut clen = 0usize;
    loop {
        let Ok(n) = stream.read(&mut tmp).await else { return };
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if hend.is_none() {
            if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                hend = Some(p + 4);
                for line in String::from_utf8_lossy(&buf[..p]).lines() {
                    if let Some((k, v)) = line.split_once(':') {
                        if k.trim().eq_ignore_ascii_case("content-length") {
                            clen = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
            }
        }
        if let Some(h) = hend {
            if buf.len() >= h + clen {
                break;
            }
        }
    }
    let Some(h) = hend else { return };
    let head = String::from_utf8_lossy(&buf[..h - 4]);
    let mut parts = head.lines().next().unwrap_or("").split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let path = parts.next().unwrap_or("/");
    let body = &buf[h..buf.len().min(h + clen)];

    let write_reply = |status: u16, ctype: &str, data: &[u8]| {
        let mut out = format!(
            "HTTP/1.1 {} OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            status,
            ctype,
            data.len()
        )
        .into_bytes();
        out.extend_from_slice(data);
        out
    };

    if method == "GET" && path == "/health" {
        let payload = json!({
            "status": "ok",
            "service": "noahs-ark-voice",
            "voicevoxUrl": cfg.voicevox_url,
            "whisperConfigured": cfg.whisper_bin.is_some() && cfg.whisper_model.is_some(),
        })
        .to_string();
        let _ = stream
            .write_all(&write_reply(200, "application/json", payload.as_bytes()))
            .await;
        return;
    }

    if method == "POST" && path == "/tts" {
        let Ok(v) = serde_json::from_slice::<Value>(body) else {
            let _ = stream
                .write_all(&write_reply(400, "application/json", br#"{"error":"invalid json"}"#))
                .await;
            return;
        };
        let text = v.get("text").and_then(|x| x.as_str()).unwrap_or("");
        let speaker = v.get("speaker").and_then(|x| x.as_u64()).unwrap_or(3) as u32;
        match synthesize_voicevox_wav(&client, &cfg.voicevox_url, text, speaker).await {
            Ok(wav) => {
                let _ = stream.write_all(&write_reply(200, "audio/wav", &wav)).await;
            }
            Err(err) => {
                let msg = json!({"error": err}).to_string();
                let _ = stream
                    .write_all(&write_reply(502, "application/json", msg.as_bytes()))
                    .await;
            }
        }
        return;
    }

    if method == "POST" && path == "/stt" {
        let (Some(ref bin), Some(ref model)) = (&cfg.whisper_bin, &cfg.whisper_model) else {
            let _ = stream
                .write_all(&write_reply(
                    503,
                    "application/json",
                    br#"{"error":"Configure NOAHS_ARK_WHISPER_BIN and NOAHS_ARK_WHISPER_MODEL"}"#,
                ))
                .await;
            return;
        };
        let Ok(v) = serde_json::from_slice::<Value>(body) else {
            let _ = stream
                .write_all(&write_reply(400, "application/json", br#"{"error":"invalid json"}"#))
                .await;
            return;
        };
        let wav_path = v.get("wavPath").and_then(|x| x.as_str()).unwrap_or("");
        let lang = v.get("language").and_then(|x| x.as_str()).unwrap_or("ja");
        match transcribe_with_whisper_cli(bin, model, wav_path, lang).await {
            Ok(text) => {
                let msg = json!({"text": text}).to_string();
                let _ = stream
                    .write_all(&write_reply(200, "application/json", msg.as_bytes()))
                    .await;
            }
            Err(err) => {
                let msg = json!({"error": err}).to_string();
                let _ = stream
                    .write_all(&write_reply(500, "application/json", msg.as_bytes()))
                    .await;
            }
        }
        return;
    }

    let _ = stream
        .write_all(&write_reply(
            404,
            "application/json",
            br#"{"error":"Routes: GET /health, POST /tts, POST /stt"}"#,
        ))
        .await;
}

#[tokio::main]
async fn main() {
    let mut cfg = VoiceConfig::default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--bind" if i + 1 < args.len() => {
                cfg.bind_addr = args[i + 1].clone();
                i += 2;
            }
            "--voicevox-url" if i + 1 < args.len() => {
                cfg.voicevox_url = args[i + 1].clone();
                i += 2;
            }
            "--whisper-bin" if i + 1 < args.len() => {
                cfg.whisper_bin = Some(args[i + 1].clone());
                i += 2;
            }
            "--whisper-model" if i + 1 < args.len() => {
                cfg.whisper_model = Some(args[i + 1].clone());
                i += 2;
            }
            _ => i += 1,
        }
    }

    let listener = TcpListener::bind(&cfg.bind_addr)
        .await
        .expect("bind noahs-ark-voice");
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let shared = Arc::new(cfg);
    println!(
        "[noahs-ark-voice] listening on http://{} (voicevox={})",
        shared.bind_addr, shared.voicevox_url
    );
    loop {
        if let Ok((sock, _)) = listener.accept().await {
            let c = client.clone();
            let g = Arc::clone(&shared);
            tokio::spawn(async move {
                handle_conn(sock, c, g).await;
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn e2e_voicevox_two_step_synthesis_returns_wav_bytes() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            // 1: audio_query
            let (mut s1, _) = listener.accept().await.unwrap();
            let mut b1 = [0u8; 2048];
            let _ = s1.read(&mut b1).await;
            let q = r#"{"accent_phrases":[],"speedScale":1.0}"#;
            let r1 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                q.len(),
                q
            );
            let _ = s1.write_all(r1.as_bytes()).await;

            // 2: synthesis
            let (mut s2, _) = listener.accept().await.unwrap();
            let mut b2 = [0u8; 2048];
            let _ = s2.read(&mut b2).await;
            let wav = b"RIFF_MOCK_WAV_DATA";
            let h2 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                wav.len()
            );
            let _ = s2.write_all(h2.as_bytes()).await;
            let _ = s2.write_all(wav).await;
        });

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let wav = synthesize_voicevox_wav(
            &client,
            &format!("http://127.0.0.1:{}", port),
            "こんにちは、ノアの箱舟です",
            3,
        )
        .await
        .unwrap();
        assert_eq!(wav, b"RIFF_MOCK_WAV_DATA");
    }
}
