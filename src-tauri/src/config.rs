use serde::{Deserialize, Serialize};

/// 推論パラメータ（OpenAI 標準 + llama.cpp / LM Studio 相当の細密サンプリング・ペナルティ拡張）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModelParams {
    pub temperature: f64,
    pub top_p: f64,
    #[serde(default)]
    pub top_k: Option<u32>,
    #[serde(default)]
    pub min_p: Option<f64>,
    #[serde(default)]
    pub typical_p: Option<f64>,
    #[serde(default)]
    pub repeat_penalty: Option<f64>,
    #[serde(default)]
    pub repeat_last_n: Option<i32>,
    #[serde(default)]
    pub presence_penalty: Option<f64>,
    #[serde(default)]
    pub frequency_penalty: Option<f64>,
    #[serde(default)]
    pub mirostat: Option<u8>,
    #[serde(default)]
    pub mirostat_tau: Option<f64>,
    #[serde(default)]
    pub mirostat_eta: Option<f64>,
    #[serde(default)]
    pub dry_multiplier: Option<f64>,
    #[serde(default)]
    pub dry_base: Option<f64>,
    #[serde(default)]
    pub dry_allowed_length: Option<u32>,
    #[serde(default)]
    pub xtc_probability: Option<f64>,
    #[serde(default)]
    pub xtc_threshold: Option<f64>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub context_limit: Option<u32>,
    #[serde(default)]
    pub seed: Option<i64>,
    #[serde(default)]
    pub stop: Vec<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub grammar: Option<String>,
}

impl Default for ModelParams {
    fn default() -> Self {
        Self {
            temperature: 0.7,
            top_p: 0.9,
            top_k: None,
            min_p: None,
            typical_p: None,
            repeat_penalty: None,
            repeat_last_n: None,
            presence_penalty: None,
            frequency_penalty: None,
            mirostat: None,
            mirostat_tau: None,
            mirostat_eta: None,
            dry_multiplier: None,
            dry_base: None,
            dry_allowed_length: None,
            xtc_probability: None,
            xtc_threshold: None,
            max_tokens: Some(2048),
            context_limit: None,
            seed: None,
            stop: Vec::new(),
            reasoning_effort: None,
            grammar: None,
        }
    }
}

impl ModelParams {
    pub fn validate(&self) -> Result<(), String> {
        if !self.temperature.is_finite() || !(0.0..=2.0).contains(&self.temperature) {
            return Err("temperature must be between 0.0 and 2.0".to_string());
        }
        if !self.top_p.is_finite() || !(0.0..=1.0).contains(&self.top_p) {
            return Err("topP must be between 0.0 and 1.0".to_string());
        }
        if let Some(top_k) = self.top_k {
            if top_k == 0 {
                return Err("topK must be >= 1".to_string());
            }
        }
        if let Some(min_p) = self.min_p {
            if !min_p.is_finite() || !(0.0..=1.0).contains(&min_p) {
                return Err("minP must be between 0.0 and 1.0".to_string());
            }
        }
        if let Some(tp) = self.typical_p {
            if !tp.is_finite() || !(0.0..=1.0).contains(&tp) {
                return Err("typicalP must be between 0.0 and 1.0".to_string());
            }
        }
        if let Some(rp) = self.repeat_penalty {
            if !rp.is_finite() || !(0.5..=3.0).contains(&rp) {
                return Err("repeatPenalty must be between 0.5 and 3.0".to_string());
            }
        }
        if let Some(rln) = self.repeat_last_n {
            if !(-1..=65536).contains(&rln) {
                return Err("repeatLastN must be between -1 and 65536".to_string());
            }
        }
        if let Some(pp) = self.presence_penalty {
            if !pp.is_finite() || !(-2.0..=2.0).contains(&pp) {
                return Err("presencePenalty must be between -2.0 and 2.0".to_string());
            }
        }
        if let Some(fp) = self.frequency_penalty {
            if !fp.is_finite() || !(-2.0..=2.0).contains(&fp) {
                return Err("frequencyPenalty must be between -2.0 and 2.0".to_string());
            }
        }
        if let Some(m) = self.mirostat {
            if m > 2 {
                return Err("mirostat must be 0, 1, or 2".to_string());
            }
        }
        if let Some(tau) = self.mirostat_tau {
            if !tau.is_finite() || !(0.0..=20.0).contains(&tau) {
                return Err("mirostatTau must be between 0.0 and 20.0".to_string());
            }
        }
        if let Some(eta) = self.mirostat_eta {
            if !eta.is_finite() || !(0.0..=2.0).contains(&eta) {
                return Err("mirostatEta must be between 0.0 and 2.0".to_string());
            }
        }
        if let Some(dm) = self.dry_multiplier {
            if !dm.is_finite() || !(0.0..=5.0).contains(&dm) {
                return Err("dryMultiplier must be between 0.0 and 5.0".to_string());
            }
        }
        if let Some(db) = self.dry_base {
            if !db.is_finite() || !(1.0..=5.0).contains(&db) {
                return Err("dryBase must be between 1.0 and 5.0".to_string());
            }
        }
        if let Some(dal) = self.dry_allowed_length {
            if dal > 64 {
                return Err("dryAllowedLength must be <= 64".to_string());
            }
        }
        if let Some(xp) = self.xtc_probability {
            if !xp.is_finite() || !(0.0..=1.0).contains(&xp) {
                return Err("xtcProbability must be between 0.0 and 1.0".to_string());
            }
        }
        if let Some(xt) = self.xtc_threshold {
            if !xt.is_finite() || !(0.0..=1.0).contains(&xt) {
                return Err("xtcThreshold must be between 0.0 and 1.0".to_string());
            }
        }
        if let Some(max) = self.max_tokens {
            if max == 0 {
                return Err("maxTokens must be >= 1".to_string());
            }
        }
        if let Some(ctx) = self.context_limit {
            if !(512..=2_097_152).contains(&ctx) {
                return Err("contextLimit must be between 512 and 2097152".to_string());
            }
        }
        if self.stop.len() > 16 {
            return Err("stop sequences must be <= 16 items".to_string());
        }
        if let Some(ref effort) = self.reasoning_effort {
            let trimmed = effort.trim();
            if !trimmed.is_empty() && !matches!(trimmed, "low" | "medium" | "high") {
                return Err("reasoningEffort must be 'low', 'medium', or 'high'".to_string());
            }
        }
        Ok(())
    }
}

