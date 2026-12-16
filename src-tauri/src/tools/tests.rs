use super::*;
use std::fs;

#[test]
fn workspace_path_sandbox_blocks_traversal_outside_root() {
    let dir = std::env::temp_dir().join(format!("llm_ws_test_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("hello.txt"), "safe content").unwrap();

    let ws = dir.to_str().unwrap();
    assert_eq!(read_workspace_file(ws, "hello.txt").unwrap(), "safe content");
    assert!(resolve_safe_workspace_path(ws, "../../Windows/System32", false).is_err());
    assert!(write_workspace_file(ws, "../escape.txt", "bad", PermissionLevel::AllowAll).is_err());
    assert!(write_workspace_file(ws, "ok.txt", "blocked", PermissionLevel::Off).is_err());
    assert!(write_workspace_file(ws, "ok.txt", "allowed", PermissionLevel::AutoReview).is_ok());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ddg_html_parser_extracts_title_url_and_snippet() {
    let sample = r#"
      <div class="result">
        <a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fdocs&amp;rut=1">Example &amp; Docs</a>
        <a class="result__snippet">Fast <b>local</b> LLM guide.</a>
      </div>
    "#;
    let hits = parse_ddg_html(sample, 5);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].title, "Example & Docs");
    assert_eq!(hits[0].url, "https://example.com/docs");
    assert_eq!(hits[0].snippet, "Fast local LLM guide.");
}

#[test]
fn cap_tool_output_for_context_respects_n_ctx_and_utf8_boundaries() {
    let large_jp = "あいうえおRust関数実装\n".repeat(800); // ~11,200 chars

    // 小さい n_ctx (1024) では UTF-8 文字境界を壊さず安全に切詰めマーカーを付与する
    let clipped_small = cap_tool_output_for_context(&large_jp, 1024, 600);
    assert!(clipped_small.contains("[TRUNCATED_TO_FIT_CONTEXT:"));
    assert!(clipped_small.contains("n_ctx=1024"));
    assert!(clipped_small.chars().count() < 2000);

    // 大きい n_ctx (32768) では 11,200 文字のファイルも無欠損でそのまま通す
    let intact_large = cap_tool_output_for_context(&large_jp, 32768, 1000);
    assert_eq!(intact_large, large_jp);
    assert!(!intact_large.contains("[TRUNCATED_TO_FIT_CONTEXT:"));
}

#[test]
fn write_checkpoint_builds_unified_diff_and_reverts_modified_and_new_files() {
    let dir = std::env::temp_dir().join(format!(
        "noahs_ark_cp_test_{}",
        uuid::Uuid::new_v4()
    ));
    let other_dir = std::env::temp_dir().join(format!(
        "noahs_ark_cp_other_{}",
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir_all(&other_dir).unwrap();

    let ws = dir.to_str().unwrap();
    let other_ws = other_dir.to_str().unwrap();
    fs::write(dir.join("app.ts"), "line1\noldValue\nline3\n").unwrap();

    // 1. Modify existing file and verify unified diff + cross-workspace guard + restore
    let mod_out = write_workspace_file_with_checkpoint(
        ws,
        "app.ts",
        "line1\nnewValue\nline3\n",
        PermissionLevel::AutoReview,
    )
    .unwrap();
    assert!(mod_out.checkpoint.existed_before);
    assert!(mod_out.checkpoint.diff.contains("--- a/app.ts"));
    assert!(mod_out.checkpoint.diff.contains("-oldValue"));
    assert!(mod_out.checkpoint.diff.contains("+newValue"));
    assert_eq!(fs::read_to_string(dir.join("app.ts")).unwrap(), "line1\nnewValue\nline3\n");

    // Cross-workspace revert must fail
    assert!(
        revert_workspace_checkpoint(&mod_out.checkpoint, other_ws, PermissionLevel::AutoReview)
            .is_err()
    );

    // Legitimate revert restores exact original content
    revert_workspace_checkpoint(&mod_out.checkpoint, ws, PermissionLevel::AutoReview).unwrap();
    assert_eq!(fs::read_to_string(dir.join("app.ts")).unwrap(), "line1\noldValue\nline3\n");

    // 2. Create brand new file and verify revert deletes it cleanly
    let new_out = write_workspace_file_with_checkpoint(
        ws,
        "created.txt",
        "brand new\n",
        PermissionLevel::AutoReview,
    )
    .unwrap();
    assert!(!new_out.checkpoint.existed_before);
    assert!(dir.join("created.txt").is_file());
    revert_workspace_checkpoint(&new_out.checkpoint, ws, PermissionLevel::AutoReview).unwrap();
    assert!(!dir.join("created.txt").exists());

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&other_dir);
}

#[test]
fn autoreview_blocks_build_manifests_gitattributes_hooks_and_executable_scripts() {
    let dir = std::env::temp_dir().join(format!("noahs_ark_h2_test_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    let ws = dir.to_str().unwrap();

    for protected in [
        "package.json",
        "apps/web/package.json",
        "Cargo.toml",
        "pyproject.toml",
        "setup.py",
        "conftest.py",
        "Makefile",
        "justfile",
        ".gitattributes",
        ".envrc",
        "vite.config.ts",
        ".husky/pre-commit",
        ".githooks/post-checkout",
        "scripts/deploy.ps1",
        "run.bat",
        "hook.cmd",
        "bootstrap.sh",
    ] {
        let err = write_workspace_file(ws, protected, "pwned", PermissionLevel::AutoReview)
            .expect_err(&format!("AutoReview must block {}", protected));
        assert!(err.contains("[SECURITY_BLOCKED]"), "{}", err);
    }

    // Normal source files remain writable under AutoReview, and AllowAll still allows explicit package.json edits
    assert!(write_workspace_file(ws, "src/index.ts", "export const x = 1;\n", PermissionLevel::AutoReview).is_ok());
    assert!(write_workspace_file(ws, "package.json", "{\"name\":\"ok\"}\n", PermissionLevel::AllowAll).is_ok());

    let _ = fs::remove_dir_all(&dir);
}
