use crate::config::PermissionLevel;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub(super) const MAX_READ_BYTES: usize = 64 * 1024;
pub(super) const MAX_WRITE_BYTES: usize = 512 * 1024;
pub(super) const MAX_WEB_HTML_BYTES: usize = 2 * 1024 * 1024;
pub(super) const MAX_LIST_FILES: usize = 500;
pub(super) const MAX_SEARCH_MATCHES: usize = 40;
pub(super) const MAX_WALK_DEPTH: usize = 12;

const WINDOWS_RESERVED_DEVICES: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

fn normalize_win32_segment(seg: &str) -> String {
    seg.trim().trim_end_matches(['.', ' ']).to_lowercase()
}

/// Neutralize XML delimiter tags inside untrusted prompt-injected text so content cannot break out of boundary blocks.
pub(crate) fn neutralize_xml_delimiter(input: &str, tag_name: &str) -> String {
    let lower_tag = tag_name.to_ascii_lowercase();
    let open_pat = format!("<{}", lower_tag);
    let close_pat = format!("</{}", lower_tag);
    let lower = input.to_ascii_lowercase();
    if !lower.contains(&open_pat) && !lower.contains(&close_pat) {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len() + 16);
    let bytes = input.as_bytes();
    let lower_bytes = lower.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if lower_bytes[i..].starts_with(close_pat.as_bytes()) {
            out.push_str("&lt;/");
            out.push_str(tag_name);
            i += close_pat.len();
        } else if lower_bytes[i..].starts_with(open_pat.as_bytes()) {
            out.push_str("&lt;");
            out.push_str(tag_name);
            i += open_pat.len();
        } else if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

pub(crate) fn sanitize_xml_attr(input: &str) -> String {
    input
        .chars()
        .filter(|&c| !matches!(c, '\r' | '\n' | '\0'))
        .map(|c| match c {
            '"' => '\'',
            '<' => '(',
            '>' => ')',
            _ => c,
        })
        .collect()
}

fn validate_requested_path_str(req: &str) -> Result<(), String> {
    if req.contains('\0') {
        return Err("[SECURITY_BLOCKED] Path must not contain NUL bytes.".to_string());
    }
    for (idx, segment) in req.split(['/', '\\']).enumerate() {
        if segment.is_empty() {
            continue;
        }
        // Reject Win32 trailing dots/spaces (e.g. "AGENTS.md." or ".env ") which NTFS silently strips
        if segment != "."
            && segment != ".."
            && (segment.ends_with('.') || segment.ends_with(' '))
        {
            return Err(format!(
                "[SECURITY_BLOCKED] Path segment '{}' must not end with a trailing dot or space.",
                segment
            ));
        }
        let trimmed = segment.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Reject Windows NTFS Alternate Data Streams (file.txt:stream); allow only leading drive letter (C:)
        let is_drive_prefix = idx == 0
            && trimmed.len() == 2
            && trimmed.as_bytes()[0].is_ascii_alphabetic()
            && trimmed.as_bytes()[1] == b':';
        if !is_drive_prefix && trimmed.contains(':') {
            return Err(format!(
                "[SECURITY_BLOCKED] NTFS alternate data stream or colon in path segment '{}' is prohibited.",
                trimmed
            ));
        }
        // Reject Windows reserved DOS device names (CON, NUL, PRN, AUX, COM1..9, LPT1..9) with or without extension
        let stem = trimmed.split('.').next().unwrap_or("").to_lowercase();
        if WINDOWS_RESERVED_DEVICES.contains(&stem.as_str()) {
            return Err(format!(
                "[SECURITY_BLOCKED] OS reserved device name '{}' is prohibited.",
                trimmed
            ));
        }
    }
    Ok(())
}

/// Returns true if a relative workspace path targets a secret/credential file that agent read/search tools must not expose.
pub(crate) fn is_sensitive_secret_path(rel: &Path) -> bool {
    let components: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(normalize_win32_segment(&s.to_string_lossy())),
            _ => None,
        })
        .collect();
    if components.iter().any(|c| c == ".git" || c == ".ssh") {
        return true;
    }
    let file_name = components.last().map(String::as_str).unwrap_or("");
    if file_name == ".env"
        || file_name.starts_with(".env.")
        || matches!(
            file_name,
            "id_rsa"
                | "id_ed25519"
                | "id_ecdsa"
                | "id_dsa"
                | ".npmrc"
                | ".netrc"
                | "_netrc"
                | ".pypirc"
                | "credentials.json"
                | "secrets.json"
                | "service-account.json"
        )
    {
        return true;
    }
    matches!(
        Path::new(file_name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or(""),
        "pem" | "key" | "p12" | "pfx" | "kdbx"
    )
}