/// 用途別推論パラメータプリセット
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ParamPreset {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub params: ModelParams,
}

pub fn default_param_presets() -> Vec<ParamPreset> {
    vec![
        ParamPreset {
            id: "preset-coding".to_string(),
            name: "コーディング / 厳密分析".to_string(),
            description: "低温・低ノイズで正確なコード生成とバグ解析に最適".to_string(),
            params: ModelParams {
                temperature: 0.15,
                top_p: 0.85,
                min_p: Some(0.05),
                repeat_penalty: Some(1.05),
                max_tokens: Some(4096),
                ..Default::default()
            },
        },
        ParamPreset {
            id: "preset-balanced".to_string(),
            name: "バランス標準".to_string(),
            description: "日常チャット・技術相談向けの標準サンプリング".to_string(),
            params: ModelParams {
                temperature: 0.7,
                top_p: 0.9,
                min_p: Some(0.05),
                repeat_penalty: Some(1.06),
                max_tokens: Some(2048),
                ..Default::default()
            },
        },
        ParamPreset {
            id: "preset-local-dry".to_string(),
            name: "ローカル長文・反復抑制 (DRY)".to_string(),
            description: "llama.cpp DRY サンプラー有効・長文のループ崩壊を強力に抑制".to_string(),
            params: ModelParams {
                temperature: 0.75,
                top_p: 0.92,
                min_p: Some(0.05),
                repeat_penalty: Some(1.04),
                repeat_last_n: Some(256),
                dry_multiplier: Some(0.8),
                dry_base: Some(1.75),
                dry_allowed_length: Some(2),
                max_tokens: Some(4096),
                ..Default::default()
            },
        },
        ParamPreset {
            id: "preset-creative".to_string(),
            name: "発想・クリエイティブ".to_string(),
            description: "高めの温度と Presence Penalty で多様なアイデアを引き出す".to_string(),
            params: ModelParams {
                temperature: 1.05,
                top_p: 0.95,
                min_p: Some(0.04),
                presence_penalty: Some(0.35),
                max_tokens: Some(4096),
                ..Default::default()
            },
        },
        ParamPreset {
            id: "preset-deterministic".to_string(),
            name: "決定論 / 再現検証".to_string(),
            description: "温度 0.0・シード固定で同一入力に対し再現性のある出力を得る".to_string(),
            params: ModelParams {
                temperature: 0.0,
                top_p: 1.0,
                seed: Some(42),
                max_tokens: Some(2048),
                ..Default::default()
            },
        },
    ]
}

/// System Prompt プリセット
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SystemPromptPreset {
    pub id: String,
    pub name: String,
    pub content: String,
}

