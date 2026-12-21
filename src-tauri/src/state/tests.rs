use super::*;
use crate::config::{PermissionLevel, RagConfig, SessionSummary, ToolCallRecord};
use crate::rfc3339::Rfc3339;
use uuid::Uuid;
use std::fs;

#[test]
fn tree_branching_preserves_old_variants_and_switches_cleanly() {
    let mut state = AppState::with_in_memory_db();
    let sid = state.current_session_id.clone();

    // ターン1
    let p1 = state.begin_user_turn(&sid, "質問A".to_string(), vec![]).unwrap();
    let a1_id = p1.assistant_message_id.clone();
    state.finish_assistant_turn(
        &sid,
        a1_id.clone(),
        p1.assistant_parent_id,
        "回答A-1".to_string(),
        String::new(),
        None,
        vec![],
        vec![],
    );

    // 再生成 → 回答A-1を残しつつ兄弟ノード 回答A-2 が増える
    let regen = state.begin_regenerate(&sid).unwrap();
    let a2_id = regen.assistant_message_id.clone();
    state.finish_assistant_turn(
        &sid,
        a2_id.clone(),
        regen.assistant_parent_id,
        "回答A-2".to_string(),
        String::new(),
        None,
        vec![],
        vec![],
    );

    let view2 = state.get_session(&sid).unwrap();
    assert_eq!(view2.messages.len(), 2);
    assert_eq!(view2.messages[1].content, "回答A-2");
    assert_eq!(view2.messages[1].sibling_count, 2);
    assert_eq!(view2.messages[1].sibling_index, 1);

    // ブランチ切替で 回答A-1 へ戻る
    let view1 = state.switch_branch(&sid, &a1_id).unwrap();
    assert_eq!(view1.messages[1].content, "回答A-1");
    assert_eq!(view1.messages[1].sibling_index, 0);
}

#[test]
fn non_destructive_edit_creates_user_sibling_branch() {
    let mut state = AppState::with_in_memory_db();
    let sid = state.current_session_id.clone();

    let p1 = state.begin_user_turn(&sid, "元の質問".to_string(), vec![]).unwrap();
    state.finish_assistant_turn(
        &sid,
        p1.assistant_message_id,
        p1.assistant_parent_id,
        "元の回答".to_string(),
        String::new(),
        None,
        vec![],
        vec![],
    );

    let orig_user_id = state.get_session(&sid).unwrap().messages[0].id.clone();
    let edited = state
        .begin_edit_and_resend(&sid, &orig_user_id, "編集後の質問".to_string())
        .unwrap();
    state.finish_assistant_turn(
        &sid,
        edited.assistant_message_id,
        edited.assistant_parent_id,
        "新しい回答".to_string(),
        String::new(),
        None,
        vec![],
        vec![],
    );

    let after = state.get_session(&sid).unwrap();
    assert_eq!(after.messages[0].content, "編集後の質問");
    assert_eq!(after.messages[0].sibling_count, 2);
    assert_eq!(after.messages[0].sibling_index, 1);

    // 元の質問ブランチへ戻ると元の回答まで復元される
    let back = state.switch_branch(&sid, &orig_user_id).unwrap();
    assert_eq!(back.messages[0].content, "元の質問");
    assert_eq!(back.messages[1].content, "元の回答");
}

#[test]
fn sqlite_fulltext_search_finds_messages_across_sessions() {
    let mut state = AppState::with_in_memory_db();
    let s1 = state.current_session_id.clone();
    let p = state
        .begin_user_turn(&s1, "SQLite WALモードの最適化".to_string(), vec![])
        .unwrap();
    state.finish_assistant_turn(
        &s1,
        p.assistant_message_id,
        p.assistant_parent_id,
        "PRAGMA synchronous=NORMAL が高速です".to_string(),
        String::new(),
        None,
        vec![],
        vec![],
    );

    let _s2 = state.create_session();
    let found = state.search_sessions("synchronous=NORMAL");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, s1);
}

