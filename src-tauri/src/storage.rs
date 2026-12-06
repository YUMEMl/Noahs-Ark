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

/// 旧バージョン（v2.10.x 以前）の Tauri Bundle Identifier 一覧
pub const LEGACY_APP_IDENTIFIERS: &[&str] = &["com.llmdesktop.app"];

const MIGRATABLE_DATA_FILES: &[&str] = &[
    "llm_desktop.db",
    "llm_desktop.db-wal",
    "llm_desktop.db-shm",
    "state.json",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegacyMigrationOutcome {
    AlreadyInitialized,
    NotFound,
    Migrated {
        source_identifier: String,
        copied_files: Vec<String>,
    },
}

fn is_non_empty_file(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.is_file() && m.len() > 0)
        .unwrap_or(false)
}

/// Bundle Identifier 変更時（`com.llmdesktop.app` -> `io.github.yumeml.noahs-ark`）に、
/// 旧 AppData 内の SQLite DB（WAL/SHM 含む）・設定・履歴を 2 フェーズ・非破壊かつ冪等に自動移行する。
/// 途中失敗時はステージング済み一時ファイルおよび部分反映ファイルを全ロールバックし、WAL 欠損を防ぐ。
/// Windows DPAPI 暗号化済み API キーは OS ユーザー鍵に紐づくため、移行先でもそのまま復号可能。
pub fn migrate_legacy_app_data_dir(
    new_dir: &Path,
    legacy_identifiers: &[&str],
) -> Result<LegacyMigrationOutcome, String> {
    if is_non_empty_file(&new_dir.join("llm_desktop.db"))
        || is_non_empty_file(&new_dir.join("state.json"))
    {
        return Ok(LegacyMigrationOutcome::AlreadyInitialized);
    }

    let Some(parent_dir) = new_dir.parent() else {
        return Ok(LegacyMigrationOutcome::NotFound);
    };

    for &legacy_id in legacy_identifiers {
        let trimmed = legacy_id.trim();
        if trimmed.is_empty() {
            continue;
        }
        let legacy_dir = parent_dir.join(trimmed);
        if legacy_dir == new_dir
            || !legacy_dir.is_dir()
            || crate::tools::is_symlink_or_junction(&legacy_dir)
        {
            continue;
        }
        let has_legacy_data = is_non_empty_file(&legacy_dir.join("llm_desktop.db"))
            || is_non_empty_file(&legacy_dir.join("state.json"));
        if !has_legacy_data {
            continue;
        }

        fs::create_dir_all(new_dir)
            .map_err(|e| format!("Failed to create new app data dir: {}", e))?;

        // Phase 1: 全対象ファイルを一時ファイルへステージング（1つでも失敗したら全クリーンアップ）
        let mut staged: Vec<(&str, std::path::PathBuf, std::path::PathBuf)> = Vec::new();
        for &filename in MIGRATABLE_DATA_FILES {
            let src = legacy_dir.join(filename);
            if !src.is_file() || crate::tools::is_symlink_or_junction(&src) {
                continue;
            }
            let dst = new_dir.join(filename);
            let tmp = new_dir.join(format!("{}.migrating.tmp", filename));
            if let Err(e) = fs::copy(&src, &tmp) {
                for (_, prev_tmp, _) in &staged {
                    let _ = fs::remove_file(prev_tmp);
                }
                let _ = fs::remove_file(&tmp);
                return Err(format!(
                    "Failed to stage legacy data file '{}': {}",
                    filename, e
                ));
            }
            staged.push((filename, tmp, dst));
        }

        // Phase 2: 全ステージング成功後に一括コミット（途中失敗時は部分適用ファイルも破棄）
        let mut committed: Vec<std::path::PathBuf> = Vec::new();
        let mut copied_files: Vec<String> = Vec::new();
        for (filename, tmp, dst) in &staged {
            let rename_res = if fs::rename(tmp, dst).is_ok() {
                Ok(())
            } else {
                let _ = fs::remove_file(dst);
                fs::rename(tmp, dst)
            };
            if let Err(e) = rename_res {
                for (_, rem_tmp, _) in &staged {
                    let _ = fs::remove_file(rem_tmp);
                }
                for done_dst in &committed {
                    let _ = fs::remove_file(done_dst);
                }
                return Err(format!(
                    "Failed to finalize migrated file '{}': {}",
                    filename, e
                ));
            }
            committed.push(dst.clone());
            copied_files.push((*filename).to_string());
        }

        let marker = format!(
            "migrated_from={}\ntimestamp={}\nfiles={}\n",
            trimmed,
            chrono::Utc::now().to_rfc3339(),
            copied_files.join(",")
        );
        let _ = fs::write(new_dir.join(".migrated_from_legacy"), marker);

        return Ok(LegacyMigrationOutcome::Migrated {
            source_identifier: trimmed.to_string(),
            copied_files,
        });
    }

    Ok(LegacyMigrationOutcome::NotFound)
}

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

    #[test]
    fn legacy_appdata_migrates_db_wal_shm_and_state_non_destructively() {
        let root = std::env::temp_dir().join(format!(
            "noahs_ark_migrate_test_{}",
            uuid::Uuid::new_v4()
        ));
        let legacy_dir = root.join("com.llmdesktop.app");
        let new_dir = root.join("io.github.yumeml.noahs-ark");
        fs::create_dir_all(&legacy_dir).unwrap();
        fs::write(legacy_dir.join("llm_desktop.db"), b"sqlite-main-bytes").unwrap();
        fs::write(legacy_dir.join("llm_desktop.db-wal"), b"sqlite-wal-bytes").unwrap();
        fs::write(legacy_dir.join("llm_desktop.db-shm"), b"sqlite-shm-bytes").unwrap();
        fs::write(legacy_dir.join("state.json"), b"{\"version\":2}").unwrap();

        let outcome =
            migrate_legacy_app_data_dir(&new_dir, LEGACY_APP_IDENTIFIERS).unwrap();
        match outcome {
            LegacyMigrationOutcome::Migrated {
                source_identifier,
                copied_files,
            } => {
                assert_eq!(source_identifier, "com.llmdesktop.app");
                assert_eq!(copied_files.len(), 4);
            }
            other => panic!("Expected Migrated, got {:?}", other),
        }

        assert_eq!(
            fs::read(new_dir.join("llm_desktop.db")).unwrap(),
            b"sqlite-main-bytes"
        );
        assert_eq!(
            fs::read(new_dir.join("llm_desktop.db-wal")).unwrap(),
            b"sqlite-wal-bytes"
        );
        assert!(legacy_dir.join("llm_desktop.db").is_file());
        assert!(new_dir.join(".migrated_from_legacy").is_file());

        // Second run must be idempotent and skip overwriting
        let second =
            migrate_legacy_app_data_dir(&new_dir, LEGACY_APP_IDENTIFIERS).unwrap();
        assert_eq!(second, LegacyMigrationOutcome::AlreadyInitialized);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_appdata_migration_skips_when_new_dir_already_initialized() {
        let root = std::env::temp_dir().join(format!(
            "noahs_ark_migrate_skip_{}",
            uuid::Uuid::new_v4()
        ));
        let legacy_dir = root.join("com.llmdesktop.app");
        let new_dir = root.join("io.github.yumeml.noahs-ark");
        fs::create_dir_all(&legacy_dir).unwrap();
        fs::create_dir_all(&new_dir).unwrap();
        fs::write(legacy_dir.join("llm_desktop.db"), b"old-db").unwrap();
        fs::write(new_dir.join("llm_desktop.db"), b"new-db").unwrap();

        let outcome =
            migrate_legacy_app_data_dir(&new_dir, LEGACY_APP_IDENTIFIERS).unwrap();
        assert_eq!(outcome, LegacyMigrationOutcome::AlreadyInitialized);
        assert_eq!(fs::read(new_dir.join("llm_desktop.db")).unwrap(), b"new-db");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_appdata_migration_is_noop_when_no_legacy_exists() {
        let root = std::env::temp_dir().join(format!(
            "noahs_ark_migrate_noop_{}",
            uuid::Uuid::new_v4()
        ));
        let new_dir = root.join("io.github.yumeml.noahs-ark");
        fs::create_dir_all(&root).unwrap();

        let outcome =
            migrate_legacy_app_data_dir(&new_dir, LEGACY_APP_IDENTIFIERS).unwrap();
        assert_eq!(outcome, LegacyMigrationOutcome::NotFound);
        assert!(!new_dir.exists());

        let _ = fs::remove_dir_all(&root);
    }
}
