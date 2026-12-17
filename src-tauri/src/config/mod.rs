mod endpoints;
mod models;
mod presets;
mod server_cfg;
#[cfg(test)]
mod tests;

pub use endpoints::{
    build_openai_endpoint, classify_host, extract_url_origin, is_local_llm_endpoint, offline_lock_mirror,
    set_offline_lock_mirror, should_attach_bearer_auth, HostClass, NetworkPolicy,
    strip_trailing_v1, validate_and_normalize_api_url,
};
pub use models::{
    ChatMessage, CompareSlotConfig, CompareStreamEvent, ConnectionCheckResult, DbStats,
    DiscoveredServer, FileCheckpoint, GpuTelemetry, ImageAttachment, MemoryItem, MessageMetrics,
    PlanStep, PlanStepStatus, RagIndexReport, RagSourceHit, RagSourceSummary, Session,
    SessionSummary, StreamEvent, TaskProgress, ToolCallRecord, MAX_IMAGE_PAYLOADS_PER_MESSAGE,
};
pub use presets::{
    default_param_presets, default_prompt_presets, sync_builtin_system_prompt_for_language,
    ModelParams, ParamPreset, RagConfig, ShortcutMap, SystemPromptPreset, UiPreferences,
};
pub use server_cfg::{
    default_endpoint_profiles, EndpointProfile, GgufModelEntry, McpServerConfig,
    PermissionLevel, ServerLaunchConfig, ServerStatus,
};

use serde::{Deserialize, Serialize};

/// アプリ全体設定
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub api_url: String,
    #[serde(default)]
    pub api_key: String,
    pub default_model: String,
    pub system_prompt: String,
    pub default_params: ModelParams,
    #[serde(default = "default_param_presets")]
    pub param_presets: Vec<ParamPreset>,
    #[serde(default = "default_prompt_presets")]
    pub prompt_presets: Vec<SystemPromptPreset>,
    #[serde(default = "default_endpoint_profiles")]
    pub profiles: Vec<EndpointProfile>,
    #[serde(default)]
    pub ui: UiPreferences,
    #[serde(default)]
    pub rag: RagConfig,
    #[serde(default)]
    pub server: ServerLaunchConfig,
    #[serde(default)]
    pub permission_level: PermissionLevel,
    #[serde(default)]
    pub workspace_dir: String,
    #[serde(default)]
    pub agent_mode: bool,
    #[serde(default)]
    pub web_search_enabled: bool,
    #[serde(default)]
    pub router: crate::router::AutoRouterConfig,
    /// AutoReview モード時にシステムプロンプトへ追記するカスタムレビュー指針（最大 2000 文字）
    #[serde(default)]
    pub auto_review_custom_prompt: String,
    /// AutoReview で追加許可する安全な読み取り専用コマンド名（危険コマンド・シェル解釈器は強制拒否）
    #[serde(default)]
    pub auto_review_extra_readonly_prefixes: Vec<String>,
    /// VRAM 保護プリセット（"off" | "relaxed" | "balanced" | "strict"、既定: "relaxed" = 32K）
    #[serde(default = "default_vram_protection")]
    pub vram_protection: String,
    /// MCP stdio サーバー定義一覧（v3.0.0）
    #[serde(default)]
    pub mcp_servers: Vec<McpServerConfig>,
    /// 完全オフラインロック（Airplane Mode: 非ループバック通信・Web検索・Hub DL を Rust 層で一括遮断）
    #[serde(default)]
    pub offline_mode: bool,
    /// Under the Offline Lock, allow servers on other devices of the local network.
    /// `None` only in configs saved before v3.3.0; `migrate_offline_allow_lan` fills it in.
    #[serde(default)]
    pub offline_allow_lan: Option<bool>,
    /// Fingerprints (`mcp::mcp_launch_fingerprint`) of MCP launches the user allowed in the
    /// approval window. Written only by the backend after that window; no command takes it from the page.
    #[serde(default)]
    pub mcp_approved_launches: Vec<String>,
}

pub const MAX_AUTO_REVIEW_PROMPT_CHARS: usize = 2000;
pub const MAX_AUTO_REVIEW_EXTRA_PREFIXES: usize = 32;

fn default_vram_protection() -> String {
    "relaxed".to_string()
}

pub fn validate_vram_protection(level: &str) -> Result<String, String> {
    let trimmed = level.trim().to_ascii_lowercase();
    if matches!(trimmed.as_str(), "off" | "relaxed" | "balanced" | "strict") {
        Ok(trimmed)
    } else {
        Err("vramProtection must be 'off', 'relaxed', 'balanced', or 'strict'".to_string())
    }
}

pub fn recommended_ctx_for_vram_protection(level: &str) -> Option<u32> {
    match level.trim().to_ascii_lowercase().as_str() {
        "relaxed" => Some(32768),
        "balanced" => Some(16384),
        "strict" => Some(8192),
        _ => None,
    }
}

