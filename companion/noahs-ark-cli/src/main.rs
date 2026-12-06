//! noahs-ark-cli — GUI と同じ SQLite DB・長期記憶・RAG を共有するパイプ対応ヘッドレス CLI
//!
//! 使い方:
//!   git diff | noahs-ark-cli ask "バグを指摘して" [--url http://127.0.0.1:1235] [--model noahs-ark-9b]
//!   noahs-ark-cli rag "<クエリ>" [--db path/to/llm_desktop.db]
//!   noahs-ark-cli memories [--db path/to/llm_desktop.db]
//!   noahs-ark-cli sessions [--db path/to/llm_desktop.db]

use rusqlite::Connection;
use serde_json::{json, Value};
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};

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

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        println!(
            "noahs-ark-cli v{}\nCommands:\n  ask <prompt> [--url http://127.0.0.1:1235] [--model noahs-ark-9b]  (reads piped stdin automatically)\n  rag <query> [--db path]\n  memories [--db path]\n  sessions [--db path]",
            env!("CARGO_PKG_VERSION")
        );
        return;
    }

    let mut db_path = default_noahs_ark_db_path();
    let mut url = std::env::var("NOAHS_ARK_URL").unwrap_or_else(|_| "http://127.0.0.1:1235".to_string());
    let mut model = std::env::var("NOAHS_ARK_MODEL").unwrap_or_else(|_| "noahs-ark-9b".to_string());
    let mut positional = Vec::new();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--db" if i + 1 < args.len() => {
                db_path = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--url" if i + 1 < args.len() => {
                url = args[i + 1].clone();
                i += 2;
            }
            "--model" if i + 1 < args.len() => {
                model = args[i + 1].clone();
                i += 2;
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
}
