use super::presets::default_true;
use serde::{Deserialize, Serialize};

/// llama-server 子プロセス起動設定（主力 9B ＋ 任意で 126M ルーター同時管理）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ServerLaunchConfig {
    #[serde(default)]
    pub binary_path: String,
    #[serde(default)]
    pub model_path: String,
    #[serde(default = "default_server_host")]
    pub host: String,
    #[serde(default = "default_server_port")]
    pub port: u16,
    #[serde(default = "default_ctx_size")]
    pub ctx_size: u32,
    #[serde(default = "default_gpu_layers")]
    pub gpu_layers: i32,
    #[serde(default = "default_kv_cache_type")]
    pub kv_cache_type: String,
    #[serde(default)]
    pub flash_attn: bool,
    /// アプリ起動時にローカルサーバーを自動起動するか（v2.9.0）
    #[serde(default)]
    pub auto_start: bool,
    /// アプリ終了時に管理下サーバーを自動停止して VRAM を解放するか（既定 true）
    #[serde(default = "default_true")]
    pub auto_stop_on_exit: bool,
    /// 主力モデルに付与する --alias（空欄時は省略）
    #[serde(default)]
    pub model_alias: String,
    /// Vision 用 mmproj GGUF を追加ロードするか
    #[serde(default)]
    pub with_vision: bool,
    /// Vision 用 mmproj GGUF パス
    #[serde(default)]
    pub mmproj_path: String,
    /// 126M 意図分類ルーターも同時に起動・終了管理するか
    #[serde(default)]
    pub launch_router: bool,
    /// 126M ルーター用 GGUF モデルパス
    #[serde(default)]
    pub router_model_path: String,
    /// 126M ルーター用ポート（既定 1236）
    #[serde(default = "default_router_port")]
    pub router_port: u16,
    /// 126M ルーター用 --alias（既定 "noahs-ark-router-126m"）
    #[serde(default = "default_router_alias")]
    pub router_alias: String,
    /// 126M ルーターを完全 CPU (-ngl 0 --device none) で実行し VRAM 消費を 0 MiB にするか
    #[serde(default)]
    pub router_cpu_only: bool,
    /// llama-server 公式ルーターモード（--models-dir による単一 GPU 複数モデル LRU 自動切替・v3.0.0）
    #[serde(default)]
    pub router_mode: bool,
    /// 公式ルーターモードで自動検出する GGUF フォルダパス
    #[serde(default)]
    pub models_dir: String,
    /// 公式ルーターモードの同時ロード上限（既定 1: 単一 GPU VRAM 保護）
    #[serde(default = "default_models_max")]
    pub models_max: u32,
    /// 公式ルーターモードの任意プリセット INI ファイルパス（--models-preset）
    #[serde(default)]
    pub models_preset_path: String,
    /// アイドル時 VRAM 自動解放までの待機秒数（llama-server --sleep-idle-seconds、0 = 無効）
    #[serde(default)]
    pub sleep_idle_seconds: u32,
    /// 投機デコード方式 ("off" | "ngram" | "dflash" | "dflash_ngram" | "draft")
    #[serde(default)]
    pub spec_mode: String,
    /// ドラフトモデル GGUF パス（-md: DFlash / draft-simple 時に使用）
    #[serde(default)]
    pub spec_draft_model_path: String,
    /// ドラフトモデル最大予測トークン数（--spec-draft-n-max、0 = 自動: DFlash は 8 / 標準ドラフトは既定）
    #[serde(default)]
    pub spec_draft_n_max: u32,
    /// KV キャッシュシフト再利用の最小チャンク長（--cache-reuse、0 = 無効）
    #[serde(default)]
    pub cache_reuse: u32,
}

fn default_models_max() -> u32 {
    1
}

fn default_server_host() -> String {
    "127.0.0.1".to_string()
}

fn default_server_port() -> u16 {
    8080
}

fn default_ctx_size() -> u32 {
    8192
}

fn default_gpu_layers() -> i32 {
    99
}

fn default_kv_cache_type() -> String {
    "q8_0".to_string()
}

fn default_router_port() -> u16 {
    1236
}