/// AutoReview の追加読み取り専用プレフィックスとして安全に許可できるコマンド名かを判定する（fail-closed）
pub fn is_allowed_extra_readonly_prefix(raw: &str) -> bool {
    let token = raw.trim().to_ascii_lowercase();
    if token.is_empty() || token.len() > 32 {
        return false;
    }
    let Some(first_ch) = token.chars().next() else {
        return false;
    };
    if !first_ch.is_ascii_alphanumeric() {
        return false;
    }
    if !token
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return false;
    }
    if token.contains("..") {
        return false;
    }

    let base = token.strip_suffix(".exe").unwrap_or(&token);
    const FORBIDDEN_PREFIXES: &[&str] = &[
        // シェル・スクリプト実行系
        "cmd",
        "powershell",
        "pwsh",
        "bash",
        "sh",
        "zsh",
        "fish",
        "wsl",
        "python",
        "python3",
        "py",
        "node",
        "bun",
        "deno",
        "perl",
        "ruby",
        "php",
        "lua",
        "awk",
        "gawk",
        "sed",
        "eval",
        "exec",
        "iex",
        "invoke-expression",
        "start-process",
        "cscript",
        "wscript",
        "mshta",
        "rundll32",
        "regsvr32",
        "certutil",
        "bitsadmin",
        "wmic",
        // ネットワーク・データ持ち出し系
        "curl",
        "wget",
        "iwr",
        "irm",
        "invoke-webrequest",
        "invoke-restmethod",
        "ssh",
        "scp",
        "sftp",
        "ftp",
        "nc",
        "ncat",
        "telnet",
        // 破壊・変更・権限昇格系
        "rm",
        "del",
        "erase",
        "rmdir",
        "rd",
        "remove-item",
        "mv",
        "move",
        "move-item",
        "cp",
        "copy",
        "copy-item",
        "ren",
        "rename-item",
        "set-content",
        "add-content",
        "out-file",
        "new-item",
        "clear-content",
        "chmod",
        "chown",
        "icacls",
        "takeown",
        "reg",
        "regedit",
        "sc",
        "net",
        "netsh",
        "runas",
        "sudo",
        "su",
        "kill",
        "taskkill",
        "stop-process",
        "shutdown",
        "restart-computer",
        "format",
        "diskpart",
        // サブコマンド次第で任意実行・書込可能なツール群
        "git",
        "cargo",
        "npm",
        "pnpm",
        "yarn",
        "pip",
        "pip3",
        "uv",
        "docker",
        "kubectl",
        "terraform",
        "make",
        "cmake",
        "msbuild",
        // 環境変数ダンプ（シークレット露出防止）
        "env",
        "printenv",
        "set",
        "get-childitem",
    ];
    !FORBIDDEN_PREFIXES.contains(&base)
}

pub fn sanitize_and_validate_extra_readonly_prefixes(
    prefixes: Vec<String>,
) -> Result<Vec<String>, String> {
    if prefixes.len() > MAX_AUTO_REVIEW_EXTRA_PREFIXES {
        return Err(format!(
            "追加読み取り専用コマンドは最大 {} 件までです",
            MAX_AUTO_REVIEW_EXTRA_PREFIXES
        ));
    }
    let mut out = Vec::new();
    for raw in prefixes {
        let token = raw.trim().to_ascii_lowercase();
        if token.is_empty() {
            continue;
        }
        if !is_allowed_extra_readonly_prefix(&token) {
            return Err(format!(
                "セキュリティ保護のため '{}' は自動許可コマンドに追加できません",
                token
            ));
        }
        if !out.contains(&token) {
            out.push(token);
        }
    }
    Ok(out)
}

impl AppConfig {
    /// 接続先 URL を更新し、オリジン（`scheme://host[:port]`）が変わった場合は旧オリジンの API キーを自動消去する。
    /// URL 自体が変化した場合は `true` を返す。
    pub fn apply_normalized_api_url(&mut self, normalized_url: String) -> bool {
        let prev_origin = extract_url_origin(&self.api_url);
        let next_origin = extract_url_origin(&normalized_url);
        let url_changed = self.api_url != normalized_url;
        if prev_origin != next_origin {
            self.api_key.clear();
        }
        self.api_url = normalized_url;
        url_changed
    }

    /// フロントエンド IPC 返却用に API キーをマスクしたクローンを生成（生シークレットを WebView2 JS へ渡さない）
    pub fn redacted_for_ipc(&self) -> Self {
        let mut out = self.clone();
        if !out.api_key.trim().is_empty() {
            out.api_key = crate::secret::REDACTED_API_KEY_SENTINEL.to_string();
        }
        for prof in &mut out.profiles {
            if !prof.api_key.trim().is_empty() {
                prof.api_key = crate::secret::redacted_profile_sentinel(&prof.id);
            }
        }
        for srv in &mut out.mcp_servers {
            let sid = srv.id.clone();
            for (k, v) in &mut srv.env {
                if !v.trim().is_empty() {
                    *v = crate::secret::redacted_mcp_env_sentinel(&sid, k);
                }
            }
        }
        out
    }