pub fn default_prompt_presets() -> Vec<SystemPromptPreset> {
    vec![
        SystemPromptPreset {
            id: "default-general".to_string(),
            name: "汎用アシスタント".to_string(),
            content: "You are a helpful assistant. Answer concisely and accurately in the user's language.".to_string(),
        },
        SystemPromptPreset {
            id: "default-code-review".to_string(),
            name: "厳格コードレビュー".to_string(),
            content: "あなたは熟練のシステムエンジニアです。バグ・競合状態・メモリ安全性・セキュリティ脆弱性・エッジケースを最優先で指摘し、具体的な修正コードを提示してください。".to_string(),
        },
        SystemPromptPreset {
            id: "default-concise-ja".to_string(),
            name: "簡潔・結論ファースト".to_string(),
            content: "前置きを省き、結論・根拠・具体例を簡潔な日本語の箇条書きで回答してください。不確かな事実を推測で補完せず、不明な点は明記してください。".to_string(),
        },
        SystemPromptPreset {
            id: "default-json-only".to_string(),
            name: "厳格 JSON 出力".to_string(),
            content: "Return strictly valid JSON only without Markdown fences or explanatory prose.".to_string(),
        },
    ]
}

/// カスタマイズ可能な主要キーボードショートカット（Ctrl/Cmd + 1文字キー）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutMap {
    #[serde(default = "default_key_palette")]
    pub palette: String,
    #[serde(default = "default_key_new_chat")]
    pub new_chat: String,
    #[serde(default = "default_key_sidebar")]
    pub toggle_sidebar: String,
    #[serde(default = "default_key_inspector")]
    pub toggle_inspector: String,
    #[serde(default = "default_key_settings")]
    pub open_settings: String,
}

fn default_key_palette() -> String {
    "k".to_string()
}
fn default_key_new_chat() -> String {
    "n".to_string()
}
fn default_key_sidebar() -> String {
    "b".to_string()
}
fn default_key_inspector() -> String {
    ".".to_string()
}
fn default_key_settings() -> String {
    ",".to_string()
}

impl Default for ShortcutMap {
    fn default() -> Self {
        Self {
            palette: default_key_palette(),
            new_chat: default_key_new_chat(),
            toggle_sidebar: default_key_sidebar(),
            toggle_inspector: default_key_inspector(),
            open_settings: default_key_settings(),
        }
    }
}

impl ShortcutMap {
    pub fn validate(&self) -> Result<(), String> {
        for (name, key) in [
            ("palette", &self.palette),
            ("newChat", &self.new_chat),
            ("toggleSidebar", &self.toggle_sidebar),
            ("toggleInspector", &self.toggle_inspector),
            ("openSettings", &self.open_settings),
        ] {
            let trimmed = key.trim();
            if trimmed.chars().count() != 1 || trimmed.chars().any(|c| c.is_control()) {
                return Err(format!("shortcut '{}' must be a single printable key", name));
            }
        }
        Ok(())
    }
}

/// UI 表示・操作設定
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UiPreferences {
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_accent")]
    pub accent: String,
    #[serde(default = "default_font_size")]
    pub font_size: String,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default)]
    pub sidebar_collapsed: bool,
    #[serde(default)]
    pub right_drawer_open: bool,
    #[serde(default)]
    pub show_status_bar: bool,
    #[serde(default = "default_true")]
    pub send_on_enter: bool,
    #[serde(default = "default_true")]
    pub auto_collapse_think: bool,
    #[serde(default = "default_true")]
    pub show_code_line_numbers: bool,
    #[serde(default)]
    pub notify_on_complete: bool,
    #[serde(default)]
    pub mask_server_logs: bool,
    #[serde(default)]
    pub auto_compact: bool,
    /// ウィンドウを閉じた際にシステムトレイへ常駐させるか（v3.0.0）
    #[serde(default)]
    pub minimize_to_tray: bool,
    #[serde(default)]
    pub shortcuts: ShortcutMap,
}

fn default_theme() -> String {
    "dark".to_string()
}

fn default_accent() -> String {
    "blue".to_string()
}

fn default_font_size() -> String {
    "md".to_string()
}

fn default_language() -> String {
    "ja".to_string()
}

fn default_true() -> bool {
    true
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            accent: default_accent(),
            font_size: default_font_size(),
            language: default_language(),
            sidebar_collapsed: false,
            right_drawer_open: false,
            show_status_bar: false,
            send_on_enter: true,
            auto_collapse_think: true,
            show_code_line_numbers: true,
            notify_on_complete: false,
            mask_server_logs: false,
            auto_compact: false,
            minimize_to_tray: false,
            shortcuts: ShortcutMap::default(),
        }
    }
}

impl UiPreferences {
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(self.theme.as_str(), "dark" | "midnight" | "light") {
            return Err("theme must be 'dark', 'midnight', or 'light'".to_string());
        }
        if !matches!(
            self.accent.as_str(),
            "monochrome" | "indigo" | "blue" | "emerald" | "amber"
        ) {
            return Err(
                "accent must be 'monochrome', 'indigo', 'blue', 'emerald', or 'amber'".to_string(),
            );
        }
        if !matches!(self.font_size.as_str(), "sm" | "md" | "lg") {
            return Err("fontSize must be 'sm', 'md', or 'lg'".to_string());
        }
        if !matches!(self.language.as_str(), "ja" | "en") {
            return Err("language must be 'ja' or 'en'".to_string());
        }
        self.shortcuts.validate()?;
        Ok(())
    }
}

