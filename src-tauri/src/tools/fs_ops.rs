use super::security::{
    check_protected_write_target, is_sensitive_secret_path, is_symlink_or_junction,
    read_bounded_bytes, resolve_safe_workspace_path, IGNORED_DIRS, MAX_LIST_FILES, MAX_READ_BYTES,
    MAX_SEARCH_MATCHES, MAX_WALK_DEPTH, MAX_WRITE_BYTES,
};
use crate::config::{FileCheckpoint, PermissionLevel};
use std::fs;

/// List non-sensitive relative file paths inside the workspace (used by `@` mentions and agent tools).
pub fn list_workspace_files(workspace_dir: &str) -> Result<Vec<String>, String> {
    let root = resolve_safe_workspace_path(workspace_dir, "", false)?;
    let mut results = Vec::new();
    let mut stack = vec![(root.clone(), 0usize)];

    while let Some((dir, depth)) = stack.pop() {
        if depth > MAX_WALK_DEPTH || results.len() >= MAX_LIST_FILES {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if ft.is_symlink() || is_symlink_or_junction(&path) {
                continue;
            }
            if ft.is_dir() {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !IGNORED_DIRS.contains(&name) && name != ".ssh" {
                    stack.push((path, depth + 1));
                }
            } else if ft.is_file() {
                if let Ok(rel) = path.strip_prefix(&root) {
                    if is_sensitive_secret_path(rel) {
                        continue;
                    }
                    results.push(rel.to_string_lossy().replace('\\', "/"));
                    if results.len() >= MAX_LIST_FILES {
                        break;
                    }
                }
            }
        }
    }

    results.sort();
    Ok(results)
}

/// Safely read a workspace file up to 64KB without OOM risk, blocking secret/credential files.
pub fn read_workspace_file(workspace_dir: &str, path: &str) -> Result<String, String> {
    let canon_root = resolve_safe_workspace_path(workspace_dir, "", false)?;
    let safe_path = resolve_safe_workspace_path(workspace_dir, path, false)?;
    if !safe_path.is_file() {
        return Err(format!("[INVALID_PATH] Not a regular file: {}", path));
    }
    let rel = safe_path.strip_prefix(&canon_root).unwrap_or(&safe_path);
    if is_sensitive_secret_path(rel) {
        return Err(format!(
            "[SECURITY_BLOCKED] Reading sensitive secret/credential file '{}' is prohibited.",
            rel.to_string_lossy()
        ));
    }
    let (bytes, total_len, truncated) = read_bounded_bytes(&safe_path, MAX_READ_BYTES)?;
    if !truncated {
        Ok(String::from_utf8_lossy(&bytes).to_string())
    } else {
        Ok(format!(
            "{}\n\n... [TRUNCATED: file exceeded 64KB limit, total {} bytes]",
            String::from_utf8_lossy(&bytes),
            total_len
        ))
    }
}