fn default_router_alias() -> String {
    "noahs-ark-router-126m".to_string()
}

fn default_server_phase() -> String {
    "stopped".to_string()
}

fn validate_cli_alias(field: &str, raw: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    if trimmed.len() > 64 {
        return Err(format!("{} は 64 文字以内で指定してください", field));
    }
    if trimmed.starts_with('-') {
        return Err(format!("{} に先頭ハイフンは指定できません", field));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(format!(
            "{} は英数字および - _ . のみ使用できます",
            field
        ));
    }
    Ok(())
}

impl Default for ServerLaunchConfig {
    fn default() -> Self {
        Self {
            binary_path: String::new(),
            model_path: String::new(),
            host: default_server_host(),
            port: default_server_port(),
            ctx_size: default_ctx_size(),
            gpu_layers: default_gpu_layers(),
            kv_cache_type: default_kv_cache_type(),
            flash_attn: true,
            auto_start: false,
            auto_stop_on_exit: true,
            model_alias: String::new(),
            with_vision: false,
            mmproj_path: String::new(),
            launch_router: false,
            router_model_path: String::new(),
            router_port: default_router_port(),
            router_alias: default_router_alias(),
            router_cpu_only: false,
            router_mode: false,
            models_dir: String::new(),
            models_max: default_models_max(),
            models_preset_path: String::new(),
            sleep_idle_seconds: 0,
            spec_mode: String::new(),
            spec_draft_model_path: String::new(),
            spec_draft_n_max: 0,
            cache_reuse: 0,
        }
    }
}

impl ServerLaunchConfig {
    pub fn validate(&self) -> Result<(), String> {
        let bin_trimmed = self.binary_path.trim();
        if bin_trimmed.is_empty() {
            return Err("llama-server 実行ファイルパスを指定してください".to_string());
        }
        // 任意バイナリ (cmd.exe / powershell.exe 等) の実行を防ぐため許可ファイル名を厳格検証
        let bin_name = std::path::Path::new(bin_trimmed)
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_lowercase)
            .unwrap_or_default();
        let allowed_server_bins = [
            "llama-server",
            "llama-server.exe",
            "server",
            "server.exe",
            "koboldcpp",
            "koboldcpp.exe",
        ];
        if !allowed_server_bins.contains(&bin_name.as_str()) {
            return Err(format!(
                "セキュリティ保護: 許可されたローカル推論サーバー実行ファイル (llama-server.exe 等) のみ起動できます (指定: {})",
                bin_name
            ));
        }

        if self.router_mode {
            let dir_trimmed = self.models_dir.trim();
            if dir_trimmed.is_empty() {
                return Err("ルーターモード時は GGUF モデルフォルダ (--models-dir) を指定してください".to_string());
            }
            if dir_trimmed.starts_with('-')
                || dir_trimmed.starts_with("\\\\")
                || dir_trimmed.starts_with("//")
                || dir_trimmed.chars().any(|c| c.is_control())
            {
                return Err("modelsDir に不正な文字・UNC パス・先頭ハイフンは指定できません".to_string());
            }
            if self.models_max == 0 || self.models_max > 16 {
                return Err("modelsMax は 1〜16 の範囲で指定してください".to_string());
            }
            let preset_trimmed = self.models_preset_path.trim();
            if !preset_trimmed.is_empty()
                && (preset_trimmed.starts_with('-')
                    || preset_trimmed.starts_with("\\\\")
                    || preset_trimmed.starts_with("//")
                    || preset_trimmed.chars().any(|c| c.is_control()))
            {
                return Err("modelsPresetPath に不正な文字または UNC パスは指定できません".to_string());
            }
        } else {
            let model_trimmed = self.model_path.trim();
            if model_trimmed.is_empty() {
                return Err("GGUF モデルファイルパスを指定してください".to_string());
            }
            if !model_trimmed.to_lowercase().ends_with(".gguf") {
                return Err("モデルファイルは .gguf 形式を指定してください".to_string());
            }
        }