/// ローカル RAG 設定
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RagConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_rag_top_k")]
    pub top_k: usize,
    #[serde(default = "default_rag_min_score")]
    pub min_score: f64,
}

fn default_rag_top_k() -> usize {
    4
}

fn default_rag_min_score() -> f64 {
    0.15
}

impl Default for RagConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            top_k: default_rag_top_k(),
            min_score: default_rag_min_score(),
        }
    }
}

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
    /// 126M ルーター用 --alias（既定 "scratch-126m-v2"）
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

/// アプリ全体設定
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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

    /// フロントエンドから渡された API キー入力（生入力・空文字・既存マスク・プロファイルマスク）を安全に解決する
    pub fn resolve_api_key_input(&self, input: &str) -> String {
        if crate::secret::is_redacted_sentinel(input) {
            return self.api_key.clone();
        }
        if let Some(pid) = crate::secret::parse_redacted_profile_id(input) {
            return self
                .profiles
                .iter()
                .find(|p| p.id == pid)
                .map(|p| p.api_key.clone())
                .unwrap_or_default();
        }
        input.trim().to_string()
    }

    /// SQLite 保存用に API キーおよび MCP 環境変数シークレットを OS DPAPI で保護したクローンを生成
    pub fn protected_for_storage(&self) -> Self {
        let mut out = self.clone();
        out.api_key = crate::secret::protect_secret_for_storage(&out.api_key);
        for prof in &mut out.profiles {
            prof.api_key = crate::secret::protect_secret_for_storage(&prof.api_key);
        }
        for srv in &mut out.mcp_servers {
            for v in srv.env.values_mut() {
                *v = crate::secret::protect_secret_for_storage(v);
            }
        }
        out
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

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            api_url: "http://127.0.0.1:8080".to_string(),
            api_key: String::new(),
            default_model: String::new(),
            system_prompt: "You are a helpful assistant.".to_string(),
            default_params: ModelParams::default(),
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
        }
    }
}

/// 長期記憶アイテム（ChatGPT Memory 相当・SQLite 永続化）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MemoryItem {
    pub id: String,
    pub content: String,
    pub created_at: String,
}

/// エージェント `write_file` 実行前のファイル復元チェックポイント
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileCheckpoint {
    pub id: String,
    pub workspace_dir: String,
    pub relative_path: String,
    pub existed_before: bool,
    pub previous_content: Option<String>,
    pub diff: String,
    #[serde(default)]
    pub reverted: bool,
    pub created_at: String,
}

impl FileCheckpoint {
    /// 復元可能かどうか（新規作成ファイルまたは 512KB 以下の UTF-8 テキストスナップショット取得済み）
    pub fn can_revert(&self) -> bool {
        !self.existed_before || self.previous_content.is_some()
    }
}

/// エージェントツール実行記録（ツールカード表示用）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallRecord {
    pub id: String,
    pub name: String,
    pub arguments: String,
    pub result: String,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default)]
    pub reverted: bool,
}

impl ToolCallRecord {
    pub fn simple(
        id: String,
        name: String,
        arguments: String,
        result: String,
        ok: bool,
    ) -> Self {
        Self {
            id,
            name,
            arguments,
            result,
            ok,
            diff: None,
            checkpoint_id: None,
            file_path: None,
            reverted: false,
        }
    }
}

/// 生成パフォーマンス計測メトリクス
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MessageMetrics {
    pub ttft_ms: Option<u64>,
    pub duration_ms: u64,
    pub prompt_tokens: Option<u32>,
    pub completion_tokens: Option<u32>,
    pub tokens_per_second: Option<f64>,
}

/// RAG 検索で引用されたチャンク情報
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RagSourceHit {
    pub doc_name: String,
    pub doc_path: String,
    pub chunk_index: usize,
    pub score: f64,
    pub snippet: String,
    /// システムプロンプト注入用の完全チャンク本文（IPC/DB にはシリアライズしない）
    #[serde(skip)]
    pub full_content: String,
}

/// RAG 登録ドキュメントサマリ
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RagSourceSummary {
    pub doc_path: String,
    pub doc_name: String,
    pub chunk_count: usize,
    pub updated_at: String,
}

/// RAG インデックス登録結果
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RagIndexReport {
    pub files_indexed: usize,
    pub chunks_created: usize,
    pub skipped_files: usize,
}

/// 画像添付（Vision / VLM 向け Data URI）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImageAttachment {
    pub name: String,
    pub mime_type: String,
    /// `data:image/...;base64,...` 形式
    pub data_url: String,
}

/// 1メッセージあたり送信可能な画像/動画抽出フレーム上限（15枚添付×最大4フレームまで許容）
pub const MAX_IMAGE_PAYLOADS_PER_MESSAGE: usize = 60;

