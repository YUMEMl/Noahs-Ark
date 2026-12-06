use crate::config::{AppConfig, Session};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// ディスク永続化フォーマット（`state.json`）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedData {
    pub version: u32,
    pub config: AppConfig,
    pub current_session_id: String,
    pub sessions: Vec<Session>,
}

pub const STORAGE_SCHEMA_VERSION: u32 = 2;

/// `state.json` を安全に読み込む。v1 スキーマからの後方互換ロードにも対応し、破損時は `None` を返す
pub fn load_persisted(path: &Path) -> Option<PersistedData> {
    let raw = fs::read_to_string(path).ok()?;
    let mut data: PersistedData = serde_json::from_str(&raw).ok()?;

    // クラッシュ・強制終了後のストリーミング状態固着を防止
    for session in &mut data.sessions {
        session.is_streaming = false;
    }

    Some(data)
}

/// 一時ファイル経由で安全に保存する（Windows の既存ファイル上書きにも対応）
pub fn save_persisted(path: &Path, data: &PersistedData) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create data dir: {}", e))?;
    }

    let json = serde_json::to_string_pretty(data)
        .map_err(|e| format!("Failed to serialize state: {}", e))?;

    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, json).map_err(|e| format!("Failed to write temp state: {}", e))?;

    if fs::rename(&tmp_path, path).is_err() {
        let _ = fs::remove_file(path);
        fs::rename(&tmp_path, path).map_err(|e| format!("Failed to replace state file: {}", e))?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ModelParams;

    #[test]
    fn persisted_data_roundtrip_resets_streaming_flag() {
        let dir = std::env::temp_dir().join(format!("llm_desktop_test_{}", uuid::Uuid::new_v4()));
        let file = dir.join("state.json");

        let data = PersistedData {
            version: STORAGE_SCHEMA_VERSION,
            config: AppConfig::default(),
            current_session_id: "s1".to_string(),
            sessions: vec![Session {
                id: "s1".to_string(),
                title: "Test".to_string(),
                model: "qwen3.6".to_string(),
                params: ModelParams::default(),
                messages: vec![],
                nodes: vec![],
                active_leaf_id: None,
                is_streaming: true,
                pinned: true,
                archived: false,
                temporary: false,
                created_at: "2026-11-23T00:00:00Z".to_string(),
            }],
        };

        save_persisted(&file, &data).unwrap();
        let loaded = load_persisted(&file).unwrap();
        assert_eq!(loaded.sessions.len(), 1);
        assert!(!loaded.sessions[0].is_streaming);
        assert!(loaded.sessions[0].pinned);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn v1_schema_json_loads_cleanly_with_defaults() {
        let dir = std::env::temp_dir().join(format!("llm_desktop_v1_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("state.json");
        let v1_json = r#"{
          "version": 1,
          "config": {
            "apiUrl": "http://127.0.0.1:1234",
            "defaultModel": "qwen3.6",
            "systemPrompt": "hi",
            "defaultParams": { "temperature": 0.5, "topP": 0.9, "maxTokens": 1024 }
          },
          "currentSessionId": "old-1",
          "sessions": [{
            "id": "old-1",
            "title": "Legacy",
            "model": "qwen3.6",
            "params": { "temperature": 0.5, "topP": 0.9, "maxTokens": 1024 },
            "messages": [{
              "id": "m1",
              "role": "user",
              "content": "hello",
              "reasoning": null,
              "createdAt": "2026-11-23T00:00:00Z"
            }],
            "isStreaming": true,
            "createdAt": "2026-11-23T00:00:00Z"
          }]
        }"#;
        fs::write(&file, v1_json).unwrap();

        let loaded = load_persisted(&file).unwrap();
        assert_eq!(loaded.config.api_url, "http://127.0.0.1:1234");
        assert_eq!(loaded.config.ui.theme, "dark");
        assert!(!loaded.config.prompt_presets.is_empty());
        assert!(!loaded.sessions[0].is_streaming);
        assert!(!loaded.sessions[0].pinned);
        assert!(loaded.sessions[0].messages[0].metrics.is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupted_json_returns_none_safely() {
        let dir =
            std::env::temp_dir().join(format!("llm_desktop_corrupt_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("state.json");
        fs::write(&file, "{ invalid json").unwrap();

        assert!(load_persisted(&file).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