pub(super) fn check_protected_write_target(
    path: &Path,
    canon_root: &Path,
    permission: PermissionLevel,
) -> Result<(), String> {
    let rel = path.strip_prefix(canon_root).unwrap_or(path);
    let components: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(normalize_win32_segment(&s.to_string_lossy())),
            _ => None,
        })
        .collect();

    if components.iter().any(|c| c == ".git") {
        return Err(
            "[SECURITY_BLOCKED] Automated writes inside .git directory are prohibited.".to_string(),
        );
    }

    let file_name = components.last().map(String::as_str).unwrap_or("");
    if file_name == ".env" || file_name.starts_with(".env.") {
        return Err(
            "[SECURITY_BLOCKED] Automated writes to .env secret files are prohibited.".to_string(),
        );
    }

    // Under AutoReview, block writes to IDE/build/package auto-exec configs, git hooks/filters, scripts, and instruction backdoor targets
    if permission == PermissionLevel::AutoReview {
        let blocked_dir = components.iter().any(|c| {
            matches!(
                c.as_str(),
                ".vscode" | ".idea" | ".cargo" | ".github" | ".ssh" | ".husky" | ".githooks"
            )
        });
        let blocked_script_ext = [
            ".ps1", ".psm1", ".psd1", ".bat", ".cmd", ".vbs", ".wsf", ".hta", ".sh",
        ]
        .iter()
        .any(|ext| file_name.ends_with(ext));
        let blocked_file = blocked_script_ext
            || matches!(
                file_name,
                "agents.md"
                    | "claude.md"
                    | ".cursorrules"
                    | "build.rs"
                    | "package.json"
                    | "cargo.toml"
                    | "pyproject.toml"
                    | "setup.py"
                    | "conftest.py"
                    | "makefile"
                    | "justfile"
                    | "tsconfig.json"
                    | "vite.config.ts"
                    | "vite.config.js"
                    | "vite.config.mjs"
                    | ".npmrc"
                    | ".yarnrc"
                    | ".yarnrc.yml"
                    | ".gitmodules"
                    | ".gitattributes"
                    | ".envrc"
                    | ".bashrc"
                    | ".zshrc"
                    | ".profile"
                    | ".gitconfig"
            );
        if blocked_dir || blocked_file {
            return Err(format!(
                "[SECURITY_BLOCKED] AutoReview prohibits automated modification of protected config/instruction file '{}'.",
                rel.to_string_lossy()
            ));
        }
    }

    Ok(())
}

pub(super) fn floor_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

pub(super) fn ceil_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

pub(super) fn read_bounded_bytes(path: &Path, max_bytes: usize) -> Result<(Vec<u8>, u64, bool), String> {
    let meta = fs::metadata(path).map_err(|e| format!("[IO_ERROR] Failed to stat file: {}", e))?;
    let total_len = meta.len();
    let file = fs::File::open(path).map_err(|e| format!("[IO_ERROR] Failed to open file: {}", e))?;
    let mut buf = Vec::with_capacity((total_len as usize).min(max_bytes + 1));
    file.take((max_bytes + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("[IO_ERROR] Failed to read file: {}", e))?;
    let truncated = buf.len() > max_bytes || total_len > max_bytes as u64;
    if buf.len() > max_bytes {
        buf.truncate(max_bytes);
    }
    Ok((buf, total_len, truncated))
}

pub(super) const IGNORED_DIRS: &[&str] = &[
    "node_modules",
    "target",
    ".git",
    "dist",
    ".venv",
    "venv",
    "__pycache__",
    ".next",
    "build",
];

/// シンボリックリンクおよび Windows NTFS ディレクトリジャンクション (mklink /J) を確実に検出する
/// （OneDrive のクラウドファイル用リパースポイント等は read_link が失敗するため誤検知しない）
pub(crate) fn is_symlink_or_junction(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
            && fs::read_link(path).is_ok()
        {
            return true;
        }
    }
    false
}

/// Resolve and canonicalize a path inside the active workspace, rejecting traversal, symlinks, and NTFS junctions.
pub fn resolve_safe_workspace_path(
    workspace_dir: &str,
    requested: &str,
    allow_nonexistent: bool,
) -> Result<PathBuf, String> {
    let ws_trimmed = workspace_dir.trim();
    if ws_trimmed.is_empty() {
        return Err(
            "[WORKSPACE_REQUIRED] No workspace directory is selected. Ask the user to select a project folder."
                .to_string(),
        );
    }
    let canon_root = fs::canonicalize(ws_trimmed)
        .map_err(|e| format!("[WORKSPACE_ERROR] Failed to open workspace directory: {}", e))?;

    let req_trimmed = requested.trim();
    validate_requested_path_str(req_trimmed)?;
    if req_trimmed.is_empty() {
        return Ok(canon_root);
    }

    let candidate = {
        let p = Path::new(req_trimmed);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            canon_root.join(p)
        }
    };

    if candidate.exists() {
        let canon = fs::canonicalize(&candidate)
            .map_err(|e| format!("[INVALID_PATH] Failed to resolve path: {}", e))?;
        if !canon.starts_with(&canon_root) {
            return Err(
                "[SECURITY_BLOCKED] Path escapes the active workspace boundary.".to_string(),
            );
        }
        return Ok(canon);
    }

    if !allow_nonexistent {
        return Err(format!("[NOT_FOUND] File does not exist: {}", req_trimmed));
    }

    // For new paths, walk upward until the nearest existing ancestor and reject any dangling symlink/junction along the way.
    let mut ancestor = candidate.as_path();
    let mut trailing = Vec::new();
    while !ancestor.exists() {
        if is_symlink_or_junction(ancestor) {
            return Err(
                "[SECURITY_BLOCKED] Writing through a symlink or junction is prohibited."
                    .to_string(),
            );
        }
        let name = ancestor
            .file_name()
            .ok_or_else(|| "[INVALID_PATH] Invalid file path.".to_string())?;
        if name == ".." {
            return Err(
                "[SECURITY_BLOCKED] Parent directory traversal ('..') is prohibited.".to_string(),
            );
        }
        trailing.push(name.to_os_string());
        ancestor = ancestor
            .parent()
            .ok_or_else(|| "[INVALID_PATH] Invalid file path.".to_string())?;
    }

    let canon_ancestor = fs::canonicalize(ancestor)
        .map_err(|e| format!("[INVALID_PATH] Failed to verify parent directory: {}", e))?;
    if !canon_ancestor.starts_with(&canon_root) {
        return Err(
            "[SECURITY_BLOCKED] Target parent escapes the active workspace boundary.".to_string(),
        );
    }

    let mut rebuilt = canon_ancestor;
    for part in trailing.into_iter().rev() {
        rebuilt.push(part);
    }
    Ok(rebuilt)
}
