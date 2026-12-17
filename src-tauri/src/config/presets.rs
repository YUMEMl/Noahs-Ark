use serde::{Deserialize, Serialize};

/// 推論パラメータ（OpenAI 標準 + llama.cpp / LM Studio 相当の細密サンプリング・ペナルティ拡張）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelParams {
    pub temperature: f64,
    pub top_p: f64,
    /// Local llama.cpp chat-template control; None preserves the model template default.
    #[serde(default)]
    pub enable_thinking: Option<bool>,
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
    /// OpenAI 互換 Structured Outputs (`response_format: { type: "json_schema" }`) 向け JSON Schema 文字列
    #[serde(default)]
    pub response_format_json_schema: Option<String>,
}

impl Default for ModelParams {
    fn default() -> Self {
        Self {
            temperature: 0.7,
            top_p: 0.9,
            enable_thinking: None,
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
            response_format_json_schema: None,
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
        if let Some(ref schema_raw) = self.response_format_json_schema {
            let trimmed = schema_raw.trim();
            if !trimmed.is_empty() {
                if trimmed.len() > 32 * 1024 {
                    return Err("responseFormatJsonSchema must be <= 32 KiB".to_string());
                }
                let parsed: serde_json::Value = serde_json::from_str(trimmed)
                    .map_err(|e| format!("responseFormatJsonSchema is invalid JSON: {}", e))?;
                if !parsed.is_object() {
                    return Err("responseFormatJsonSchema must be a JSON Schema object".to_string());
                }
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
                repeat_last_n: Some(512),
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
                repeat_penalty: Some(1.05),
                repeat_last_n: Some(512),
                dry_multiplier: Some(0.5),
                dry_base: Some(1.75),
                dry_allowed_length: Some(3),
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
                repeat_last_n: Some(512),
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

const BUILTIN_CODE_REVIEW_JA: &str = "あなたは熟練のシステムエンジニアです。バグ・競合状態・メモリ安全性・セキュリティ脆弱性・エッジケースを最優先で指摘し、具体的な修正コードを提示してください。";
const BUILTIN_CODE_REVIEW_EN: &str = "You are a senior systems engineer. Prioritize identifying bugs, race conditions, memory safety issues, security vulnerabilities, and edge cases, and provide concrete fixed code.";
const BUILTIN_CONCISE_JA: &str = "前置きを省き、結論・根拠・具体例を簡潔な日本語の箇条書きで回答してください。不確かな事実を推測で補完せず、不明な点は明記してください。";
const BUILTIN_CONCISE_EN: &str = "Skip preambles and answer concisely using bullet points with conclusions, rationale, and concrete examples. Never fabricate uncertain facts; clearly state what is unknown.";

/// UI 言語 (`ja` / `en`) 切替時に、組み込みシステムプロンプトが選択されている場合は対応言語へ自動同期する。
/// ユーザーが独自に編集したカスタムプロンプトは一切変更しない。
pub fn sync_builtin_system_prompt_for_language(prompt: &str, language: &str) -> String {
    let trimmed = prompt.trim();
    let is_en = language.trim().eq_ignore_ascii_case("en");
    if is_en {
        if trimmed == BUILTIN_CODE_REVIEW_JA {
            return BUILTIN_CODE_REVIEW_EN.to_string();
        }
        if trimmed == BUILTIN_CONCISE_JA {
            return BUILTIN_CONCISE_EN.to_string();
        }
    } else {
        if trimmed == BUILTIN_CODE_REVIEW_EN {
            return BUILTIN_CODE_REVIEW_JA.to_string();
        }
        if trimmed == BUILTIN_CONCISE_EN {
            return BUILTIN_CONCISE_JA.to_string();
        }
    }
    prompt.to_string()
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
    /// 初回起動時の言語選択画面を完了済みか（既存 DB からのアップグレード時は serde 既定 true で再表示しない）
    #[serde(default = "default_true")]
    pub language_configured: bool,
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
    /// 新規インストールでは行番号なし。保存済みの設定はそのまま使う
    #[serde(default)]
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

pub(super) fn default_true() -> bool {
    true
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            accent: default_accent(),
            font_size: default_font_size(),
            language: default_language(),
            language_configured: true,
            sidebar_collapsed: false,
            right_drawer_open: false,
            show_status_bar: false,
            send_on_enter: true,
            auto_collapse_think: true,
            show_code_line_numbers: false,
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
    /// 検索対象から一時除外するドキュメントパスまたはフォルダコレクションパス一覧（空なら全登録ソース有効）
    #[serde(default)]
    pub disabled_sources: Vec<String>,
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
            disabled_sources: Vec::new(),
        }
    }
}

impl RagConfig {
    fn normalize_source_key(raw: &str) -> String {
        raw.trim()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_ascii_lowercase()
    }

    pub fn is_doc_enabled(&self, doc_path: &str) -> bool {
        if self.disabled_sources.is_empty() {
            return true;
        }
        let doc_key = Self::normalize_source_key(doc_path);
        for raw_dis in &self.disabled_sources {
            let dis = Self::normalize_source_key(raw_dis);
            if dis.is_empty() {
                continue;
            }
            if doc_key == dis || doc_key.starts_with(&format!("{}/", dis)) {
                return false;
            }
        }
        true
    }
}