impl ImageAttachment {
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(
            self.mime_type.as_str(),
            "image/png" | "image/jpeg" | "image/webp" | "image/gif"
        ) {
            return Err(format!("Unsupported image MIME type: {}", self.mime_type));
        }
        let expected_prefix = format!("data:{};base64,", self.mime_type);
        if !self.data_url.starts_with(&expected_prefix) {
            return Err("Image data URL does not match declared MIME type".to_string());
        }
        // 圧縮・リサイズ後の base64 上限（約 20MB バイナリ相当 = 28MB base64。5GB 原寸動画/巨大ファイルはフロント側でフレーム抽出・圧縮して OOM を回避）
        if self.data_url.len() > 28 * 1024 * 1024 {
            return Err(format!(
                "Encoded image '{}' exceeds 20MB payload limit",
                self.name
            ));
        }
        Ok(())
    }
}

/// GPU リアルタイム稼働状況（nvidia-smi 取得）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GpuTelemetry {
    pub name: String,
    pub vram_used_mb: u64,
    pub vram_total_mb: u64,
    pub utilization_pct: u32,
    pub temperature_c: u32,
}

/// 並列比較モード 1 スロットの設定
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareSlotConfig {
    pub slot: String, // "left" | "right"
    pub model: String,
    pub params: ModelParams,
    pub system_prompt: String,
}

/// 並列比較モード用リアルタイムストリームイベント（`llm:compare-stream`）
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CompareStreamEvent {
    #[serde(rename_all = "camelCase")]
    Chunk { slot: String, delta: String },
    #[serde(rename_all = "camelCase")]
    Reasoning { slot: String, delta: String },
    #[serde(rename_all = "camelCase")]
    Done {
        slot: String,
        model: String,
        metrics: Option<MessageMetrics>,
    },
    #[serde(rename_all = "camelCase")]
    Aborted { slot: String },
    #[serde(rename_all = "camelCase")]
    Error { slot: String, message: String },
}

/// ライブ作業ステップの状態（Todo / 進捗ステップ表示用）
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PlanStepStatus {
    Pending,
    InProgress,
    Done,
    Failed,
    Skipped,
}

/// 作業チェックリストの 1 ステップ
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlanStep {
    pub title: String,
    pub status: PlanStepStatus,
}

/// リアルタイム作業要約・ステップ進捗スナップショット
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaskProgress {
    #[serde(default)]
    pub focus: String,
    #[serde(default)]
    pub steps: Vec<PlanStep>,
    /// モデル明示呼び出し (`update_plan`) か、実行フェーズ自動要約かの識別
    #[serde(default)]
    pub auto_generated: bool,
}

/// チャットメッセージ（ツリーノード：`parent_id` でブランチ構造を表現）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    pub role: String,
    pub content: String,
    pub reasoning: Option<String>,
    #[serde(default)]
    pub images: Vec<ImageAttachment>,
    #[serde(default)]
    pub metrics: Option<MessageMetrics>,
    #[serde(default)]
    pub rag_sources: Vec<RagSourceHit>,
    #[serde(default)]
    pub tool_calls: Vec<ToolCallRecord>,
    #[serde(default)]
    pub task_progress: Option<TaskProgress>,
    #[serde(default)]
    pub route_decision: Option<crate::router::RouteDecision>,
    pub created_at: String,
    /// アクティブ経路描画用（フロントでの `< 1 / N >` ブランチ切替に使用、永続化不要）
    #[serde(default)]
    pub sibling_index: usize,
    #[serde(default)]
    pub sibling_count: usize,
    #[serde(default)]
    pub sibling_ids: Vec<String>,
}

/// セッション詳細（`messages` にはアクティブブランチ経路のメッセージ列、`all_nodes` には全ツリーノードを保持可能）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub title: String,
    pub model: String,
    pub params: ModelParams,
    /// フロントエンド描画用のアクティブブランチ経路（各メッセージに sibling 情報付与済み）
    pub messages: Vec<ChatMessage>,
    /// 内部ツリー全ノード（保存・インポート・ブランチ切替用）
    #[serde(default)]
    pub nodes: Vec<ChatMessage>,
    #[serde(default)]
    pub active_leaf_id: Option<String>,
    pub is_streaming: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub archived: bool,
    /// 一時チャット（ChatGPT Temporary Chat 相当: SQLite へ永続化しない）
    #[serde(default)]
    pub temporary: bool,
    pub created_at: String,
}

/// サイドバー一覧用サマリ
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub id: String,
    pub title: String,
    pub model: String,
    pub message_count: usize,
    pub is_streaming: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub temporary: bool,
    #[serde(default)]
    pub preview: String,
    pub created_at: String,
}