/// マルチハンク対応の Unified Diff を純粋 Rust で生成する
/// （前後一致トリム＋LCS 上限付き、離れた 2 箇所の編集も独立ハンク `@@` に分離して欠落を防止）
pub fn build_unified_diff(
    rel_path: &str,
    old_text: &str,
    new_text: &str,
    max_diff_lines: usize,
) -> String {
    #[derive(Clone, Copy)]
    enum DiffOp<'a> {
        Equal(&'a str, usize, usize),
        Del(&'a str, usize),
        Add(&'a str, usize),
    }

    let old_norm = old_text.replace("\r\n", "\n");
    let new_norm = new_text.replace("\r\n", "\n");
    let old_lines: Vec<&str> = if old_norm.is_empty() {
        Vec::new()
    } else {
        old_norm.split('\n').collect()
    };
    let new_lines: Vec<&str> = if new_norm.is_empty() {
        Vec::new()
    } else {
        new_norm.split('\n').collect()
    };

    let mut out = Vec::new();
    out.push(format!("--- a/{}", rel_path));
    out.push(format!("+++ b/{}", rel_path));

    let mut prefix = 0usize;
    let min_len = old_lines.len().min(new_lines.len());
    while prefix < min_len && old_lines[prefix] == new_lines[prefix] {
        prefix += 1;
    }

    let mut suffix = 0usize;
    while suffix < (old_lines.len() - prefix)
        && suffix < (new_lines.len() - prefix)
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    if prefix == old_lines.len() && prefix == new_lines.len() {
        out.push("(no changes)".to_string());
        return out.join("\n");
    }

    let old_mid_end = old_lines.len() - suffix;
    let new_mid_end = new_lines.len() - suffix;

    // 変更前後の最大 3 行だけ残したフラット DiffOp 列を構築
    const CTX: usize = 3;
    let keep_prefix_start = prefix.saturating_sub(CTX);
    let keep_suffix_len = suffix.min(CTX);

    let mut ops: Vec<DiffOp<'_>> = Vec::new();
    for (idx, line) in old_lines
        .iter()
        .enumerate()
        .take(prefix)
        .skip(keep_prefix_start)
    {
        ops.push(DiffOp::Equal(line, idx + 1, idx + 1));
    }

    let old_mid = &old_lines[prefix..old_mid_end];
    let new_mid = &new_lines[prefix..new_mid_end];
    let cells = old_mid.len().saturating_mul(new_mid.len());

    if cells <= 1_500_000 && !old_mid.is_empty() && !new_mid.is_empty() {
        let m = old_mid.len();
        let n = new_mid.len();
        let mut dp = vec![vec![0u32; n + 1]; m + 1];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                if old_mid[i] == new_mid[j] {
                    dp[i][j] = dp[i + 1][j + 1] + 1;
                } else {
                    dp[i][j] = dp[i + 1][j].max(dp[i][j + 1]);
                }
            }
        }
        let mut i = 0usize;
        let mut j = 0usize;
        while i < m && j < n {
            if old_mid[i] == new_mid[j] {
                ops.push(DiffOp::Equal(old_mid[i], prefix + i + 1, prefix + j + 1));
                i += 1;
                j += 1;
            } else if dp[i + 1][j] >= dp[i][j + 1] {
                ops.push(DiffOp::Del(old_mid[i], prefix + i + 1));
                i += 1;
            } else {
                ops.push(DiffOp::Add(new_mid[j], prefix + j + 1));
                j += 1;
            }
        }
        while i < m {
            ops.push(DiffOp::Del(old_mid[i], prefix + i + 1));
            i += 1;
        }
        while j < n {
            ops.push(DiffOp::Add(new_mid[j], prefix + j + 1));
            j += 1;
        }
    } else {
        for (i, line) in old_mid.iter().enumerate() {
            ops.push(DiffOp::Del(line, prefix + i + 1));
        }
        for (j, line) in new_mid.iter().enumerate() {
            ops.push(DiffOp::Add(line, prefix + j + 1));
        }
    }

    for k in 0..keep_suffix_len {
        ops.push(DiffOp::Equal(
            old_lines[old_mid_end + k],
            old_mid_end + k + 1,
            new_mid_end + k + 1,
        ));
    }

    // 変更行インデックス群を 2*CTX 行超の未変更ギャップでマルチハンク分割
    let change_indices: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter_map(|(idx, op)| match op {
            DiffOp::Equal(_, _, _) => None,
            _ => Some(idx),
        })
        .collect();

    let mut hunk_ranges: Vec<(usize, usize)> = Vec::new();
    for ch_idx in change_indices {
        let start = ch_idx.saturating_sub(CTX);
        let end = (ch_idx + CTX + 1).min(ops.len());
        if let Some(last) = hunk_ranges.last_mut() {
            if start <= last.1 {
                last.1 = last.1.max(end);
                continue;
            }
        }
        hunk_ranges.push((start, end));
    }

    let mut body: Vec<String> = Vec::new();
    for (h_start, h_end) in hunk_ranges {
        let slice = &ops[h_start..h_end];
        let old_start = slice
            .iter()
            .find_map(|op| match *op {
                DiffOp::Equal(_, ol, _) | DiffOp::Del(_, ol) => Some(ol),
                DiffOp::Add(_, _) => None,
            })
            .unwrap_or(prefix + 1);
        let new_start = slice
            .iter()
            .find_map(|op| match *op {
                DiffOp::Equal(_, _, nl) | DiffOp::Add(_, nl) => Some(nl),
                DiffOp::Del(_, _) => None,
            })
            .unwrap_or(prefix + 1);
        let old_len = slice
            .iter()
            .filter(|op| matches!(op, DiffOp::Equal(_, _, _) | DiffOp::Del(_, _)))
            .count();
        let new_len = slice
            .iter()
            .filter(|op| matches!(op, DiffOp::Equal(_, _, _) | DiffOp::Add(_, _)))
            .count();

        body.push(format!(
            "@@ -{},{} +{},{} @@",
            old_start, old_len, new_start, new_len
        ));
        for op in slice {
            match *op {
                DiffOp::Equal(line, _, _) => body.push(format!(" {}", line)),
                DiffOp::Del(line, _) => body.push(format!("-{}", line)),
                DiffOp::Add(line, _) => body.push(format!("+{}", line)),
            }
        }
    }

    let cap = max_diff_lines.max(10);
    if body.len() > cap {
        let omitted = body.len() - cap;
        out.extend(body.into_iter().take(cap));
        out.push(format!("... (+{} more diff lines omitted)", omitted));
    } else {
        out.extend(body);
    }

    out.join("\n")
}