    /// フロントエンドから渡された API キー入力（生入力・空文字・既存マスク・プロファイルマスク）を安全に解決する。
    ///
    /// マスク値は「そのキーが保存されていた接続先」と `target_url` のオリジンが同じときだけ実キーに戻す。
    /// 違う接続先には空文字を返す（ページ側が URL を差し替えて保存済みキーを別のホストへ送らせるのを防ぐ）。
    pub fn resolve_api_key_input(&self, input: &str, target_url: &str) -> String {
        let target_origin = extract_url_origin(target_url);
        let same_origin =
            |stored_url: &str| !target_origin.is_empty() && extract_url_origin(stored_url) == target_origin;
        if crate::secret::is_redacted_sentinel(input) {
            return if same_origin(&self.api_url) {
                self.api_key.clone()
            } else {
                String::new()
            };
        }
        if let Some(pid) = crate::secret::parse_redacted_profile_id(input) {
            return self
                .profiles
                .iter()
                .find(|p| p.id == pid && same_origin(&p.api_url))
                .map(|p| p.api_key.clone())
                .unwrap_or_default();
        }
        input.trim().to_string()
    }

    /// SQLite 保存用に API キーおよび MCP 環境変数シークレットを OS DPAPI で保護したクローンを生成
    pub fn protected_for_storage(&self) -> Result<Self, String> {
        let mut out = self.clone();
        out.api_key = crate::secret::protect_secret_for_storage(&out.api_key)?;
        for prof in &mut out.profiles {
            prof.api_key = crate::secret::protect_secret_for_storage(&prof.api_key)?;
        }
        for srv in &mut out.mcp_servers {
            for v in srv.env.values_mut() {
                *v = crate::secret::protect_secret_for_storage(v)?;
            }
        }
        Ok(out)
    }

    /// SQLite ロード後に DPAPI 暗号化済み API キー・MCP 環境変数をメモリ内復号
    pub fn unprotected_from_storage(mut self) -> Self {
        self.api_key = crate::secret::unprotect_secret_from_storage(&self.api_key);
        for prof in &mut self.profiles {
            prof.api_key = crate::secret::unprotect_secret_from_storage(&prof.api_key);
        }
        for srv in &mut self.mcp_servers {
            for v in srv.env.values_mut() {
                *v = crate::secret::unprotect_secret_from_storage(v);
            }
        }
        self
    }
}

impl AppConfig {
    /// The Offline Lock rule for this configuration.
    pub fn network_policy(&self) -> NetworkPolicy {
        NetworkPolicy {
            offline: self.offline_mode,
            allow_lan: self.offline_allow_lan.unwrap_or(false),
        }
    }

    /// Before v3.3.0 the Offline Lock let every LAN address through. Configs from then get
    /// the LAN allowance only if one of their endpoints is on the LAN, so nobody's setup
    /// breaks on update while everyone else gets the stricter default.
    /// Returns true when the value was filled in and should be saved.
    pub fn migrate_offline_allow_lan(&mut self) -> bool {
        if self.offline_allow_lan.is_some() {
            return false;
        }
        let uses_lan = std::iter::once(self.api_url.as_str())
            .chain(std::iter::once(self.router.api_url.as_str()))
            .chain(self.profiles.iter().map(|p| p.api_url.as_str()))
            .any(|url| classify_host(url) == HostClass::Lan);
        self.offline_allow_lan = Some(uses_lan);
        true
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            api_url: "http://127.0.0.1:8080".to_string(),
            api_key: String::new(),
            default_model: String::new(),
            system_prompt: "You are a helpful assistant. Answer concisely and accurately in the user's language.".to_string(),
            default_params: ModelParams {
                temperature: 0.7,
                top_p: 0.9,
                min_p: Some(0.05),
                repeat_penalty: Some(1.05),
                repeat_last_n: Some(512),
                dry_multiplier: Some(0.5),
                dry_base: Some(1.75),
                dry_allowed_length: Some(3),
                max_tokens: Some(2048),
                ..ModelParams::default()
            },
            param_presets: default_param_presets(),
            prompt_presets: default_prompt_presets(),
            profiles: default_endpoint_profiles(),
            ui: UiPreferences::default(),
            rag: RagConfig::default(),
            server: ServerLaunchConfig::default(),
            permission_level: PermissionLevel::Off,
            workspace_dir: String::new(),
            agent_mode: false,
            web_search_enabled: false,
            router: crate::router::AutoRouterConfig::default(),
            auto_review_custom_prompt: String::new(),
            auto_review_extra_readonly_prefixes: Vec::new(),
            vram_protection: default_vram_protection(),
            mcp_servers: Vec::new(),
            offline_mode: false,
            offline_allow_lan: Some(false),
            mcp_approved_launches: Vec::new(),
        }
    }
}