impl From<&Session> for SessionSummary {
    fn from(s: &Session) -> Self {
        let preview = s
            .messages
            .last()
            .map(|m| {
                let line = m.content.trim().lines().next().unwrap_or("");
                let short: String = line.chars().take(60).collect();
                if line.chars().count() > 60 {
                    format!("{}...", short)
                } else {
                    short
                }
            })
            .unwrap_or_default();

        Self {
            id: s.id.clone(),
            title: s.title.clone(),
            model: s.model.clone(),
            message_count: s.messages.len(),
            is_streaming: s.is_streaming,
            pinned: s.pinned,
            archived: s.archived,
            temporary: s.temporary,
            preview,
            created_at: s.created_at.clone(),
        }
    }
}

/// 接続診断結果
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionCheckResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub model_count: usize,
    pub models: Vec<String>,
    pub error: Option<String>,
    /// llama-server `/props` 等から自動取得した実効コンテキスト長 (`n_ctx`)
    #[serde(default)]
    pub server_ctx_size: Option<u32>,
}

/// 標準ローカル推論サーバー自動検出結果
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredServer {
    pub label: String,
    pub api_url: String,
    pub latency_ms: u64,
    pub models: Vec<String>,
    #[serde(default)]
    pub server_ctx_size: Option<u32>,
}

/// SQLite データベース統計情報
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DbStats {
    pub session_count: usize,
    pub message_count: usize,
    pub rag_chunk_count: usize,
    pub db_size_bytes: u64,
}

/// フロントエンド向けリアルタイム SSE ストリームイベント（`llm:stream`）
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    #[serde(rename_all = "camelCase")]
    Chunk {
        session_id: String,
        message_id: String,
        delta: String,
    },
    #[serde(rename_all = "camelCase")]
    Reasoning {
        session_id: String,
        message_id: String,
        delta: String,
    },
    #[serde(rename_all = "camelCase")]
    ToolActivity {
        session_id: String,
        message_id: String,
        record: ToolCallRecord,
    },
    #[serde(rename_all = "camelCase")]
    PlanUpdate {
        session_id: String,
        message_id: String,
        progress: TaskProgress,
    },
    #[serde(rename_all = "camelCase")]
    RouteDecision {
        session_id: String,
        message_id: String,
        route: crate::router::RouteClass,
        latency_ms: u64,
        applied_overrides: Vec<String>,
        fallback_reason: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Done {
        session_id: String,
        message_id: String,
        model: String,
        finish_reason: Option<String>,
        metrics: Option<MessageMetrics>,
    },
    #[serde(rename_all = "camelCase")]
    Aborted {
        session_id: String,
        message_id: String,
    },
    #[serde(rename_all = "camelCase")]
    Error {
        session_id: String,
        message_id: String,
        message: String,
    },
}

/// 末尾スラッシュおよび OpenAI SDK 互換の末尾 `/v1` を除去して `/v1/v1/...` 二重付与を防ぐ
pub fn strip_trailing_v1(raw: &str) -> &str {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.len() > 3 && trimmed[trimmed.len() - 3..].eq_ignore_ascii_case("/v1") {
        trimmed[..trimmed.len() - 3].trim_end_matches('/')
    } else {
        trimmed
    }
}

/// API ベース URL から OpenAI 互換エンドポイント (`chat/completions` / `models`) を構築する。
/// Google Gemini OpenAI 互換 (`.../v1beta/openai`) や独自バージョンパス (`.../v1beta`, `.../v2`, `.../v4`)
/// には `/v1` を重複付与せず `{base}/{resource}` を返す。
pub fn build_openai_endpoint(api_url: &str, resource: &str) -> String {
    let base = strip_trailing_v1(api_url);
    let res = resource.trim_start_matches('/');
    let lower = base.to_ascii_lowercase();
    let has_custom_versioned_base = lower.ends_with("/v1beta/openai")
        || lower.ends_with("/v1alpha/openai")
        || lower.ends_with("/v1beta")
        || lower.ends_with("/v1alpha")
        || lower.ends_with("/v2")
        || lower.ends_with("/v3")
        || lower.ends_with("/v4");
    if has_custom_versioned_base {
        format!("{}/{}", base, res)
    } else {
        format!("{}/v1/{}", base, res)
    }
}

/// 接続先 URL がローカル／LAN の推論サーバー（llama.cpp / LM Studio / Ollama 等）かを判定する。
/// クラウド OpenAI 互換 API（api.openai.com / generativelanguage.googleapis.com 等）では
/// llama.cpp 専用サンプラー拡張（min_p / dry_multiplier / mirostat / grammar 等）を自動除外して HTTP 400 を防ぐ。
pub fn is_local_llm_endpoint(api_url: &str) -> bool {
    let trimmed = api_url.trim();
    let Some(after_scheme) = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
    else {
        return false;
    };
    let authority = after_scheme.split('/').next().unwrap_or("");
    let host = authority
        .strip_prefix('[')
        .and_then(|s| s.split(']').next())
        .unwrap_or_else(|| authority.split(':').next().unwrap_or(authority))
        .to_ascii_lowercase();
    if matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1")
        || host.ends_with(".local")
        || host.ends_with(".lan")
    {
        return true;
    }
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        return ip.is_loopback() || ip.is_private();
    }
    if let Ok(ip6) = host.parse::<std::net::Ipv6Addr>() {
        return ip6.is_loopback();
    }
    false
}

