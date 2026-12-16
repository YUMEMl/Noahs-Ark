//! noahs-ark-cli — GUI と同じ SQLite DB・長期記憶・RAG を共有するパイプ対応ヘッドレス CLI ＋ 外部コーディングツールランチャー
//!
//! 使い方:
//!   git diff | noahs-ark-cli ask "バグを指摘して" [--url http://127.0.0.1:1235] [--model noahs-ark-9b]
//!   noahs-ark-cli launch <claude|opencode|codex|cline> [--url http://127.0.0.1:1240] [--model noahs-ark-9b] [--dry-run] [-- <args...>]
//!   noahs-ark-cli rag "<クエリ>" [--db path/to/llm_desktop.db]
//!   noahs-ark-cli memories [--db path/to/llm_desktop.db]
//!   noahs-ark-cli sessions [--db path/to/llm_desktop.db]
//!   noahs-ark-cli release-keygen
//!   NOAHS_ARK_UPDATE_SIGNING_KEY=<hex> noahs-ark-cli release-sign <SHA256SUMS.txt>

use ring::signature::KeyPair as _;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};

fn encode_lower_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{:02x}", b);
    }
    out
}

fn decode_hex_bytes(raw: &str) -> Result<Vec<u8>, String> {
    let cleaned = raw.trim();
    if cleaned.is_empty() || !cleaned.len().is_multiple_of(2) {
        return Err("Invalid hex length.".to_string());
    }
    let mut out = Vec::with_capacity(cleaned.len() / 2);
    let bytes = cleaned.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let pair = std::str::from_utf8(&bytes[i..i + 2]).map_err(|_| "Non-ASCII hex.")?;
        let val = u8::from_str_radix(pair, 16).map_err(|_| "Invalid hex digit.")?;
        out.push(val);
        i += 2;
    }
    Ok(out)
}

pub fn generate_release_ed25519_keypair() -> Result<(String, String), String> {
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| "Failed to generate Ed25519 keypair.".to_string())?;
    let kp = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
        .map_err(|_| "Failed to parse generated Ed25519 PKCS#8.".to_string())?;
    Ok((
        encode_lower_hex(pkcs8.as_ref()),
        encode_lower_hex(kp.public_key().as_ref()),
    ))
}

pub fn sign_release_payload_ed25519(pkcs8_hex: &str, payload: &[u8]) -> Result<String, String> {
    let pkcs8 = decode_hex_bytes(pkcs8_hex)?;
    let kp = ring::signature::Ed25519KeyPair::from_pkcs8(&pkcs8)
        .map_err(|_| "Invalid Ed25519 PKCS#8 signing key.".to_string())?;
    let sig = kp.sign(payload);
    Ok(encode_lower_hex(sig.as_ref()))
}

pub fn default_noahs_ark_db_path() -> PathBuf {
    #[cfg(windows)]
    if let Ok(appdata) = std::env::var("APPDATA") {
        let p = PathBuf::from(&appdata)
            .join("io.github.yumeml.noahs-ark")
            .join("llm_desktop.db");
        if p.is_file() {
            return p;
        }
        return PathBuf::from(appdata)
            .join("com.llmdesktop.app")
            .join("llm_desktop.db");
    }
    #[cfg(not(windows))]
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join(".local/share/io.github.yumeml.noahs-ark/llm_desktop.db");
    }
    PathBuf::from("llm_desktop.db")
}

fn open_readonly_db(db_path: &Path) -> Result<Connection, String> {
    Connection::open_with_flags(
        db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("Failed opening DB (read-only): {}", e))
}

pub fn query_rag_sqlite(db_path: &Path, query: &str, limit: usize) -> Result<Vec<(String, String)>, String> {
    let conn = open_readonly_db(db_path)?;
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|s| s.to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if terms.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt = conn
        .prepare("SELECT doc_name, content FROM rag_chunks")
        .map_err(|e| format!("Failed querying rag_chunks: {}", e))?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?;
    let mut scored: Vec<(usize, String, String)> = Vec::new();
    for row in rows.flatten() {
        let lower = row.1.to_lowercase();
        let hits: usize = terms.iter().map(|t| lower.matches(t).count()).sum();
        if hits > 0 {
            scored.push((hits, row.0, row.1));
        }
    }
    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
    Ok(scored
        .into_iter()
        .take(limit)
        .map(|(_, name, content)| (name, content.chars().take(240).collect()))
        .collect())
}