        // LAN 無認証公開 (0.0.0.0) を防ぐためループバックアドレスのみ許可
        let host = self.host.trim().to_lowercase();
        if !matches!(host.as_str(), "" | "127.0.0.1" | "localhost" | "::1") {
            return Err(
                "セキュリティ保護: ローカル推論サーバーの host はループバック (127.0.0.1 / localhost / ::1) のみ許可されます"
                    .to_string(),
            );
        }
        if self.port == 0 {
            return Err("port は 1〜65535 の範囲で指定してください".to_string());
        }
        if self.ctx_size < 256 {
            return Err("ctxSize は 256 以上を指定してください".to_string());
        }
        if self.sleep_idle_seconds > 86_400 {
            return Err("sleepIdleSeconds は 0〜86400 秒の範囲で指定してください".to_string());
        }
        if self.cache_reuse > 65_536 {
            return Err("cacheReuse は 0〜65536 の範囲で指定してください".to_string());
        }
        if self.spec_draft_n_max > 32 {
            return Err("specDraftNMax は 0〜32 の範囲で指定してください".to_string());
        }
        let spec_mode = self.normalized_spec_mode();
        if !matches!(
            spec_mode,
            "off" | "ngram" | "dflash" | "dflash_ngram" | "draft"
        ) {
            return Err(
                "specMode が不正です (off / ngram / dflash / dflash_ngram / draft)".to_string(),
            );
        }
        let draft_trimmed = self.spec_draft_model_path.trim();
        if !draft_trimmed.is_empty() {
            if draft_trimmed.starts_with('-')
                || draft_trimmed.starts_with("\\\\")
                || draft_trimmed.starts_with("//")
                || draft_trimmed.chars().any(|c| c.is_control())
            {
                return Err(
                    "specDraftModelPath に不正な文字・UNC パス・先頭ハイフンは指定できません"
                        .to_string(),
                );
            }
            if !draft_trimmed.to_lowercase().ends_with(".gguf") {
                return Err("ドラフトモデルは .gguf 形式を指定してください".to_string());
            }
        }
        if self.uses_draft_model() && !self.router_mode && draft_trimmed.is_empty() {
            return Err(
                "ドラフトモデル投機デコード有効時はドラフト GGUF (-md) パスを指定してください"
                    .to_string(),
            );
        }
        if !matches!(
            self.kv_cache_type.as_str(),
            "" | "f16" | "q8_0" | "q4_0" | "q4_1" | "q5_0" | "q5_1"
        ) {
            return Err("kvCacheType が不正です (f16 / q8_0 / q4_0 等)".to_string());
        }
        validate_cli_alias("modelAlias", &self.model_alias)?;

        if self.with_vision {
            let mmproj_trimmed = self.mmproj_path.trim();
            if mmproj_trimmed.is_empty() {
                return Err("Vision 有効時は mmproj (.gguf) パスを指定してください".to_string());
            }
            if !mmproj_trimmed.to_lowercase().ends_with(".gguf") {
                return Err("mmproj ファイルは .gguf 形式を指定してください".to_string());
            }
        }

        if self.launch_router {
            let router_model = self.router_model_path.trim();
            if router_model.is_empty() {
                return Err("ルーター同時起動時はルーター GGUF パスを指定してください".to_string());
            }
            if !router_model.to_lowercase().ends_with(".gguf") {
                return Err("ルーターモデルは .gguf 形式を指定してください".to_string());
            }
            if self.router_port == 0 {
                return Err("routerPort は 1〜65535 の範囲で指定してください".to_string());
            }
            if self.router_port == self.port {
                return Err("主力ポートとルーターポートには異なる番号を指定してください".to_string());
            }
            validate_cli_alias("routerAlias", &self.router_alias)?;
        }
        Ok(())
    }

    /// 投機デコード方式を正規化して返す（空欄は "off" 扱い）
    pub fn normalized_spec_mode(&self) -> &str {
        let mode = self.spec_mode.trim();
        if mode.is_empty() {
            "off"
        } else {
            mode
        }
    }

    /// ドラフトモデル (-md) を伴う投機デコード方式か
    pub fn uses_draft_model(&self) -> bool {
        matches!(
            self.normalized_spec_mode(),
            "dflash" | "dflash_ngram" | "draft"
        )
    }

    /// Vision + GPU ルーター併用時に RTX 4070 Ti 12GB / RTX 2080 Ti 11GB で空き VRAM 1.2 GiB 以上を保つ実効 ctx サイズを算出する
    pub fn effective_main_ctx_size(&self) -> u32 {
        if self.with_vision && self.launch_router && !self.router_cpu_only && self.ctx_size > 24576 {
            24576
        } else {
            self.ctx_size
        }
    }
}