/// API URL のスキーム検証および正規化（末尾スラッシュ・`/v1` 除去・クエリ/フラグメント/バックスラッシュ拒否）
pub fn validate_and_normalize_api_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("API URL cannot be empty".to_string());
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '?' | '#' | '\\'))
    {
        return Err("API URL contains invalid characters (whitespace, control, ?, #, or \\)".to_string());
    }

    let rest = if let Some(r) = trimmed.strip_prefix("http://") {
        r
    } else if let Some(r) = trimmed.strip_prefix("https://") {
        r
    } else {
        return Err("API URL must start with http:// or https://".to_string());
    };

    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty() || host.contains('@') {
        return Err("API URL contains an invalid host".to_string());
    }
    let host_only = host
        .strip_prefix('[')
        .and_then(|s| s.split(']').next())
        .unwrap_or_else(|| host.split(':').next().unwrap_or(host))
        .to_lowercase();
    // クラウドメタデータ (169.254.169.254 等のリンクローカル) および 0.0.0.0 への SSRF を遮断
    if host_only.starts_with("169.254.")
        || host_only == "0.0.0.0"
        || host_only == "metadata.google.internal"
    {
        return Err(
            "セキュリティ保護: リンクローカル / メタデータアドレス (169.254.x.x / 0.0.0.0) は指定できません"
                .to_string(),
        );
    }

    Ok(strip_trailing_v1(trimmed).to_string())
}