/// `write_workspace_file_with_checkpoint` の実行結果
#[derive(Debug, Clone)]
pub struct WriteFileOutcome {
    pub summary: String,
    pub checkpoint: FileCheckpoint,
}

/// Safely write a workspace file enforcing permission policy, sandbox boundary, and protected targets,
/// returning both a summary and a pre-write checkpoint + unified diff for 1-click revert.
pub fn write_workspace_file_with_checkpoint(
    workspace_dir: &str,
    path: &str,
    content: &str,
    permission: PermissionLevel,
) -> Result<WriteFileOutcome, String> {
    if !matches!(
        permission,
        PermissionLevel::AutoReview | PermissionLevel::AllowAll
    ) {
        return Err(
            "[PERMISSION_DENIED] Automated file writes are blocked under Off/Ask permission policy (requires AutoReview or AllowAll)."
                .to_string(),
        );
    }
    let req_trimmed = path.trim();
    if req_trimmed.is_empty() || req_trimmed == "." || req_trimmed == ".." {
        return Err("[INVALID_PATH] Target file path must not be empty or relative root.".to_string());
    }
    if content.len() > MAX_WRITE_BYTES {
        return Err("[LIMIT_EXCEEDED] Write content exceeds 512KB limit.".to_string());
    }
    let canon_root = resolve_safe_workspace_path(workspace_dir, "", false)?;
    let safe_path = resolve_safe_workspace_path(workspace_dir, req_trimmed, true)?;
    if safe_path == canon_root || safe_path.is_dir() {
        return Err("[INVALID_PATH] Cannot overwrite a directory path.".to_string());
    }
    check_protected_write_target(&safe_path, &canon_root, permission)?;
    if let Some(parent) = safe_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("[IO_ERROR] Failed to create parent directory: {}", e))?;
        let canon_parent = fs::canonicalize(parent)
            .map_err(|e| format!("[IO_ERROR] Failed to verify parent directory: {}", e))?;
        if !canon_parent.starts_with(&canon_root) {
            return Err(
                "[SECURITY_BLOCKED] Target parent escapes the active workspace boundary."
                    .to_string(),
            );
        }
    }
    if is_symlink_or_junction(&safe_path) {
        return Err(
            "[SECURITY_BLOCKED] Direct write to a symlink or junction target is prohibited."
                .to_string(),
        );
    }

    let existed_before = safe_path.is_file();
    let previous_content = if existed_before {
        match read_bounded_bytes(&safe_path, MAX_WRITE_BYTES) {
            Ok((bytes, _, truncated)) if !truncated => String::from_utf8(bytes).ok(),
            _ => None,
        }
    } else {
        None
    };

    let rel_path = safe_path
        .strip_prefix(&canon_root)
        .unwrap_or(&safe_path)
        .to_string_lossy()
        .replace('\\', "/");

    let diff = if existed_before && previous_content.is_none() {
        format!(
            "--- a/{} (previous file was binary or exceeded 512KB; snapshot omitted)\n+++ b/{}\n(overwrote with {} bytes)",
            rel_path,
            rel_path,
            content.len()
        )
    } else {
        build_unified_diff(
            &rel_path,
            previous_content.as_deref().unwrap_or(""),
            content,
            180,
        )
    };

    fs::write(&safe_path, content)
        .map_err(|e| format!("[IO_ERROR] Failed to write file: {}", e))?;

    let checkpoint = FileCheckpoint {
        id: uuid::Uuid::new_v4().to_string(),
        workspace_dir: canon_root.to_string_lossy().to_string(),
        relative_path: rel_path.clone(),
        existed_before,
        previous_content,
        diff,
        reverted: false,
        created_at: chrono::Utc::now().to_rfc3339(),
    };

    Ok(WriteFileOutcome {
        summary: format!("Wrote {} bytes to {}", content.len(), path),
        checkpoint,
    })
}

/// Safely write a workspace file enforcing permission policy, sandbox boundary, and protected targets.
pub fn write_workspace_file(
    workspace_dir: &str,
    path: &str,
    content: &str,
    permission: PermissionLevel,
) -> Result<String, String> {
    write_workspace_file_with_checkpoint(workspace_dir, path, content, permission)
        .map(|outcome| outcome.summary)
}