/// サーバープロセス状態スナップショット（主力 ＋ 任意で 126M ルーター）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    pub running: bool,
    pub pid: Option<u32>,
    pub url: Option<String>,
    pub logs: Vec<String>,
    /// "stopped" | "starting" | "ready" | "error"
    #[serde(default = "default_server_phase")]
    pub phase: String,
    #[serde(default)]
    pub main_external: bool,
    #[serde(default)]
    pub router_running: bool,
    #[serde(default)]
    pub router_external: bool,
    #[serde(default)]
    pub router_pid: Option<u32>,
    #[serde(default)]
    pub router_url: Option<String>,
    #[serde(default)]
    pub last_error: Option<String>,
}

/// 接続先プロファイル（複数エンドポイント切替用）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EndpointProfile {
    pub id: String,
    pub name: String,
    pub api_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub default_model: String,
}

pub fn default_endpoint_profiles() -> Vec<EndpointProfile> {
    vec![
        EndpointProfile {
            id: "prof-3tier-9b".to_string(),
            name: "Noah's Ark 9B (1235)".to_string(),
            api_url: "http://127.0.0.1:1235".to_string(),
            api_key: String::new(),
            default_model: "noahs-ark-9b".to_string(),
        },
        EndpointProfile {
            id: "prof-llama-server".to_string(),
            name: "llama-server (8080)".to_string(),
            api_url: "http://127.0.0.1:8080".to_string(),
            api_key: String::new(),
            default_model: String::new(),
        },
        EndpointProfile {
            id: "prof-lmstudio".to_string(),
            name: "LM Studio (1234)".to_string(),
            api_url: "http://127.0.0.1:1234".to_string(),
            api_key: String::new(),
            default_model: String::new(),
        },
        EndpointProfile {
            id: "prof-ollama".to_string(),
            name: "Ollama (11434)".to_string(),
            api_url: "http://127.0.0.1:11434".to_string(),
            api_key: String::new(),
            default_model: String::new(),
        },
    ]
}

/// 検出されたローカル GGUF モデル情報
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GgufModelEntry {
    pub name: String,
    pub path: String,
    pub size_mb: u64,
}

/// AI モデルのコマンド実行権限レベル（4 段階ポリシー）
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PermissionLevel {
    /// シェルコマンドを一切許可しない（デフォルト・安全側）
    #[default]
    Off,
    /// コマンドを実行するたびにユーザー承認を要求
    Ask,
    /// 静的リスク分類で安全コマンドのみ自動許可、その他は確認・ブロック
    AutoReview,
    /// すべてのコマンド実行を許可
    AllowAll,
}

impl PermissionLevel {
    pub fn system_prompt_instruction(&self) -> &'static str {
        match self {
            PermissionLevel::Off => {
                "Execution Permission: OFF (read-only chat). Do not assume shell command execution is available."
            }
            PermissionLevel::Ask => {
                "Execution Permission: ASK EVERY TIME. You may propose runnable commands in fenced ```powershell or ```bash blocks; the user will explicitly approve each run."
            }
            PermissionLevel::AutoReview => {
                "Execution Permission: AUTO REVIEW. Safe read-only commands may be approved automatically after static review; write/destructive commands require explicit user confirmation."
            }
            PermissionLevel::AllowAll => {
                "Execution Permission: ALLOW ALL. The user has authorized command execution; still prefer minimal, non-destructive commands."
            }
        }
    }
}

/// MCP (Model Context Protocol) 外部 stdio サーバー設定（v3.0.0）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpServerConfig {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: std::collections::HashMap<String, String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