#[test]
fn rag_auto_injection_attaches_sources_to_turn_preparation() {
    let mut state = AppState::with_in_memory_db();
    let dir = std::env::temp_dir().join(format!("llm_desktop_rag_{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    let doc = dir.join("gpu_guide.md");
    fs::write(
        &doc,
        "RTX 2080 Ti で llama-server を起動する際は -ctk q8_0 -ctv q8_0 が有効です。",
    )
    .unwrap();

    let report = state.rag_index_path(dir.to_str().unwrap()).unwrap();
    assert_eq!(report.files_indexed, 1);
    assert!(report.chunks_created >= 1);

    state
        .set_rag_config(RagConfig {
            enabled: true,
            top_k: 3,
            min_score: 0.1,
            disabled_sources: vec![],
        })
        .unwrap();

    let sid = state.current_session_id.clone();
    let prep = state
        .begin_user_turn(&sid, "RTX 2080 Ti の q8_0 オプションを教えて".to_string(), vec![])
        .unwrap();
    assert_eq!(prep.rag_sources.len(), 1);
    assert!(prep.system_prompt.contains("gpu_guide.md"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn abort_and_immediate_resend_does_not_clobber_new_stream() {
    let mut state = AppState::with_in_memory_db();
    let sid = state.current_session_id.clone();

    // ターン1開始→即座に中断
    let p1 = state
        .begin_user_turn(&sid, "最初の質問".to_string(), vec![])
        .unwrap();
    state.abort_session(&sid);

    // ターン1のタスクが完了する前にターン2を開始
    let p2 = state
        .begin_user_turn(&sid, "次の質問".to_string(), vec![])
        .unwrap();

    // ターン1の遅延 finish_assistant_turn が到着してもターン2を破壊しない
    state.finish_assistant_turn(
        &sid,
        p1.assistant_message_id,
        p1.assistant_parent_id,
        "古い途中回答".to_string(),
        String::new(),
        None,
        vec![],
        vec![],
    );

    let mid = state.get_session(&sid).unwrap();
    assert!(mid.is_streaming);
    assert!(state.abort_senders.contains_key(&sid));

    // ターン2が正常に完了できる
    state.finish_assistant_turn(
        &sid,
        p2.assistant_message_id,
        p2.assistant_parent_id,
        "新しい回答".to_string(),
        String::new(),
        None,
        vec![],
        vec![],
    );

    let done = state.get_session(&sid).unwrap();
    assert!(!done.is_streaming);
    assert_eq!(done.messages.last().unwrap().content, "新しい回答");
}

#[test]
fn clear_session_while_streaming_discards_stale_assistant_turn() {
    let mut state = AppState::with_in_memory_db();
    let sid = state.current_session_id.clone();

    let p1 = state
        .begin_user_turn(&sid, "質問".to_string(), vec![])
        .unwrap();
    state.clear_session_messages(&sid).unwrap();

    // クリア後に遅延完了したストリームは空セッションに再挿入されない
    state.finish_assistant_turn(
        &sid,
        p1.assistant_message_id,
        p1.assistant_parent_id,
        "ゾンビ回答".to_string(),
        String::new(),
        None,
        vec![],
        vec![],
    );

    let view = state.get_session(&sid).unwrap();
    assert!(view.messages.is_empty());
    assert!(view.nodes.is_empty());
}

#[test]
fn importing_same_session_twice_remaps_uuids_without_sqlite_collision() {
    let mut state = AppState::with_in_memory_db();
    let sid = state.current_session_id.clone();

    let p1 = state
        .begin_user_turn(&sid, "エクスポート元".to_string(), vec![])
        .unwrap();
    state.finish_assistant_turn(
        &sid,
        p1.assistant_message_id,
        p1.assistant_parent_id,
        "元回答".to_string(),
        String::new(),
        None,
        vec![],
        vec![],
    );
    let exported = state.get_session(&sid).unwrap();

    let imp1 = state.import_session(exported.clone());
    let imp2 = state.import_session(exported);
    assert_ne!(imp1.id, imp2.id);
    assert_ne!(imp1.messages[0].id, imp2.messages[0].id);
    assert_eq!(imp1.messages[1].parent_id.as_deref(), Some(imp1.messages[0].id.as_str()));
    assert_eq!(imp2.messages[1].parent_id.as_deref(), Some(imp2.messages[0].id.as_str()));

    // SQLite 側に3セッション×2メッセージ=6件が衝突せず永続化されていることを確認
    let stats = state.db_stats().unwrap();
    assert_eq!(stats.session_count, 3);
    assert_eq!(stats.message_count, 6);
}

#[test]
fn fork_session_clones_history_up_to_target_message_with_fresh_uuids() {
    let mut state = AppState::with_in_memory_db();
    let sid = state.current_session_id.clone();

    let p1 = state.begin_user_turn(&sid, "ターン1".to_string(), vec![]).unwrap();
    let a1_id = p1.assistant_message_id.clone();
    state.finish_assistant_turn(
        &sid,
        a1_id.clone(),
        p1.assistant_parent_id,
        "回答1".to_string(),
        String::new(),
        None,
        vec![],
        vec![],
    );

    let p2 = state.begin_user_turn(&sid, "ターン2".to_string(), vec![]).unwrap();
    state.finish_assistant_turn(
        &sid,
        p2.assistant_message_id,
        p2.assistant_parent_id,
        "回答2".to_string(),
        String::new(),
        None,
        vec![],
        vec![],
    );

    // 古い会話から分けても、新しい会話は作成時刻で「今」として並ぶ
    for node in &mut state.sessions.get_mut(&sid).unwrap().nodes {
        node.created_at = "2020-01-01T00:00:00+00:00".to_string();
    }
    let forked = state.fork_session_from_message(&sid, &a1_id).unwrap();
    let summary = SessionSummary::from(&forked);
    assert!(!summary.updated_at.starts_with("2020-"), "{}", summary.updated_at);
    assert_eq!(
        Rfc3339::parse(&summary.updated_at).unwrap().instant(),
        Rfc3339::parse(&forked.created_at).unwrap().instant()
    );
    assert_ne!(forked.id, sid);
    assert!(forked.title.contains("(Fork)"));
    assert_eq!(forked.messages.len(), 2);
    assert_eq!(forked.messages[0].content, "ターン1");
    assert_eq!(forked.messages[1].content, "回答1");
    assert_ne!(forked.messages[1].id, a1_id);
    assert_eq!(
        forked.messages[1].parent_id.as_deref(),
        Some(forked.messages[0].id.as_str())
    );
}

#[test]
fn temporary_session_is_not_persisted_and_skips_memory_injection() {
    let mut state = AppState::with_in_memory_db();
    let normal_sid = state.current_session_id.clone();

    let mem = state
        .add_memory("回答は常に箇条書きにする".to_string())
        .unwrap();
    assert_eq!(state.list_memories().unwrap().len(), 1);

    // 通常チャットでは長期記憶が system_prompt へ注入される
    let normal_prep = state
        .begin_user_turn(&normal_sid, "通常質問".to_string(), vec![])
        .unwrap();
    assert!(normal_prep.system_prompt.contains("Saved User Memories"));
    assert!(normal_prep
        .system_prompt
        .contains("回答は常に箇条書きにする"));
    state.abort_session(&normal_sid);

    let before_count = state.db_stats().unwrap().session_count;

    // 一時チャットでは長期記憶が注入されず、SQLite にも書き込まれない
    let temp = state.create_temporary_session();
    assert!(temp.temporary);
    let temp_prep = state
        .begin_user_turn(&temp.id, "秘密の質問".to_string(), vec![])
        .unwrap();
    assert!(!temp_prep.system_prompt.contains("Saved User Memories"));
    state.finish_assistant_turn(
        &temp.id,
        temp_prep.assistant_message_id,
        temp_prep.assistant_parent_id,
        "一時回答".to_string(),
        String::new(),
        None,
        vec![],
        vec![],
    );

    let after_count = state.db_stats().unwrap().session_count;
    assert_eq!(before_count, after_count);

    state.delete_memory(&mem.id).unwrap();
    assert!(state.list_memories().unwrap().is_empty());
}

#[test]
fn temporary_session_route_decision_is_not_persisted_to_sqlite() {
    let mut state = AppState::with_in_memory_db();
    let before_sessions = state.db_stats().unwrap().session_count;
    let before_messages = state.db_stats().unwrap().message_count;

    let temp = state.create_temporary_session();
    let prep = state
        .begin_user_turn(&temp.id, "一時チャットでのコード質問".to_string(), vec![])
        .unwrap();
    state.finish_assistant_turn_full(
        &temp.id,
        prep.assistant_message_id,
        prep.assistant_parent_id,
        "fn main() {}".to_string(),
        String::new(),
        None,
        vec![],
        vec![],
        None,
        Some(crate::router::RouteDecision {
            route: crate::router::RouteClass::Code,
            latency_ms: 19,
            applied_overrides: vec!["DRY 0.8".to_string()],
            fallback_reason: None,
        }),
    );

    let view = state.get_session(&temp.id).unwrap();
    assert_eq!(
        view.messages.last().unwrap().route_decision.as_ref().unwrap().route,
        crate::router::RouteClass::Code
    );
    // SQLite にはセッションもメッセージも一切書き込まれていないこと
    assert_eq!(state.db_stats().unwrap().session_count, before_sessions);
    assert_eq!(state.db_stats().unwrap().message_count, before_messages);
}

#[test]
fn regenerate_and_edit_branch_switch_preserve_distinct_route_decisions() {
    let mut state = AppState::with_in_memory_db();
    state.config.router.enabled = true;
    let sid = state.current_session_id.clone();

    // ターン1: 初回回答 (code)
    let p1 = state
        .begin_user_turn(&sid, "Rustの関数を書いて".to_string(), vec![])
        .unwrap();
    let user1_id = p1.assistant_parent_id.clone().unwrap();
    let a1_id = p1.assistant_message_id.clone();
    state.finish_assistant_turn_full(
        &sid,
        a1_id.clone(),
        p1.assistant_parent_id,
        "fn a() {}".to_string(),
        String::new(),
        None,
        vec![],
        vec![],
        None,
        Some(crate::router::RouteDecision {
            route: crate::router::RouteClass::Code,
            latency_ms: 18,
            applied_overrides: vec!["DRY 0.8".to_string()],
            fallback_reason: None,
        }),
    );

    // 再生成: 兄弟 assistant ブランチ2 (agent)
    let p_regen = state.begin_regenerate(&sid).unwrap();
    assert!(p_regen.router_config.enabled);
    assert_eq!(p_regen.last_user_query, "Rustの関数を書いて");
    let a2_id = p_regen.assistant_message_id.clone();
    state.finish_assistant_turn_full(
        &sid,
        a2_id.clone(),
        p_regen.assistant_parent_id,
        "テストを実行しました".to_string(),
        String::new(),
        None,
        vec![],
        vec![],
        None,
        Some(crate::router::RouteDecision {
            route: crate::router::RouteClass::Agent,
            latency_ms: 24,
            applied_overrides: vec!["Agent".to_string()],
            fallback_reason: None,
        }),
    );

    // `< 1/2 >` で a1 と a2 を切り替えた際、それぞれの route_decision が正確に復元される
    let branch1 = state.switch_branch(&sid, &a1_id).unwrap();
    assert_eq!(branch1.messages[1].sibling_count, 2);
    assert_eq!(
        branch1.messages[1].route_decision.as_ref().unwrap().route,
        crate::router::RouteClass::Code
    );

    let branch2 = state.switch_branch(&sid, &a2_id).unwrap();
    assert_eq!(
        branch2.messages[1].route_decision.as_ref().unwrap().route,
        crate::router::RouteClass::Agent
    );

    // 編集して再送信: 新しい user 兄弟ブランチ (rag)
    let p_edit = state
        .begin_edit_and_resend(&sid, &user1_id, "仕様書PDFから上限値を調べて".to_string())
        .unwrap();
    assert_eq!(p_edit.last_user_query, "仕様書PDFから上限値を調べて");
    state.finish_assistant_turn_full(
        &sid,
        p_edit.assistant_message_id,
        p_edit.assistant_parent_id,
        "1500msです".to_string(),
        String::new(),
        None,
        vec![],
        vec![],
        None,
        Some(crate::router::RouteDecision {
            route: crate::router::RouteClass::Rag,
            latency_ms: 20,
            applied_overrides: vec!["RAG".to_string()],
            fallback_reason: None,
        }),
    );

    let edited_view = state.get_session(&sid).unwrap();
    assert_eq!(
        edited_view.messages[1].route_decision.as_ref().unwrap().route,
        crate::router::RouteClass::Rag
    );
}

#[test]
fn export_and_import_session_preserves_route_decision_and_task_progress() {
    let mut state = AppState::with_in_memory_db();
    let sid = state.current_session_id.clone();

    let p = state
        .begin_user_turn(&sid, "プロジェクト構成を調査して".to_string(), vec![])
        .unwrap();
    state.finish_assistant_turn_full(
        &sid,
        p.assistant_message_id,
        p.assistant_parent_id,
        "調査完了しました".to_string(),
        "計画を立てる".to_string(),
        None,
        vec![],
        vec![],
        Some(crate::config::TaskProgress {
            focus: "完了 (2/2 ステップ)".to_string(),
            steps: vec![
                crate::config::PlanStep {
                    title: "ファイル一覧を確認".to_string(),
                    status: crate::config::PlanStepStatus::Done,
                },
                crate::config::PlanStep {
                    title: "結果を要約".to_string(),
                    status: crate::config::PlanStepStatus::Done,
                },
            ],
            auto_generated: true,
        }),
        Some(crate::router::RouteDecision {
            route: crate::router::RouteClass::Agent,
            latency_ms: 23,
            applied_overrides: vec!["Agent".to_string()],
            fallback_reason: None,
        }),
    );

    let exported_json = serde_json::to_string(&state.get_session(&sid).unwrap()).unwrap();
    let deserialized: Session = serde_json::from_str(&exported_json).unwrap();
    let imported = state.import_session(deserialized);

    let assistant_msg = &imported.messages[1];
    assert_eq!(
        assistant_msg.route_decision.as_ref().unwrap().route,
        crate::router::RouteClass::Agent
    );
    assert_eq!(
        assistant_msg.route_decision.as_ref().unwrap().applied_overrides,
        vec!["Agent".to_string()]
    );
    assert_eq!(
        assistant_msg.task_progress.as_ref().unwrap().steps.len(),
        2
    );
}

#[test]
fn compaction_and_file_checkpoint_revert_persist_in_sqlite() {
    let dir = std::env::temp_dir().join(format!(
        "noahs_ark_state_v211_{}",
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(&dir).unwrap();
    let ws = dir.to_str().unwrap().to_string();
    fs::write(dir.join("demo.txt"), "before\n").unwrap();

    let mut state = AppState::with_in_memory_db();
    state.set_workspace_dir(ws.clone()).unwrap();
    let sid = state.current_session_id.clone();

    // Populate 3 full turns (6 messages)
    for i in 1..=3 {
        let p = state
            .begin_user_turn(&sid, format!("Question {}", i), vec![])
            .unwrap();
        let mut tool_calls = vec![];
        if i == 3 {
            let out = crate::tools::write_workspace_file_with_checkpoint(
                &ws,
                "demo.txt",
                "after\n",
                PermissionLevel::AutoReview,
            )
            .unwrap();
            let cp_id = out.checkpoint.id.clone();
            let diff = out.checkpoint.diff.clone();
            state.save_file_checkpoints(vec![out.checkpoint]);
            tool_calls.push(ToolCallRecord {
                id: "tc-1".to_string(),
                name: "write_file".to_string(),
                arguments: "{}".to_string(),
                result: out.summary,
                ok: true,
                diff: Some(diff),
                checkpoint_id: Some(cp_id),
                file_path: Some("demo.txt".to_string()),
                reverted: false,
            });
        }
        state.finish_assistant_turn(
            &sid,
            p.assistant_message_id,
            p.assistant_parent_id,
            format!("Answer {}", i),
            String::new(),
            None,
            vec![],
            tool_calls,
        );
    }

    // Revert checkpoint and verify disk + session ToolCallRecord both update
    let cp_id = state
        .get_session(&sid)
        .unwrap()
        .messages
        .last()
        .unwrap()
        .tool_calls[0]
        .checkpoint_id
        .clone()
        .unwrap();
    assert_eq!(fs::read_to_string(dir.join("demo.txt")).unwrap(), "after\n");
    state.revert_file_checkpoint(&cp_id).unwrap();
    assert_eq!(fs::read_to_string(dir.join("demo.txt")).unwrap(), "before\n");
    assert!(
        state
            .get_session(&sid)
            .unwrap()
            .messages
            .last()
            .unwrap()
            .tool_calls[0]
            .reverted
    );

    // Compact keeping 2 recent messages (1 full user+assistant turn)
    let prep = state.begin_compaction(&sid, 2).unwrap();
    assert_eq!(prep.older_messages.len(), 4);
    let compacted = state
        .apply_compacted_history(
            &sid,
            "- Summary bullet 1".to_string(),
            prep.split_idx,
            prep.expected_leaf_id.as_deref(),
            prep.expected_msg_count,
        )
        .unwrap();
    assert_eq!(compacted.messages.len(), 4); // summary user + ack assistant + Q3 + A3
    assert_eq!(compacted.messages[0].role, "user");
    assert_eq!(compacted.messages[1].role, "assistant");
    assert_eq!(compacted.messages[2].role, "user");
    assert_eq!(compacted.messages[2].content, "Question 3");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rag_disabled_sources_filters_collections_and_individual_files() {
    let mut state = AppState::with_in_memory_db();
    let root = std::env::temp_dir().join(format!("llm_desktop_rag_filter_{}", Uuid::new_v4()));
    let col_a = root.join("proj_alpha");
    let col_b = root.join("proj_beta");
    fs::create_dir_all(&col_a).unwrap();
    fs::create_dir_all(&col_b).unwrap();

    let doc_a = col_a.join("spec.md");
    let doc_b = col_b.join("notes.md");
    fs::write(&doc_a, "QuantumScheduler uses lock-free ring buffers for task dispatch.").unwrap();
    fs::write(&doc_b, "QuantumScheduler fallback queue uses bounded channels.").unwrap();

    state.rag_index_path(col_a.to_str().unwrap()).unwrap();
    state.rag_index_path(col_b.to_str().unwrap()).unwrap();

    // Both collections active initially
    let both = state.rag_search("QuantumScheduler", Some(5)).unwrap();
    assert_eq!(both.len(), 2);

    // Disable entire proj_alpha collection folder (using forward slashes to test normalization)
    let col_a_norm = col_a.to_string_lossy().replace('\\', "/");
    state
        .set_rag_config(RagConfig {
            enabled: true,
            top_k: 5,
            min_score: 0.05,
            disabled_sources: vec![col_a_norm],
        })
        .unwrap();
    let only_b = state.rag_search("QuantumScheduler", Some(5)).unwrap();
    assert_eq!(only_b.len(), 1);
    assert!(only_b[0].doc_name.contains("notes.md"));

    // Disable individual doc_b file too -> 0 hits
    state
        .set_rag_config(RagConfig {
            enabled: true,
            top_k: 5,
            min_score: 0.05,
            disabled_sources: vec![
                col_a.to_string_lossy().to_string(),
                doc_b.to_string_lossy().to_string(),
            ],
        })
        .unwrap();
    let none = state.rag_search("QuantumScheduler", Some(5)).unwrap();
    assert!(none.is_empty());

    // Re-enable all -> 2 hits again
    state
        .set_rag_config(RagConfig {
            enabled: true,
            top_k: 5,
            min_score: 0.05,
            disabled_sources: vec![],
        })
        .unwrap();
    assert_eq!(state.rag_search("QuantumScheduler", Some(5)).unwrap().len(), 2);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn english_ui_localizes_progress_tracker_tool_labels_and_builtin_system_prompts() {
    let mut tracker = crate::stream::ProgressTracker::new_with_lang(2, "en");
    let step_label = crate::tools::summarize_tool_activity_localized(
        "web_search",
        &serde_json::json!({ "query": "tell me about this app" }),
        "en",
    );
    assert_eq!(step_label, "Web search: tell me about this app");
    let idx = tracker.start_auto_step(
        step_label,
        "Searching the web for up-to-date information...".to_string(),
    );
    tracker.finish_auto_step(idx, true);
    tracker.start_answer_if_active();
    tracker.finalize_done();
    let snap = tracker.snapshot().unwrap();
    assert_eq!(snap.focus, "Completed (3/3 steps)");
    assert_eq!(snap.steps[0].title, "Retrieved 2 local RAG sources");
    assert_eq!(snap.steps[1].title, "Web search: tell me about this app");
    assert_eq!(snap.steps[2].title, "Generate response");

    // Switching UI language to English automatically syncs built-in Japanese system prompts
    let mut state = AppState::with_in_memory_db();
    let concise_ja = crate::config::default_prompt_presets()
        .into_iter()
        .find(|p| p.id == "default-concise-ja")
        .unwrap()
        .content;
    state.config.system_prompt = concise_ja;
    let mut ui = state.config.ui.clone();
    ui.language = "en".to_string();
    state.set_ui_preferences(ui).unwrap();
    assert!(state.config.system_prompt.starts_with("Skip preambles and answer concisely"));
}

#[test]
fn external_browser_url_validator_allows_only_safe_http_https() {
    assert_eq!(
        crate::commands::validate_external_browser_url("https://www.facebook.com/").unwrap(),
        "https://www.facebook.com/"
    );
    assert_eq!(
        crate::commands::validate_external_browser_url("http://127.0.0.1:8080/docs").unwrap(),
        "http://127.0.0.1:8080/docs"
    );
    assert!(crate::commands::validate_external_browser_url("javascript:alert(1)").is_err());
    assert!(crate::commands::validate_external_browser_url("file:///C:/Windows/System32/cmd.exe").is_err());
    assert!(crate::commands::validate_external_browser_url("ms-msdt:/id").is_err());
    assert!(crate::commands::validate_external_browser_url("https://example.com/\"bad\"").is_err());
    assert!(crate::commands::validate_external_browser_url("https://example.com/\r\n").is_err());
}

#[test]
fn failed_update_launch_reopens_db_and_keeps_persisting() {
    let dir = std::env::temp_dir().join(format!("noahs_ark_update_fail_{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("llm_desktop.db");

    let sid = {
        let mut state = AppState::with_sqlite(db_path.clone(), None);
        let sid = state.create_session().id;
        state.rename_session(&sid, "before update".to_string()).unwrap();

        // 更新直前の処理で DB が閉じられる
        state.prepare_for_update_exit("v9.9.9-test").unwrap();
        assert!(state.db.is_none());

        // DB が閉じている間に起きた変更（ストリーム完了など）
        state.rename_session(&sid, "changed while closed".to_string()).unwrap();

        // NSIS 起動 / Portable 差し替えが失敗した想定 → 復旧
        state.reopen_db_after_failed_update().unwrap();
        assert!(state.db.is_some());

        // 復旧後の変更も保存されること
        state.config.ui.minimize_to_tray = !state.config.ui.minimize_to_tray;
        state.persist_config();
        sid
    };

    // 再起動相当: ディスクから読み直して両方の変更が残っていること
    let reloaded = AppState::with_sqlite(db_path, None);
    let title = reloaded
        .list_sessions()
        .into_iter()
        .find(|s| s.id == sid)
        .map(|s| s.title);
    assert_eq!(title.as_deref(), Some("changed while closed"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn offline_mode_disables_non_local_auto_router_without_touching_saved_config() {
    let mut state = AppState::with_in_memory_db();
    state.config.router.enabled = true;

    // オンライン: リモートのルーターでもそのまま使う
    state.config.router.api_url = "https://router.example.com/v1".to_string();
    assert!(state.effective_router_config().enabled);

    // 完全オフラインロック: リモートのルーターには発話を送らない
    state.set_offline_mode(true);
    assert!(!state.effective_router_config().enabled);
    let sid = state.current_session_id.clone();
    let prep = state
        .begin_user_turn(&sid, "社外秘の質問".to_string(), vec![])
        .unwrap();
    assert!(!prep.router_config.enabled);
    // 保存済み設定はユーザーの選択のまま（オフライン解除で元に戻る）
    assert!(state.config.router.enabled);

    // オフラインでもローカルのルーターは引き続き利用可能
    state.config.router.api_url = "http://127.0.0.1:1236".to_string();
    assert!(state.effective_router_config().enabled);
}

#[test]
fn fresh_install_requires_language_setup_while_upgraded_db_skips_it() {
    let tmp_dir = std::env::temp_dir().join(format!("noahs_ark_lang_setup_{}", Uuid::new_v4()));
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let db_path = tmp_dir.join("fresh.db");

    // 1) 新規インストール初回起動: language_configured == false で言語選択画面を表示
    {
        let state = AppState::with_sqlite(db_path.clone(), None);
        assert!(!state.config.ui.language_configured);
    }

    // 2) 未選択のまま一旦閉じても再起動時に再度言語選択画面を表示
    {
        let mut state = AppState::with_sqlite(db_path.clone(), None);
        assert!(!state.config.ui.language_configured);

        // ユーザーが English を選択して確定
        let mut ui = state.config.ui.clone();
        ui.language = "en".to_string();
        ui.language_configured = true;
        state.set_ui_preferences(ui).unwrap();
    }

    // 3) 確定後の再起動では language_configured == true かつ英語設定・英語組込プロンプトが永続化される
    {
        let reloaded = AppState::with_sqlite(db_path.clone(), None);
        assert!(reloaded.config.ui.language_configured);
        assert_eq!(reloaded.config.ui.language, "en");
        assert!(reloaded.config.system_prompt.contains("concisely"));
    }

    // 4) v3.2.6 以前の既存ユーザー DB（languageConfigured キーが存在しない JSON）は自動的に true 扱い
    let legacy_db_path = tmp_dir.join("legacy_v326.db");
    {
        let db = crate::db::Database::open(&legacy_db_path).unwrap();
        let mut raw_val = serde_json::to_value(crate::config::AppConfig::default()).unwrap();
        if let Some(ui_obj) = raw_val.get_mut("ui").and_then(|v| v.as_object_mut()) {
            ui_obj.remove("languageConfigured");
            ui_obj.insert("language".to_string(), serde_json::json!("ja"));
        }
        let parsed: crate::config::AppConfig = serde_json::from_value(raw_val).unwrap();
        assert!(parsed.ui.language_configured);
        db.save_config(&parsed).unwrap();
    }
    {
        let upgraded = AppState::with_sqlite(legacy_db_path, None);
        assert!(upgraded.config.ui.language_configured);
    }

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn session_summary_updated_at_tracks_latest_message() {
    let mut state = AppState::with_in_memory_db();
    let sid = state.current_session_id.clone();
    let summary = |state: &AppState| {
        state
            .list_sessions()
            .into_iter()
            .find(|s| s.id == sid)
            .unwrap()
    };

    // メッセージがまだ無いときは作成時刻を返す
    let fresh = summary(&state);
    assert_eq!(fresh.updated_at, fresh.created_at);

    state
        .begin_user_turn(&sid, "質問".to_string(), vec![])
        .unwrap();
    {
        let session = state.sessions.get_mut(&sid).unwrap();
        session.created_at = "2020-01-01T00:00:00Z".to_string();
        for (i, m) in session
            .nodes
            .iter_mut()
            .chain(session.messages.iter_mut())
            .enumerate()
        {
            m.created_at = if i == 0 {
                "not a timestamp".to_string()
            } else {
                "2026-12-01T09:30:00+09:00".to_string()
            };
        }
    }
    // 読めない時刻は無視し、一番新しいメッセージの時刻を元の表記のまま返す
    assert_eq!(summary(&state).updated_at, "2026-12-01T09:30:00+09:00");
}

#[test]
fn import_replaces_future_or_unreadable_timestamps_and_caps_reasoning() {
    let mut state = AppState::with_in_memory_db();
    let sid = state.current_session_id.clone();
    state.begin_user_turn(&sid, "質問".to_string(), vec![]).unwrap();
    let mut exported = state.get_session(&sid).unwrap();
    exported.created_at = "9999-12-31T23:59:59Z".to_string();
    exported.nodes[0].created_at = "not a date".to_string();
    exported.nodes[0].reasoning = Some("x".repeat(600 * 1024));

    let before = jiff::Timestamp::now();
    let imported = state.import_session(exported);
    let limit = before + jiff::SignedDuration::from_mins(2);
    for raw in [&imported.created_at, &imported.messages[0].created_at] {
        let parsed = Rfc3339::parse(raw).unwrap().instant();
        assert!(parsed <= limit, "{raw}");
    }
    // 一覧の並びに使う時刻も未来にならない
    let summary = SessionSummary::from(&imported);
    assert!(Rfc3339::parse(&summary.updated_at).unwrap().instant() <= limit);
    assert_eq!(imported.messages[0].reasoning.as_ref().unwrap().len(), 512 * 1024);
}

/// v3.2.13 以前（chrono）が SQLite に書いた時刻をそのまま読めて、一覧用の時刻も同じ文字列で返すこと。
#[test]
fn chats_saved_with_chrono_timestamps_load_unchanged() {
    let mut state = AppState::with_in_memory_db();
    let sid = state.current_session_id.clone();
    state.begin_user_turn(&sid, "質問".to_string(), vec![]).unwrap();
    let mut session = state.get_session(&sid).unwrap();
    // chrono の Utc::now().to_rfc3339() が Windows で書いた形（100ns 単位でナノ秒 9 桁、+00:00）
    session.created_at = "2026-12-16T08:41:07.123456700+00:00".to_string();
    // 取り込んだ会話はオフセット付きのまま保存されてきた（UTC で 08:42:11.5、作成時刻より新しい）
    session.nodes[0].created_at = "2026-12-16T17:42:11.500+09:00".to_string();

    let mut db = crate::db::Database::open_in_memory().unwrap();
    db.upsert_session(&session).unwrap();
    let (loaded, _) = db.load_all_sessions().unwrap();
    let loaded = &loaded[0];
    assert_eq!(loaded.created_at, "2026-12-16T08:41:07.123456700+00:00");
    assert_eq!(loaded.nodes[0].created_at, "2026-12-16T17:42:11.500+09:00");

    // 一覧の更新時刻は一番新しいメッセージの時刻を、元のオフセットのまま返す
    let summary = SessionSummary::from(loaded);
    assert_eq!(summary.updated_at, "2026-12-16T17:42:11.500+09:00");
    assert_eq!(summary.created_at, "2026-12-16T08:41:07.123456700+00:00");
}