/// URL から `scheme://host[:port]` オリジン部分を抽出する（API キーの別オリジン誤転送防止用）
pub fn extract_url_origin(url: &str) -> String {
    let trimmed = url.trim();
    if let Some(idx) = trimmed.find("://") {
        let after = &trimmed[idx + 3..];
        let host_end = after.find('/').unwrap_or(after.len());
        trimmed[..idx + 3 + host_end].to_lowercase()
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_url_validation_normalizes_and_rejects_bad_schemes() {
        assert_eq!(
            validate_and_normalize_api_url(" http://127.0.0.1:8080/ ").unwrap(),
            "http://127.0.0.1:8080"
        );
        assert_eq!(
            validate_and_normalize_api_url("https://localhost:1234///").unwrap(),
            "https://localhost:1234"
        );
        // 末尾 `/v1`・`/v1/` は正規化して `/v1/v1` 二重付与 404 を防止（`/v1beta` 等は保持）
        assert_eq!(
            validate_and_normalize_api_url("http://127.0.0.1:1235/v1").unwrap(),
            "http://127.0.0.1:1235"
        );
        assert_eq!(
            validate_and_normalize_api_url("http://127.0.0.1:1236/V1/").unwrap(),
            "http://127.0.0.1:1236"
        );
        assert_eq!(
            validate_and_normalize_api_url("https://openrouter.ai/api/v1").unwrap(),
            "https://openrouter.ai/api"
        );
        assert_eq!(
            validate_and_normalize_api_url("http://127.0.0.1:8080/v1beta").unwrap(),
            "http://127.0.0.1:8080/v1beta"
        );
        // OpenAI / OpenRouter / Groq / Gemini OpenAI互換 / ローカルのエンドポイント組み立て検証
        assert_eq!(
            build_openai_endpoint("http://127.0.0.1:1235", "chat/completions"),
            "http://127.0.0.1:1235/v1/chat/completions"
        );
        assert_eq!(
            build_openai_endpoint("https://api.openai.com/v1", "chat/completions"),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            build_openai_endpoint("https://openrouter.ai/api/v1", "models"),
            "https://openrouter.ai/api/v1/models"
        );
        assert_eq!(
            build_openai_endpoint("https://api.groq.com/openai/v1", "chat/completions"),
            "https://api.groq.com/openai/v1/chat/completions"
        );
        assert_eq!(
            build_openai_endpoint(
                "https://generativelanguage.googleapis.com/v1beta/openai",
                "chat/completions"
            ),
            "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions"
        );
        assert_eq!(
            build_openai_endpoint("https://open.bigmodel.cn/api/paas/v4", "chat/completions"),
            "https://open.bigmodel.cn/api/paas/v4/chat/completions"
        );
        // ローカル vs クラウド判定
        assert!(is_local_llm_endpoint("http://127.0.0.1:1235"));
        assert!(is_local_llm_endpoint("http://localhost:11434/v1"));
        assert!(is_local_llm_endpoint("http://192.168.1.50:8080"));
        assert!(!is_local_llm_endpoint("https://api.openai.com/v1"));
        assert!(!is_local_llm_endpoint("https://openrouter.ai/api/v1"));
        assert!(!is_local_llm_endpoint(
            "https://generativelanguage.googleapis.com/v1beta/openai"
        ));
        assert!(validate_and_normalize_api_url("").is_err());
        assert!(validate_and_normalize_api_url("file:///etc/passwd").is_err());
        assert!(validate_and_normalize_api_url("http://").is_err());
    }

    #[test]
    fn model_params_validation_checks_all_extended_bounds() {
        assert!(ModelParams::default().validate().is_ok());
        assert!(ModelParams {
            temperature: f64::NAN,
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(ModelParams {
            top_p: 1.5,
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(ModelParams {
            top_k: Some(0),
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(ModelParams {
            min_p: Some(-0.1),
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(ModelParams {
            repeat_penalty: Some(5.0),
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(ModelParams {
            max_tokens: Some(0),
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(ModelParams {
            top_k: Some(40),
            min_p: Some(0.05),
            repeat_penalty: Some(1.06),
            seed: Some(42),
            grammar: Some("root ::= \"yes\" | \"no\"".to_string()),
            ..Default::default()
        }
        .validate()
        .is_ok());
    }

    #[test]
    fn server_launch_config_validation_checks_required_fields() {
        assert!(ServerLaunchConfig::default().validate().is_err());
        assert!(ServerLaunchConfig {
            binary_path: "C:/llama/llama-server.exe".to_string(),
            model_path: "C:/models/qwen.gguf".to_string(),
            port: 8080,
            ctx_size: 8192,
            kv_cache_type: "q8_0".to_string(),
            ..Default::default()
        }
        .validate()
        .is_ok());
        assert!(ServerLaunchConfig {
            binary_path: "C:/llama/llama-server.exe".to_string(),
            model_path: "C:/models/qwen.gguf".to_string(),
            kv_cache_type: "invalid_kv".to_string(),
            ..Default::default()
        }
        .validate()
        .is_err());
        // 任意実行ファイル (cmd.exe) や LAN 公開 host (0.0.0.0) は必ず拒否されること
        assert!(ServerLaunchConfig {
            binary_path: "C:/Windows/System32/cmd.exe".to_string(),
            model_path: "C:/models/qwen.gguf".to_string(),
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(ServerLaunchConfig {
            binary_path: "C:/llama/llama-server.exe".to_string(),
            model_path: "C:/models/qwen.gguf".to_string(),
            host: "0.0.0.0".to_string(),
            ..Default::default()
        }
        .validate()
        .is_err());
        // SSRF クラウドメタデータ (169.254.169.254) は拒否されること
        assert!(validate_and_normalize_api_url("http://169.254.169.254/latest/meta-data").is_err());
        assert!(validate_and_normalize_api_url("http://0.0.0.0:8080").is_err());
    }

    #[test]
    fn ui_preferences_validation_rejects_invalid_values() {
        assert!(UiPreferences::default().validate().is_ok());
        assert!(UiPreferences {
            theme: "sepia".to_string(),
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(UiPreferences {
            font_size: "xl".to_string(),
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(UiPreferences {
            language: "en".to_string(),
            ..Default::default()
        }
        .validate()
        .is_ok());
        assert!(UiPreferences {
            language: "fr".to_string(),
            ..Default::default()
        }
        .validate()
        .is_err());
    }

    #[test]
    fn image_attachment_rejects_mismatched_mime_or_svg_data_url() {
        let spoofed_svg = ImageAttachment {
            name: "evil.png".to_string(),
            mime_type: "image/png".to_string(),
            data_url: "data:image/svg+xml;base64,PHN2Zz4=".to_string(),
        };
        assert!(spoofed_svg.validate().is_err());

        let valid_png = ImageAttachment {
            name: "ok.png".to_string(),
            mime_type: "image/png".to_string(),
            data_url: "data:image/png;base64,iVBORw0KGgo=".to_string(),
        };
        assert!(valid_png.validate().is_ok());
    }

    #[test]
    fn api_url_and_server_host_reject_injection_and_control_chars() {
        assert!(validate_and_normalize_api_url("http://127.0.0.1:8080/v1\r\nX-Inject: 1").is_err());
        assert!(validate_and_normalize_api_url("http://user:pass@127.0.0.1:8080").is_err());
        assert!(ServerLaunchConfig {
            binary_path: "llama-server.exe".to_string(),
            model_path: "model.gguf".to_string(),
            host: "--evil-flag".to_string(),
            ..Default::default()
        }
        .validate()
        .is_err());
    }
}