/// 保存済み `FileCheckpoint` から対象ファイルを安全に元へ復元（または新規作成ファイルを削除）する
pub fn revert_workspace_checkpoint(
    checkpoint: &FileCheckpoint,
    active_workspace_dir: &str,
    permission: PermissionLevel,
) -> Result<String, String> {
    if checkpoint.reverted {
        return Err("This file checkpoint has already been reverted.".to_string());
    }
    let active_root = resolve_safe_workspace_path(active_workspace_dir, "", false)?;
    let cp_root = resolve_safe_workspace_path(&checkpoint.workspace_dir, "", false)?;
    if active_root != cp_root {
        return Err(
            "[SECURITY_BLOCKED] Checkpoint belongs to a different workspace directory."
                .to_string(),
        );
    }

    let safe_path =
        resolve_safe_workspace_path(&checkpoint.workspace_dir, &checkpoint.relative_path, true)?;
    if safe_path == cp_root || safe_path.is_dir() {
        return Err("[INVALID_PATH] Invalid checkpoint target path.".to_string());
    }
    let effective_perm = if permission == PermissionLevel::AllowAll {
        PermissionLevel::AllowAll
    } else {
        PermissionLevel::AutoReview
    };
    check_protected_write_target(&safe_path, &cp_root, effective_perm)?;
    if is_symlink_or_junction(&safe_path) {
        return Err(
            "[SECURITY_BLOCKED] Reverting through a symlink or junction is prohibited.".to_string(),
        );
    }

    if checkpoint.existed_before {
        let Some(ref prev) = checkpoint.previous_content else {
            return Err(
                "Previous file content was not captured (file exceeded 512KB or was binary)."
                    .to_string(),
            );
        };
        if let Some(parent) = safe_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("[IO_ERROR] Failed to recreate parent directory: {}", e))?;
        }
        fs::write(&safe_path, prev)
            .map_err(|e| format!("[IO_ERROR] Failed to restore previous file content: {}", e))?;
        Ok(format!(
            "Restored {} ({} bytes)",
            checkpoint.relative_path,
            prev.len()
        ))
    } else {
        if safe_path.is_file() {
            fs::remove_file(&safe_path)
                .map_err(|e| format!("[IO_ERROR] Failed to remove created file: {}", e))?;
        }
        Ok(format!("Removed created file {}", checkpoint.relative_path))
    }
}

/// Fast case-insensitive text search across non-sensitive workspace files.
pub fn search_workspace_text(workspace_dir: &str, query: &str) -> Result<String, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("[INVALID_ARGUMENT] Search query must not be empty.".to_string());
    }
    let q_lower = q.to_lowercase();
    let root = resolve_safe_workspace_path(workspace_dir, "", false)?;
    let files = list_workspace_files(workspace_dir)?;
    let mut matches = Vec::new();

    for rel in files {
        if matches.len() >= MAX_SEARCH_MATCHES {
            break;
        }
        let full = root.join(&rel);
        let Ok(meta) = fs::metadata(&full) else {
            continue;
        };
        if meta.len() > 256 * 1024 {
            continue;
        }
        let Ok(text) = fs::read_to_string(&full) else {
            continue;
        };
        for (idx, line) in text.lines().enumerate() {
            if line.to_lowercase().contains(&q_lower) {
                let clipped: String = line.trim().chars().take(160).collect();
                matches.push(format!("{}:{}: {}", rel, idx + 1, clipped));
                if matches.len() >= MAX_SEARCH_MATCHES {
                    break;
                }
            }
        }
    }

    if matches.is_empty() {
        Ok(format!("No matches found for '{}'", q))
    } else {
        Ok(matches.join("\n"))
    }
}

/// ワークスペース直下の `AGENTS.md` / `CLAUDE.md`（プロジェクトルールファイル）を安全に自動読込する（シンボリックリンク脱出・巨大ファイル OOM 防止）
pub fn load_workspace_instruction_file(workspace_dir: &str) -> Option<(String, String)> {
    let ws = workspace_dir.trim();
    if ws.is_empty() {
        return None;
    }
    for candidate in ["AGENTS.md", "CLAUDE.md", ".cursorrules"] {
        let Ok(safe_path) = resolve_safe_workspace_path(ws, candidate, false) else {
            continue;
        };
        if !safe_path.is_file() {
            continue;
        }
        if let Ok((bytes, _, _)) = read_bounded_bytes(&safe_path, MAX_READ_BYTES) {
            let text = String::from_utf8_lossy(&bytes);
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                let bounded: String = trimmed.chars().take(12_000).collect();
                return Some((candidate.to_string(), bounded));
            }
        }
    }
    None
}