pub fn list_memories_sqlite(db_path: &Path) -> Result<Vec<(String, String)>, String> {
    let conn = open_readonly_db(db_path)?;
    let mut stmt = conn
        .prepare("SELECT created_at, content FROM memories ORDER BY created_at DESC LIMIT 50")
        .map_err(|e| format!("Failed querying memories: {}", e))?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?;
    Ok(rows.flatten().collect())
}

pub fn list_sessions_sqlite(db_path: &Path) -> Result<Vec<(String, String, String)>, String> {
    let conn = open_readonly_db(db_path)?;
    let mut stmt = conn
        .prepare("SELECT id, title, updated_at FROM sessions WHERE archived = 0 ORDER BY updated_at DESC LIMIT 20")
        .map_err(|e| format!("Failed querying sessions: {}", e))?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    Ok(rows.flatten().collect())
}

pub async fn run_ask(url: &str, model: &str, prompt: &str) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .build()
        .map_err(|e| e.to_string())?;
    let endpoint = format!("{}/v1/chat/completions", url.trim_end_matches('/'));
    let resp = client
        .post(&endpoint)
        .timeout(std::time::Duration::from_secs(120))
        .json(&json!({
            "model": model,
            "stream": false,
            "messages": [{"role": "user", "content": prompt}]
        }))
        .send()
        .await
        .map_err(|e| format!("Request failed: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let val: Value = resp.json().await.map_err(|e| e.to_string())?;
    Ok(val
        .pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    pub tool: String,
    pub binary: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// 接続先 `llama-server` / Gateway の `/props` から実効コンテキスト長を軽量取得する（未対応時は `None`）
pub async fn probe_context_window(base_url: &str) -> Option<u32> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(1))
        .build()
        .ok()?;
    let trimmed = base_url.trim().trim_end_matches('/');
    let root = trimmed.strip_suffix("/v1").unwrap_or(trimmed);
    let resp = client.get(format!("{}/props", root)).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().await.ok()?;
    val.pointer("/default_generation_settings/n_ctx")
        .or_else(|| val.get("n_ctx"))
        .and_then(|v| v.as_u64())
        .filter(|n| (256..=2_097_152).contains(n))
        .map(|n| n as u32)
}

/// Claude Code / OpenCode / Codex / Cline を Noah's Ark ローカルサーバー／Gateway へ接続する起動仕様を生成する
pub fn build_launch_spec(
    tool: &str,
    base_url: &str,
    model: &str,
    ctx_tokens: Option<u32>,
    extra_args: &[String],
) -> Result<LaunchSpec, String> {
    let clean_base = base_url.trim().trim_end_matches('/');
    let root_url = clean_base.strip_suffix("/v1").unwrap_or(clean_base);
    let openai_v1 = format!("{}/v1", root_url);
    let model_name = if model.trim().is_empty() {
        "noahs-ark-9b"
    } else {
        model.trim()
    };

    match tool.trim().to_ascii_lowercase().as_str() {
        "claude" | "claude-code" => {
            let mut env = vec![
                ("ANTHROPIC_BASE_URL".to_string(), root_url.to_string()),
                ("ANTHROPIC_API_KEY".to_string(), String::new()),
                ("ANTHROPIC_AUTH_TOKEN".to_string(), "noahs-ark".to_string()),
                ("ANTHROPIC_DEFAULT_OPUS_MODEL".to_string(), model_name.to_string()),
                ("ANTHROPIC_DEFAULT_SONNET_MODEL".to_string(), model_name.to_string()),
                ("ANTHROPIC_DEFAULT_HAIKU_MODEL".to_string(), model_name.to_string()),
                ("CLAUDE_CODE_SUBAGENT_MODEL".to_string(), model_name.to_string()),
                ("CLAUDE_CODE_PROVIDER_MANAGED_BY_HOST".to_string(), "1".to_string()),
                ("CLAUDE_CODE_USE_BEDROCK".to_string(), String::new()),
                ("CLAUDE_CODE_USE_VERTEX".to_string(), String::new()),
                ("CLAUDE_CODE_USE_FOUNDRY".to_string(), String::new()),
                ("ENABLE_CLAUDEAI_MCP_SERVERS".to_string(), "false".to_string()),
                ("CLAUDE_CODE_ATTRIBUTION_HEADER".to_string(), "0".to_string()),
                ("DISABLE_ERROR_REPORTING".to_string(), "1".to_string()),
                ("DISABLE_FEEDBACK_COMMAND".to_string(), "1".to_string()),
                ("CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY".to_string(), "1".to_string()),
                ("CLAUDE_CODE_AUTO_MODE_SERVER".to_string(), "0".to_string()),
            ];
            if let Some(ctx) = ctx_tokens {
                env.push(("CLAUDE_CODE_MAX_CONTEXT_TOKENS".to_string(), ctx.to_string()));
            }
            let mut args = vec!["--model".to_string(), model_name.to_string()];
            args.extend(extra_args.iter().cloned());
            Ok(LaunchSpec {
                tool: "claude".to_string(),
                binary: "claude".to_string(),
                args,
                env,
            })
        }
        "opencode" => {
            let ctx_limit = ctx_tokens.unwrap_or(32_768);
            let inline_cfg = json!({
                "$schema": "https://opencode.ai/config.json",
                "provider": {
                    "noahs-ark": {
                        "npm": "@ai-sdk/openai-compatible",
                        "name": "Noah's Ark",
                        "options": {
                            "baseURL": openai_v1,
                            "apiKey": "noahs-ark"
                        },
                        "models": {
                            model_name: {
                                "name": model_name,
                                "limit": {
                                    "context": ctx_limit,
                                    "output": 8192
                                }
                            }
                        }
                    }
                },
                "model": format!("noahs-ark/{}", model_name)
            });
            let mut args = vec!["--model".to_string(), format!("noahs-ark/{}", model_name)];
            args.extend(extra_args.iter().cloned());
            Ok(LaunchSpec {
                tool: "opencode".to_string(),
                binary: "opencode".to_string(),
                args,
                env: vec![("OPENCODE_CONFIG_CONTENT".to_string(), inline_cfg.to_string())],
            })
        }
        "codex" => {
            let mut args = vec!["-m".to_string(), model_name.to_string()];
            args.extend(extra_args.iter().cloned());
            Ok(LaunchSpec {
                tool: "codex".to_string(),
                binary: "codex".to_string(),
                args,
                env: vec![
                    ("OPENAI_BASE_URL".to_string(), openai_v1),
                    ("OPENAI_API_KEY".to_string(), "noahs-ark".to_string()),
                ],
            })
        }
        "cline" => {
            let mut args = vec!["--model".to_string(), model_name.to_string()];
            args.extend(extra_args.iter().cloned());
            Ok(LaunchSpec {
                tool: "cline".to_string(),
                binary: "cline".to_string(),
                args,
                env: vec![
                    ("OPENAI_BASE_URL".to_string(), openai_v1),
                    ("OPENAI_API_KEY".to_string(), "noahs-ark".to_string()),
                ],
            })
        }
        other => Err(format!(
            "Unsupported launch target '{}'. Supported: claude, opencode, codex, cline",
            other
        )),
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        println!(
            "noahs-ark-cli v{}\nCommands:\n  ask <prompt> [--url http://127.0.0.1:1235] [--model noahs-ark-9b]  (reads piped stdin automatically)\n  launch <claude|opencode|codex|cline> [--url http://127.0.0.1:1240] [--model noahs-ark-9b] [--dry-run] [-- <args...>]\n  rag <query> [--db path]\n  memories [--db path]\n  sessions [--db path]",
            env!("CARGO_PKG_VERSION")
        );
        return;
    }

    let mut db_path = default_noahs_ark_db_path();
    let mut url = std::env::var("NOAHS_ARK_URL").unwrap_or_else(|_| "http://127.0.0.1:1235".to_string());
    let mut url_explicit = false;
    let mut model = std::env::var("NOAHS_ARK_MODEL").unwrap_or_else(|_| "noahs-ark-9b".to_string());
    let mut dry_run = false;
    let mut positional = Vec::new();
    let mut passthrough = Vec::new();

    let mut i = 1;
    while i < args.len() {
        if args[i] == "--" {
            passthrough.extend(args[i + 1..].iter().cloned());
            break;
        }
        match args[i].as_str() {
            "--db" if i + 1 < args.len() => {
                db_path = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--url" if i + 1 < args.len() => {
                url = args[i + 1].clone();
                url_explicit = true;
                i += 2;
            }
            "--model" if i + 1 < args.len() => {
                model = args[i + 1].clone();
                i += 2;
            }
            "--dry-run" => {
                dry_run = true;
                i += 1;
            }
            other => {
                positional.push(other.to_string());
                i += 1;
            }
        }
    }

    match args[0].as_str() {
        "ask" => {
            let mut stdin_buf = String::new();
            if !std::io::stdin().is_terminal() {
                let _ = std::io::stdin().read_to_string(&mut stdin_buf);
            }
            let prompt_arg = positional.join(" ");
            let full_prompt = if !stdin_buf.trim().is_empty() && !prompt_arg.trim().is_empty() {
                format!("{}\n\n```\n{}\n```", prompt_arg.trim(), stdin_buf.trim())
            } else if !stdin_buf.trim().is_empty() {
                stdin_buf.trim().to_string()
            } else {
                prompt_arg
            };
            if full_prompt.trim().is_empty() {
                eprintln!("Prompt is empty.");
                std::process::exit(1);
            }
            match run_ask(&url, &model, &full_prompt).await {
                Ok(ans) => println!("{}", ans),
                Err(err) => {
                    eprintln!("Error: {}", err);
                    std::process::exit(1);
                }
            }
        }
        "launch" => {
            let Some(tool) = positional.first() else {
                eprintln!("Usage: noahs-ark-cli launch <claude|opencode|codex|cline> [--url ...] [--model ...] [--dry-run]");
                std::process::exit(1);
            };
            // Claude Code は Anthropic /v1/messages 互換のため既定で noahs-ark-gateway (:1240) を優先
            let effective_url = if !url_explicit
                && matches!(tool.to_ascii_lowercase().as_str(), "claude" | "claude-code")
                && std::env::var("NOAHS_ARK_URL").is_err()
            {
                "http://127.0.0.1:1240".to_string()
            } else {
                url.clone()
            };
            let ctx_tokens = probe_context_window(&effective_url).await;
            let spec = match build_launch_spec(tool, &effective_url, &model, ctx_tokens, &passthrough) {
                Ok(s) => s,
                Err(err) => {
                    eprintln!("Error: {}", err);
                    std::process::exit(1);
                }
            };
            if dry_run {
                println!("# Noah's Ark launch ({})", spec.tool);
                for (k, v) in &spec.env {
                    println!("{}={}", k, v);
                }
                println!("{} {}", spec.binary, spec.args.join(" "));
                return;
            }
            let mut cmd = std::process::Command::new(&spec.binary);
            cmd.args(&spec.args);
            for (k, v) in &spec.env {
                cmd.env(k, v);
            }
            match cmd.status() {
                Ok(status) => {
                    if !status.success() {
                        std::process::exit(status.code().unwrap_or(1));
                    }
                }
                Err(err) => {
                    eprintln!(
                        "Failed to start '{}' ({}). Ensure it is installed on PATH, or run with --dry-run to view environment variables.",
                        spec.binary, err
                    );
                    std::process::exit(1);
                }
            }
        }
        "rag" => {
            let q = positional.join(" ");
            match query_rag_sqlite(&db_path, &q, 5) {
                Ok(hits) => {
                    for (idx, (doc, snip)) in hits.iter().enumerate() {
                        println!("[{}] {} — {}", idx + 1, doc, snip.replace('\n', " "));
                    }
                }
                Err(err) => {
                    eprintln!("Error: {}", err);
                    std::process::exit(1);
                }
            }
        }
        "memories" => match list_memories_sqlite(&db_path) {
            Ok(items) => {
                for (ts, body) in items {
                    println!("[{}] {}", ts, body);
                }
            }
            Err(err) => {
                eprintln!("Error: {}", err);
                std::process::exit(1);
            }
        },
        "sessions" => match list_sessions_sqlite(&db_path) {
            Ok(items) => {
                for (id, title, updated) in items {
                    println!("{} | {} | {}", &id[..id.len().min(8)], updated, title);
                }
            }
            Err(err) => {
                eprintln!("Error: {}", err);
                std::process::exit(1);
            }
        },
        "release-keygen" => match generate_release_ed25519_keypair() {
            Ok((priv_hex, pub_hex)) => {
                println!("# Add NOAHS_ARK_UPDATE_SIGNING_KEY to GitHub Actions Secrets:");
                println!("NOAHS_ARK_UPDATE_SIGNING_KEY={}", priv_hex);
                println!("# Add NOAHS_ARK_UPDATE_PUBKEY to GitHub Actions Variables:");
                println!("NOAHS_ARK_UPDATE_PUBKEY={}", pub_hex);
            }
            Err(err) => {
                eprintln!("Error: {}", err);
                std::process::exit(1);
            }
        },
        "release-sign" => {
            let Some(target) = positional.first() else {
                eprintln!("Usage: NOAHS_ARK_UPDATE_SIGNING_KEY=<hex> noahs-ark-cli release-sign <SHA256SUMS.txt>");
                std::process::exit(1);
            };
            let Ok(key_hex) = std::env::var("NOAHS_ARK_UPDATE_SIGNING_KEY") else {
                eprintln!("Error: NOAHS_ARK_UPDATE_SIGNING_KEY environment variable is not set.");
                std::process::exit(1);
            };
            let payload = match std::fs::read(target) {
                Ok(b) => b,
                Err(err) => {
                    eprintln!("Error reading '{}': {}", target, err);
                    std::process::exit(1);
                }
            };
            match sign_release_payload_ed25519(&key_hex, &payload) {
                Ok(sig_hex) => {
                    let sig_path = format!("{}.sig", target);
                    if let Err(err) = std::fs::write(&sig_path, format!("{}\n", sig_hex)) {
                        eprintln!("Error writing '{}': {}", sig_path, err);
                        std::process::exit(1);
                    }
                    println!("Signed {} -> {}", target, sig_path);
                }
                Err(err) => {
                    eprintln!("Error: {}", err);
                    std::process::exit(1);
                }
            }
        }
        other => {
            eprintln!("Unknown command: {}", other);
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
    fn queries_noahs_ark_sqlite_rag_memories_and_sessions() {
        let tmp = std::env::temp_dir().join(format!("noahs_ark_cli_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let conn = Connection::open(&tmp).unwrap();
        conn.execute_batch(
            "CREATE TABLE rag_chunks (id INTEGER PRIMARY KEY, doc_path TEXT, doc_name TEXT, chunk_index INTEGER, content TEXT, updated_at TEXT);
             CREATE TABLE memories (id TEXT PRIMARY KEY, content TEXT, created_at TEXT);
             CREATE TABLE sessions (id TEXT PRIMARY KEY, title TEXT, updated_at TEXT, archived INTEGER DEFAULT 0);
             INSERT INTO rag_chunks (doc_path, doc_name, chunk_index, content, updated_at) VALUES ('a.md', 'arch.md', 0, 'Noah Ark uses Tauri 2 and Rust for low footprint', '2026-12-07');
             INSERT INTO memories (id, content, created_at) VALUES ('m1', 'Prefers Rust and TypeScript', '2026-12-07');
             INSERT INTO sessions (id, title, updated_at, archived) VALUES ('s12345678', 'Router v3 Design', '2026-12-07', 0);",
        )
        .unwrap();
        drop(conn);

        let hits = query_rag_sqlite(&tmp, "Tauri Rust", 3).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, "arch.md");

        let mems = list_memories_sqlite(&tmp).unwrap();
        assert_eq!(mems.len(), 1);
        assert!(mems[0].1.contains("Rust"));

        let sess = list_sessions_sqlite(&tmp).unwrap();
        assert_eq!(sess.len(), 1);
        assert_eq!(sess[0].1, "Router v3 Design");

        let _ = std::fs::remove_file(&tmp);
    }

    #[tokio::test]
    async fn e2e_ask_posts_prompt_and_returns_reply() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut b = [0u8; 2048];
            let _ = s.read(&mut b).await;
            let body = r#"{"choices":[{"message":{"content":"CLI_REPLY_OK"}}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = s.write_all(resp.as_bytes()).await;
        });

        let ans = run_ask(&format!("http://127.0.0.1:{}", port), "m", "hello")
            .await
            .unwrap();
        assert_eq!(ans, "CLI_REPLY_OK");
    }

    #[test]
    fn v301_readonly_sqlite_never_creates_missing_db_file() {
        let missing = std::env::temp_dir().join(format!(
            "noahs_ark_cli_missing_{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&missing);
        assert!(query_rag_sqlite(&missing, "test", 3).is_err());
        assert!(list_memories_sqlite(&missing).is_err());
        assert!(list_sessions_sqlite(&missing).is_err());
        assert!(
            !missing.exists(),
            "Read-only CLI must never create an empty SQLite DB file at a missing path"
        );
    }

    #[test]
    fn launch_specs_build_accurate_env_for_claude_opencode_codex_and_cline() {
        let claude = build_launch_spec(
            "claude",
            "http://127.0.0.1:1240/v1",
            "noahs-ark-9b",
            Some(32768),
            &["--print".to_string()],
        )
        .unwrap();
        assert_eq!(claude.binary, "claude");
        assert!(claude.env.contains(&("ANTHROPIC_BASE_URL".to_string(), "http://127.0.0.1:1240".to_string())));
        assert!(claude.env.contains(&("CLAUDE_CODE_MAX_CONTEXT_TOKENS".to_string(), "32768".to_string())));
        assert!(claude.env.contains(&("ANTHROPIC_DEFAULT_SONNET_MODEL".to_string(), "noahs-ark-9b".to_string())));
        assert_eq!(claude.args, vec!["--model", "noahs-ark-9b", "--print"]);

        let opencode = build_launch_spec(
            "opencode",
            "http://127.0.0.1:1235",
            "noahs-ark-9b",
            Some(65536),
            &[],
        )
        .unwrap();
        assert_eq!(opencode.binary, "opencode");
        let cfg_str = opencode
            .env
            .iter()
            .find(|(k, _)| k == "OPENCODE_CONFIG_CONTENT")
            .map(|(_, v)| v.as_str())
            .unwrap();
        let parsed: Value = serde_json::from_str(cfg_str).unwrap();
        assert_eq!(parsed["provider"]["noahs-ark"]["options"]["baseURL"], "http://127.0.0.1:1235/v1");
        assert_eq!(parsed["provider"]["noahs-ark"]["models"]["noahs-ark-9b"]["limit"]["context"], 65536);

        let codex = build_launch_spec("codex", "http://127.0.0.1:1235", "noahs-ark-9b", None, &[]).unwrap();
        assert!(codex.env.contains(&("OPENAI_BASE_URL".to_string(), "http://127.0.0.1:1235/v1".to_string())));

        let cline = build_launch_spec("cline", "http://127.0.0.1:1235", "noahs-ark-9b", None, &[]).unwrap();
        assert_eq!(cline.binary, "cline");

        assert!(build_launch_spec("unknown-tool", "http://127.0.0.1:1235", "m", None, &[]).is_err());
    }

    #[test]
    fn ed25519_release_keygen_and_sign_roundtrip() {
        let (priv_hex, pub_hex) = generate_release_ed25519_keypair().unwrap();
        assert_eq!(pub_hex.len(), 64);
        let msg = b"abc123  Noahs.exe\n";
        let sig_hex = sign_release_payload_ed25519(&priv_hex, msg).unwrap();
        assert_eq!(sig_hex.len(), 128);
        let pub_bytes = decode_hex_bytes(&pub_hex).unwrap();
        let sig_bytes = decode_hex_bytes(&sig_hex).unwrap();
        ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &pub_bytes)
            .verify(msg, &sig_bytes)
            .expect("Ed25519 signature verifies");
    }
}
