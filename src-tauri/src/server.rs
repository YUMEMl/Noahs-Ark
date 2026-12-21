use crate::config::{GgufModelEntry, ServerLaunchConfig, ServerStatus};
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::Emitter;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

pub const SERVER_LOG_EVENT_NAME: &str = "llm:server-log";
pub const SERVER_STATUS_EVENT_NAME: &str = "llm:server-status";
const MAX_LOG_LINES: usize = 300;
const HEALTH_POLL_INTERVAL_MS: u64 = 400;
// Large MoE GGUFs can take several minutes to cold-load before /health is ready.
const HEALTH_POLL_TIMEOUT_SECS: u64 = 300;

pub type SharedServer = Arc<Mutex<ServerManager>>;
pub type SharedChildHandle = Arc<std::sync::Mutex<Option<Child>>>;

/// アプリ終了時に同期的に停止するための管理ハンドル束（非同期ロック非依存）
#[derive(Clone)]
pub struct ExitCleanupHandles {
    main_child: SharedChildHandle,
    router_child: SharedChildHandle,
    auto_stop_on_exit: Arc<AtomicBool>,
}

impl ExitCleanupHandles {
    /// アプリ終了時に管理下の全子プロセスを確実に停止する（auto_stop_on_exit == false 時は温存）
    pub fn cleanup_on_exit(&self) {
        if !self.auto_stop_on_exit.load(Ordering::SeqCst) {
            return;
        }
        kill_child_sync(&self.main_child);
        kill_child_sync(&self.router_child);
    }
}

#[cfg(windows)]
mod win_job {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;

    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: u32 = 9;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;

    #[repr(C)]
    #[derive(Default)]
    struct JobObjectBasicLimitInformation {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct IoCounters {
        read_operation_count: u64,
        write_operation_count: u64,
        other_operation_count: u64,
        read_transfer_count: u64,
        write_transfer_count: u64,
        other_transfer_count: u64,
    }

    #[repr(C)]
    #[derive(Default)]
    struct JobObjectExtendedLimitInformation {
        basic_limit_information: JobObjectBasicLimitInformation,
        io_info: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(
            lp_job_attributes: *mut c_void,
            lp_name: *const u16,
        ) -> *mut c_void;
        fn SetInformationJobObject(
            h_job: *mut c_void,
            job_object_information_class: u32,
            lp_job_object_information: *const c_void,
            cb_job_object_information_length: u32,
        ) -> i32;
        fn AssignProcessToJobObject(h_job: *mut c_void, h_process: *mut c_void) -> i32;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    /// 親プロセス異常終了・タスクキル時でも子 llama-server を OS カーネル側で即座に終了させる Job Object
    pub struct KillOnCloseJob {
        handle: *mut c_void,
    }

    // Win32 HANDLE は他スレッドからの AssignProcessToJobObject / CloseHandle に対して安全に扱える
    unsafe impl Send for KillOnCloseJob {}
    unsafe impl Sync for KillOnCloseJob {}

    impl KillOnCloseJob {
        pub fn new() -> Option<Self> {
            let handle = unsafe { CreateJobObjectW(ptr::null_mut(), ptr::null()) };
            if handle.is_null() {
                return None;
            }
            let mut info = JobObjectExtendedLimitInformation::default();
            info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = unsafe {
                SetInformationJobObject(
                    handle,
                    JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                    (&info as *const JobObjectExtendedLimitInformation).cast::<c_void>(),
                    size_of::<JobObjectExtendedLimitInformation>() as u32,
                )
            };
            if ok == 0 {
                unsafe {
                    CloseHandle(handle);
                }
                return None;
            }
            Some(Self { handle })
        }

        pub fn assign_process(&self, process_handle: *mut c_void) -> bool {
            if process_handle.is_null() {
                return false;
            }
            unsafe { AssignProcessToJobObject(self.handle, process_handle) != 0 }
        }
    }

    impl Drop for KillOnCloseJob {
        fn drop(&mut self) {
            if !self.handle.is_null() {
                unsafe {
                    CloseHandle(self.handle);
                }
                self.handle = ptr::null_mut();
            }
        }
    }
}

pub struct ServerManager {
    main_child: SharedChildHandle,
    main_pid: Option<u32>,
    main_url: Option<String>,
    main_external: bool,

    router_child: SharedChildHandle,
    router_pid: Option<u32>,
    router_url: Option<String>,
    router_external: bool,

    phase: String,
    last_error: Option<String>,
    launch_gen: u64,
    /// このアプリが起動した主力・ルーターのコマンドライン引数（外部稼働・停止中は None）。
    /// 今の設定から作った引数と比べて「再起動しないと反映されない変更」を見つける。
    main_launch_args: Option<Vec<String>>,
    router_launch_args: Option<Vec<String>>,
    auto_stop_on_exit: Arc<AtomicBool>,
    logs: Arc<Mutex<VecDeque<String>>>,

    #[cfg(windows)]
    kill_job: Option<win_job::KillOnCloseJob>,
}

impl Default for ServerManager {
    fn default() -> Self {
        Self::new()
    }
}

/// アプリ終了時に非同期ロックと競合せず確実に子プロセスを停止する
pub fn kill_child_sync(handle: &SharedChildHandle) {
    if let Ok(mut guard) = handle.lock() {
        if let Some(mut child) = guard.take() {
            let _ = child.start_kill();
        }
    }
}

/// 指定ホスト・ポートが既に別プロセスによってリッスン中か事前検査する
pub async fn ensure_port_available(host: &str, port: u16) -> Result<(), String> {
    let probe_host = normalize_probe_host(host);
    let connect_fut = tokio::net::TcpStream::connect((probe_host, port));
    if let Ok(Ok(_stream)) =
        tokio::time::timeout(std::time::Duration::from_millis(250), connect_fut).await
    {
        return Err(crate::i18n::tr_fmt!(
            "ポート {} は既に別のプロセスが使用中です。二重起動と VRAM 枯渇を防ぐため起動を中止しました。",
            "Port {} is already in use by another process. The server was not started, to avoid a duplicate launch running out of VRAM.",
            port
        ));
    }
    Ok(())
}

fn normalize_probe_host(host: &str) -> &str {
    match host.trim() {
        "" | "0.0.0.0" => "127.0.0.1",
        "::" | "[::]" => "::1",
        other => other.trim_matches(['[', ']']),
    }
}

/// `llama-server` の `/health` が HTTP 200 かつ JSON `{"status":"ok"}` を返すか短時間プローブする
/// （無関係なローカル Web/SPA サーバーが 200 HTML を返すケースを誤検出しない）
pub async fn probe_llama_health(client: &reqwest::Client, base_url: &str) -> bool {
    let url = format!("{}/health", base_url.trim_end_matches('/'));
    let Ok(resp) = client
        .get(&url)
        .timeout(std::time::Duration::from_millis(600))
        .send()
        .await
    else {
        return false;
    };
    if !resp.status().is_success() {
        return false;
    }
    let Ok(bytes) = resp.bytes().await else {
        return false;
    };
    if bytes.len() > 4096 {
        return false;
    }
    serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|v| {
            v.get("status")
                .and_then(|s| s.as_str())
                .map(|s| s.eq_ignore_ascii_case("ok"))
        })
        .unwrap_or(false)
}

/// 既存稼働中の外部 `llama-server` にアタッチする前に `/props` でモデル一致および Vision 対応を検証する
pub async fn verify_external_llama_compatibility(
    client: &reqwest::Client,
    base_url: &str,
    cfg: &ServerLaunchConfig,
) -> Result<(), String> {
    let url = format!("{}/props", base_url.trim_end_matches('/'));
    let resp = client
        .get(&url)
        .timeout(std::time::Duration::from_millis(1200))
        .send()
        .await
        .map_err(|e| {
            crate::i18n::tr_fmt!(
                "ポート {} で応答中の外部プロセスから /props を取得できません ({})。別サービスがポートを使用中の可能性があります。",
                "Couldn't read /props from the process on port {} ({}). Another service may be using this port.",
                cfg.port, e
            )
        })?;
    if !resp.status().is_success() {
        return Err(crate::i18n::tr_fmt!(
            "ポート {} で別のサービスが稼働中です (/props HTTP {})。既存プロセスを停止するかポートを変更してください。",
            "Another service is running on port {} (/props HTTP {}). Stop it or choose a different port.",
            cfg.port,
            resp.status()
        ));
    }
    let json = resp.json::<serde_json::Value>().await.map_err(|_| {
        crate::i18n::tr_fmt!(
            "ポート {} で応答中のプロセスは互換 llama-server ではありません (/props JSON 解析失敗)。",
            "The process on port {} isn't a compatible llama-server (couldn't parse /props).",
            cfg.port
        )
    })?;

    if !cfg.router_mode && !cfg.model_path.trim().is_empty() {
        let remote_model = json
            .get("model_path")
            .and_then(|v| v.as_str())
            .or_else(|| {
                json.get("default_generation_settings")
                    .and_then(|s| s.get("model"))
                    .and_then(|v| v.as_str())
            })
            .map(str::trim)
            .filter(|s| !s.is_empty());

        if let Some(remote_raw) = remote_model {
            let expected_base = Path::new(cfg.model_path.trim())
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let remote_base = remote_raw
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(remote_raw)
                .to_ascii_lowercase();
            let alias_lower = cfg.model_alias.trim().to_ascii_lowercase();
            let matches_expected = (!expected_base.is_empty() && remote_base == expected_base)
                || (!alias_lower.is_empty() && remote_base == alias_lower);
            if !matches_expected {
                return Err(crate::i18n::tr_fmt!(
                    "ポート {} では別のモデル ({}) の外部 llama-server が動いています。モデルを切り替えるには、その外部プロセスを止めてください。",
                    "An external llama-server on port {} is serving a different model ({}). Stop it to switch models.",
                    cfg.port,
                    remote_base
                ));
            }
        }
    }

    if cfg.with_vision {
        let remote_vision = json
            .get("modalities")
            .and_then(|m| m.get("vision"))
            .and_then(|v| v.as_bool());
        if remote_vision == Some(false) {
            return Err(crate::i18n::tr_fmt!(
                "ポート {} の外部 llama-server は Vision（画像入力・--mmproj）なしで起動されています。その外部プロセスを止めてから、もう一度試してください。",
                "The external llama-server on port {} was started without image input (--mmproj). Stop it and try again.",
                cfg.port
            ));
        }
    }

    Ok(())
}

/// GGUF ファイル名から量子化・補助接尾辞を除いたモデル系統タグを抽出する。
/// `Noahs-Ark-9B` は `Qwen3.5-9B` 派生のため同一系統 `"qwen3.5-9b"` として正規化する。
/// `mmproj-model-f16.gguf` のようにモデル名を含まない汎用補助ファイルは `None` を返す。
pub fn extract_model_family_tag(path_or_name: &str) -> Option<String> {
    let base = path_or_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path_or_name)
        .trim();
    let stem = base
        .strip_suffix(".gguf")
        .or_else(|| base.strip_suffix(".GGUF"))
        .unwrap_or(base)
        .to_ascii_lowercase();
    if stem.is_empty() {
        return None;
    }
    let norm = stem.replace('_', "-");
    if norm.contains("noahs-ark-9b")
        || norm.contains("qwen3.5-9b")
        || norm.contains("qwen35-9b")
    {
        return Some("qwen3.5-9b".to_string());
    }

    let is_quant_or_role_token = |tok: &str| -> bool {
        if matches!(
            tok,
            "mmproj"
                | "dflash"
                | "draft"
                | "model"
                | "vision"
                | "projector"
                | "clip"
                | "gguf"
                | "instruct"
                | "it"
                | "chat"
                | "hf"
                | "f16"
                | "f32"
                | "fp16"
                | "bf16"
                | "q8"
                | "q4"
                | "q5"
                | "q6"
                | "q2"
                | "q3"
                | "0"
                | "1"
                | "k"
                | "m"
                | "s"
                | "l"
                | "xs"
                | "xxs"
                | "nl"
                | "ud"
                | "xl"
        ) {
            return true;
        }
        let q = tok.strip_prefix('i').unwrap_or(tok);
        if let Some(rest) = q.strip_prefix('q') {
            if !rest.is_empty() && rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                return true;
            }
        }
        false
    };

    let kept: Vec<&str> = stem
        .split(['-', '_'])
        .filter(|t| !t.is_empty() && !is_quant_or_role_token(t))
        .collect();
    if kept.is_empty() {
        None
    } else {
        Some(kept.join("-"))
    }
}

fn is_generic_shared_models_dir(dir: &Path) -> bool {
    let Some(name) = dir.file_name().and_then(|s| s.to_str()) else {
        return true;
    };
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        ""
            | "models"
            | "model"
            | "gguf"
            | "ggufs"
            | "downloads"
            | "download"
            | "desktop"
            | "documents"
            | "weights"
            | "llm"
            | "llms"
            | "cache"
            | "tmp"
            | "temp"
    )
}

/// GGUF ファイル名から、`Noahs-Ark-9B` と `Qwen3.5-9B` を同一視しない「個別モデル名タグ」を抽出する。
/// `mmproj` の自動選択で、互換な親系統より「そのモデル専用の mmproj」を優先するために使う。
fn extract_exact_model_stem_tag(path_or_name: &str) -> Option<String> {
    let base = path_or_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path_or_name)
        .trim();
    let stem = base
        .strip_suffix(".gguf")
        .or_else(|| base.strip_suffix(".GGUF"))
        .unwrap_or(base)
        .to_ascii_lowercase();
    if stem.is_empty() {
        return None;
    }
    let norm = stem.replace('_', "-");
    if norm.contains("noahs-ark-9b") {
        return Some("noahs-ark-9b".to_string());
    }
    if norm.contains("qwen3.5-9b") || norm.contains("qwen35-9b") {
        return Some("qwen3.5-9b".to_string());
    }
    extract_model_family_tag(path_or_name)
}

/// 検出済み GGUF 一覧から `main_path` に最も適した互換 `mmproj` を選ぶ。
/// 優先順位: (1) 個別モデル名一致 (`Noahs-Ark-9B` には `Noahs-Ark-9B-mmproj` を最優先)
///           (2) 主力 GGUF と同じ親フォルダ
///           (3) ファイルサイズ降順
pub fn pick_best_compatible_mmproj(
    main_path: &str,
    candidates: &[GgufModelEntry],
) -> Option<String> {
    let main_exact = extract_exact_model_stem_tag(main_path);
    let main_parent = Path::new(main_path.trim())
        .parent()
        .map(|p| p.to_string_lossy().replace('\\', "/").to_ascii_lowercase());

    candidates
        .iter()
        .filter(|e| {
            e.name.to_ascii_lowercase().contains("mmproj")
                && are_companion_ggufs_compatible(main_path, &e.path, true)
        })
        .max_by_key(|e| {
            let cand_exact = extract_exact_model_stem_tag(&e.path);
            let exact_match = main_exact.is_some() && main_exact == cand_exact;
            let cand_parent = Path::new(e.path.trim())
                .parent()
                .map(|p| p.to_string_lossy().replace('\\', "/").to_ascii_lowercase());
            let same_dir = main_parent.is_some() && main_parent == cand_parent;
            (exact_match, same_dir, e.size_mb)
        })
        .map(|e| e.path.clone())
}

/// 主力 GGUF と補助 GGUF（`mmproj` / `draft`）が互換かを判定する。
/// Model Hub のフラット共有フォルダ (`.../models`) に複数モデルが混在していても誤結合しない。
pub fn are_companion_ggufs_compatible(
    main_path: &str,
    companion_path: &str,
    is_mmproj: bool,
) -> bool {
    let m_trim = main_path.trim();
    let c_trim = companion_path.trim();
    if m_trim.is_empty() || c_trim.is_empty() {
        return false;
    }
    let m_path = Path::new(m_trim);
    let c_path = Path::new(c_trim);

    // 実ファイルが存在する場合は GGUF バイナリヘッダー（architecture / projection_dim == embedding_length）を最優先検査
    let header_compat = crate::gguf::inspect_gguf_companion_compat(m_path, c_path, is_mmproj);
    if header_compat == Some(false) {
        return false;
    }

    let main_tag = extract_model_family_tag(m_trim);
    let comp_tag = extract_model_family_tag(c_trim);

    match comp_tag {
        Some(ct) => {
            // 補助ファイル名に明示的なモデル系統名がある場合は系統一致が必須
            if main_tag.as_deref() == Some(ct.as_str()) {
                true
            } else {
                main_tag.is_none() && header_compat == Some(true)
            }
        }
        None => {
            // 汎用名 (mmproj-model-f16.gguf 等): 専用サブフォルダ内であれば同フォルダ一致、共有フラットフォルダでは GGUF ヘッダー一致を要求
            if header_compat == Some(true) {
                return true;
            }
            matches!(
                (m_path.parent(), c_path.parent()),
                (Some(mp), Some(cp)) if mp == cp && !is_generic_shared_models_dir(mp)
            )
        }
    }
}

/// 主力 `llama-server` の CLI 引数を組み立てる（単一モデル / 公式ルーターモード両対応）
pub fn build_main_server_args(cfg: &ServerLaunchConfig) -> Vec<String> {
    let host = if cfg.host.trim().is_empty() {
        "127.0.0.1"
    } else {
        cfg.host.trim()
    };
    let effective_ctx = cfg.effective_main_ctx_size();

    let mut args = if cfg.router_mode {
        let mut r = vec![
            "--models-dir".to_string(),
            cfg.models_dir.trim().to_string(),
            "--models-max".to_string(),
            cfg.models_max.clamp(1, 16).to_string(),
        ];
        let preset = cfg.models_preset_path.trim();
        if !preset.is_empty() {
            r.push("--models-preset".to_string());
            r.push(preset.to_string());
        }
        r.extend([
            "--host".to_string(),
            host.to_string(),
            "--port".to_string(),
            cfg.port.to_string(),
            "-c".to_string(),
            effective_ctx.to_string(),
            "-ngl".to_string(),
            cfg.gpu_layers.to_string(),
        ]);
        r
    } else {
        vec![
            "-m".to_string(),
            cfg.model_path.trim().to_string(),
            "--host".to_string(),
            host.to_string(),
            "--port".to_string(),
            cfg.port.to_string(),
            "-c".to_string(),
            effective_ctx.to_string(),
            "-ngl".to_string(),
            cfg.gpu_layers.to_string(),
        ]
    };

    if !cfg.kv_cache_type.trim().is_empty() && cfg.kv_cache_type != "f16" {
        args.push("-ctk".to_string());
        args.push(cfg.kv_cache_type.trim().to_string());
        args.push("-ctv".to_string());
        args.push(cfg.kv_cache_type.trim().to_string());
    }
    if cfg.flash_attn {
        args.push("-fa".to_string());
        args.push("on".to_string());
    }
    args.push("--jinja".to_string());
    args.push("-np".to_string());
    args.push("1".to_string());

    if cfg.sleep_idle_seconds > 0 {
        args.push("--sleep-idle-seconds".to_string());
        args.push(cfg.sleep_idle_seconds.clamp(1, 86_400).to_string());
    }
    if cfg.cache_reuse > 0 {
        args.push("--cache-reuse".to_string());
        args.push(cfg.cache_reuse.clamp(1, 65_536).to_string());
    }

    match cfg.normalized_spec_mode() {
        "ngram" => {
            args.push("--spec-type".to_string());
            args.push("ngram-simple".to_string());
            args.push("--spec-ngram-simple-size-n".to_string());
            args.push("4".to_string());
            args.push("--spec-ngram-simple-size-m".to_string());
            args.push("16".to_string());
        }
        mode @ ("dflash" | "dflash_ngram" | "draft") if !cfg.router_mode => {
            let draft = cfg.spec_draft_model_path.trim();
            if !draft.is_empty() {
                args.push("-md".to_string());
                args.push(draft.to_string());
                args.push("--spec-draft-ngl".to_string());
                args.push(cfg.gpu_layers.to_string());
                match mode {
                    "dflash" => {
                        args.push("--spec-type".to_string());
                        args.push("draft-dflash".to_string());
                        let n_max = if cfg.spec_draft_n_max > 0 {
                            cfg.spec_draft_n_max.clamp(1, 32)
                        } else {
                            8
                        };
                        args.push("--spec-draft-n-max".to_string());
                        args.push(n_max.to_string());
                    }
                    "dflash_ngram" => {
                        args.push("--spec-type".to_string());
                        args.push("draft-dflash,ngram-simple".to_string());
                        args.push("--spec-ngram-simple-size-n".to_string());
                        args.push("4".to_string());
                        args.push("--spec-ngram-simple-size-m".to_string());
                        args.push("16".to_string());
                        let n_max = if cfg.spec_draft_n_max > 0 {
                            cfg.spec_draft_n_max.clamp(1, 32)
                        } else {
                            8
                        };
                        args.push("--spec-draft-n-max".to_string());
                        args.push(n_max.to_string());
                    }
                    "draft" => {
                        args.push("--spec-type".to_string());
                        args.push("draft-simple".to_string());
                        if cfg.spec_draft_n_max > 0 {
                            args.push("--spec-draft-n-max".to_string());
                            args.push(cfg.spec_draft_n_max.clamp(1, 32).to_string());
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }

    if !cfg.router_mode {
        let alias = cfg.model_alias.trim();
        if !alias.is_empty() {
            args.push("--alias".to_string());
            args.push(alias.to_string());
        }
        if cfg.with_vision && !cfg.mmproj_path.trim().is_empty() {
            args.push("--mmproj".to_string());
            args.push(cfg.mmproj_path.trim().to_string());
        }
    }
    args
}

/// 126M 意図分類ルーター用 `llama-server` の CLI 引数を組み立てる
/// 起動したコマンドの記録：実行ファイルのパスを先頭に置き、引数を続ける。
/// 引数だけでなく実行ファイルを差し替えたときも、再起動が必要だと分かるようにする。
pub fn launch_command(cfg: &ServerLaunchConfig, args: Vec<String>) -> Vec<String> {
    let mut command = Vec::with_capacity(args.len() + 1);
    command.push(cfg.binary_path.trim().to_string());
    command.extend(args);
    command
}

/// 起動時のコマンド（`launch_command`）と、今の設定から作るコマンドを比べる。
/// このアプリが起動したプロセスだけを見る（外部で動いているサーバーは、このアプリからは再起動できない）。
pub fn launch_args_outdated(
    main_launched: Option<&[String]>,
    router_launched: Option<&[String]>,
    router_external: bool,
    cfg: &ServerLaunchConfig,
) -> bool {
    if let Some(main) = main_launched {
        if main != launch_command(cfg, build_main_server_args(cfg)).as_slice() {
            return true;
        }
    }
    match router_launched {
        Some(router) => {
            !cfg.launch_router
                || router != launch_command(cfg, build_router_server_args(cfg)).as_slice()
        }
        // ルーターをオンにしたが、まだ起動していない（主力もこのアプリが起動していなければ判定しない）
        None => main_launched.is_some() && cfg.launch_router && !router_external,
    }
}

pub fn build_router_server_args(cfg: &ServerLaunchConfig) -> Vec<String> {
    let host = if cfg.host.trim().is_empty() {
        "127.0.0.1"
    } else {
        cfg.host.trim()
    };
    let mut args = vec![
        "-m".to_string(),
        cfg.router_model_path.trim().to_string(),
        "-c".to_string(),
        "2048".to_string(),
        "-np".to_string(),
        "1".to_string(),
        "--jinja".to_string(),
        "--host".to_string(),
        host.to_string(),
        "--port".to_string(),
        cfg.router_port.to_string(),
    ];
    let alias = cfg.router_alias.trim();
    if !alias.is_empty() {
        args.push("--alias".to_string());
        args.push(alias.to_string());
    }
    if cfg.router_cpu_only {
        // --device none で CUDA コンテキスト確保 (~163 MiB) も抑止し GPU VRAM 増分 0 MiB を保証
        args.push("-ngl".to_string());
        args.push("0".to_string());
        args.push("--device".to_string());
        args.push("none".to_string());
    } else {
        args.push("-ngl".to_string());
        args.push("99".to_string());
    }
    args
}

/// 汎用ローカル環境から `llama-server` バイナリを探索する（環境変数 → PATH → 同梱/標準フォルダ）
fn find_llama_server_binary() -> Option<PathBuf> {
    if let Ok(env_bin) = std::env::var("LLM_DESKTOP_LLAMA_SERVER") {
        let p = PathBuf::from(env_bin.trim());
        if p.is_file() {
            return Some(p);
        }
    }

    // Model Hub で 1 クリック導入した管理ランタイムを優先検出
    if let Ok(app_data) = std::env::var("APPDATA") {
        let managed_root = PathBuf::from(&app_data)
            .join("io.github.yumeml.noahs-ark")
            .join("runtime")
            .join("llama-cpp");
        if let Some(managed_bin) = crate::runtime_hub::find_installed_managed_runtime(&managed_root)
        {
            return Some(managed_bin);
        }
    }

    let bin_names: &[&str] = if cfg!(windows) {
        &["llama-server.exe", "llama-server"]
    } else {
        &["llama-server"]
    };

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in bin_names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            for name in bin_names {
                candidates.push(exe_dir.join(name));
                candidates.push(exe_dir.join("bin").join(name));
            }
        }
    }
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        for name in bin_names {
            candidates.push(
                PathBuf::from(&local_app)
                    .join("llm-desktop")
                    .join("bin")
                    .join(name),
            );
        }
    }
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        for name in bin_names {
            candidates.push(
                PathBuf::from(&home)
                    .join("tools")
                    .join("llama.cpp")
                    .join("bin")
                    .join(name),
            );
        }
    }

    candidates.into_iter().find(|p| p.is_file())
}

/// ローカル環境から 3-Tier / ローカル推論の既定構成を自動検出する（ハードコード個人パス不使用・完全ポータブル）
///
/// 探索優先順:
/// 1. 環境変数 `LLM_DESKTOP_LLAMA_SERVER` / `LLM_DESKTOP_MAIN_MODEL` / `LLM_DESKTOP_ROUTER_MODEL` / `LLM_DESKTOP_MMPROJ`
/// 2. `PATH`・実行ファイル隣接 `bin/`・`%LOCALAPPDATA%/llm-desktop`・`LLM_DESKTOP_MODELS_DIR`・LM Studio モデルフォルダ
pub fn detect_three_tier_preset() -> Option<ServerLaunchConfig> {
    let binary_path = find_llama_server_binary()?.to_string_lossy().to_string();

    let mut discovered_ggufs: Vec<GgufModelEntry> = Vec::new();
    if let Ok(models_dir) = std::env::var("LLM_DESKTOP_MODELS_DIR") {
        if !models_dir.trim().is_empty() {
            discovered_ggufs.extend(scan_gguf_models(Some(models_dir.trim())));
        }
    }
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            let local_models = exe_dir.join("models");
            if local_models.is_dir() {
                discovered_ggufs.extend(scan_gguf_models(local_models.to_str()));
            }
        }
    }
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        let app_models = PathBuf::from(&local_app).join("llm-desktop").join("models");
        if app_models.is_dir() {
            discovered_ggufs.extend(scan_gguf_models(app_models.to_str()));
        }
    }
    discovered_ggufs.extend(scan_gguf_models(None));

    // パス重複排除しつつサイズ降順で安定ソート
    let mut seen = std::collections::HashSet::new();
    discovered_ggufs.retain(|e| seen.insert(e.path.to_lowercase()));
    discovered_ggufs.sort_by(|a, b| b.size_mb.cmp(&a.size_mb).then_with(|| a.name.cmp(&b.name)));

    let env_file = |key: &str| -> Option<String> {
        std::env::var(key)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && Path::new(s).is_file())
    };

    let is_mmproj = |name: &str| name.to_ascii_lowercase().contains("mmproj");
    let is_draft_hint = |name: &str| {
        let lower = name.to_ascii_lowercase();
        lower.contains("dflash") || lower.contains("draft")
    };
    let is_router_hint = |name: &str, size_mb: u64| {
        let lower = name.to_ascii_lowercase();
        size_mb > 0
            && size_mb <= 512
            && !is_draft_hint(name)
            && (lower.contains("router") || lower.contains("126m") || lower.contains("scratch"))
    };

    let is_noahs_ark_main = |name: &str| {
        let lower = name.to_ascii_lowercase();
        lower.contains("noahs-ark-9b") && !is_mmproj(name) && !is_draft_hint(name)
    };

    let model_path = env_file("LLM_DESKTOP_MAIN_MODEL")
        .or_else(|| {
            // 公式 Noah's Ark 9B GGUF が導入済みなら他社大型 35B 等より優先選択する
            discovered_ggufs
                .iter()
                .find(|e| is_noahs_ark_main(&e.name))
                .map(|e| e.path.clone())
        })
        .or_else(|| {
            discovered_ggufs
                .iter()
                .find(|e| {
                    !is_mmproj(&e.name)
                        && !is_draft_hint(&e.name)
                        && !is_router_hint(&e.name, e.size_mb)
                })
                .map(|e| e.path.clone())
        })?;

    let detected_mmproj = env_file("LLM_DESKTOP_MMPROJ")
        .filter(|mm| are_companion_ggufs_compatible(&model_path, mm, true))
        .or_else(|| pick_best_compatible_mmproj(&model_path, &discovered_ggufs))
        .unwrap_or_default();

    let detected_router = env_file("LLM_DESKTOP_ROUTER_MODEL").or_else(|| {
        discovered_ggufs
            .iter()
            .find(|e| is_router_hint(&e.name, e.size_mb) && e.path != model_path)
            .map(|e| e.path.clone())
    });
    let has_router = detected_router.is_some();

    let compatible_vision = !detected_mmproj.is_empty();

    let model_alias = Path::new(&model_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| {
            s.chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                .take(48)
                .collect::<String>()
        })
        .filter(|s| !s.is_empty() && !s.starts_with('-'))
        .unwrap_or_else(|| "local-model".to_string());

    Some(ServerLaunchConfig {
        binary_path,
        model_path,
        host: "127.0.0.1".to_string(),
        port: 1235,
        ctx_size: 32768,
        gpu_layers: 99,
        kv_cache_type: "q8_0".to_string(),
        flash_attn: true,
        auto_start: true,
        auto_stop_on_exit: true,
        model_alias,
        with_vision: compatible_vision,
        mmproj_path: detected_mmproj,
        launch_router: has_router,
        router_model_path: detected_router.unwrap_or_default(),
        router_port: 1236,
        router_alias: "noahs-ark-router-126m".to_string(),
        router_cpu_only: compatible_vision && has_router,
        ..Default::default()
    })
}

fn spawn_llama_process(
    bin: &Path,
    args: &[String],
    kill_on_drop: bool,
    #[cfg(windows)] kill_job: Option<&win_job::KillOnCloseJob>,
) -> Result<Child, String> {
    let mut cmd = Command::new(bin);
    if let Some(bin_dir) = bin.parent().filter(|p| p.is_dir()) {
        // DLL 検索順序ハイジャック防止＋ggml-cuda.dll 等の確実なロードのため実行ファイル自身のフォルダを CWD に固定
        cmd.current_dir(bin_dir);
    }
    cmd.args(args)
        // 最新 llama-server の既定 CORS ワイルドカード (*) をループバック限定へ引き締める（旧版は無害に無視）
        .env("LLAMA_ARG_CORS_ORIGINS", "http://127.0.0.1,http://localhost")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(kill_on_drop);

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let child = cmd
        .spawn()
        .map_err(|e| crate::i18n::tr_fmt!("llama-server の起動に失敗しました: {}","Couldn't start llama-server: {}", e))?;

    #[cfg(windows)]
    if kill_on_drop {
        if let (Some(job), Some(raw)) = (kill_job, child.raw_handle()) {
            let _ = job.assign_process(raw);
        }
    }

    Ok(child)
}

impl ServerManager {
    pub fn new() -> Self {
        Self {
            main_child: Arc::new(std::sync::Mutex::new(None)),
            main_pid: None,
            main_url: None,
            main_external: false,
            router_child: Arc::new(std::sync::Mutex::new(None)),
            router_pid: None,
            router_url: None,
            router_external: false,
            phase: "stopped".to_string(),
            last_error: None,
            launch_gen: 0,
            main_launch_args: None,
            router_launch_args: None,
            auto_stop_on_exit: Arc::new(AtomicBool::new(true)),
            logs: Arc::new(Mutex::new(VecDeque::with_capacity(MAX_LOG_LINES))),
            #[cfg(windows)]
            kill_job: win_job::KillOnCloseJob::new(),
        }
    }

    pub fn exit_cleanup_handles(&self) -> ExitCleanupHandles {
        ExitCleanupHandles {
            main_child: Arc::clone(&self.main_child),
            router_child: Arc::clone(&self.router_child),
            auto_stop_on_exit: Arc::clone(&self.auto_stop_on_exit),
        }
    }

    pub fn set_auto_stop_on_exit(&self, enabled: bool) {
        self.auto_stop_on_exit.store(enabled, Ordering::SeqCst);
    }

    fn has_managed_main(&self) -> bool {
        self.main_child.lock().map(|g| g.is_some()).unwrap_or(false)
    }

    fn has_managed_router(&self) -> bool {
        self.router_child
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false)
    }

    /// 今の設定で起動し直すとコマンドラインが変わるか（＝保存した変更がまだ効いていないか）。
    pub fn restart_pending(&mut self, cfg: &ServerLaunchConfig) -> bool {
        self.refresh_exited();
        launch_args_outdated(
            self.main_launch_args.as_deref(),
            self.router_launch_args.as_deref(),
            self.router_external,
            cfg,
        )
    }

    pub async fn status(&mut self) -> ServerStatus {
        self.refresh_exited();
        let logs = self.logs.lock().await.iter().cloned().collect();
        let main_running = self.has_managed_main() || self.main_external;
        let router_running = self.has_managed_router() || self.router_external;
        ServerStatus {
            running: main_running,
            pid: self.main_pid,
            url: self.main_url.clone(),
            logs,
            phase: self.phase.clone(),
            main_external: self.main_external,
            router_running,
            router_external: self.router_external,
            router_pid: self.router_pid,
            router_url: self.router_url.clone(),
            last_error: self.last_error.clone(),
        }
    }

    fn refresh_exited(&mut self) {
        if let Ok(mut guard) = self.main_child.lock() {
            if let Some(child) = guard.as_mut() {
                if let Ok(Some(exit_status)) = child.try_wait() {
                    *guard = None;
                    self.main_pid = None;
                    self.main_launch_args = None;
                    if self.phase == "starting" || self.phase == "ready" {
                        self.phase = "error".to_string();
                        self.last_error = Some(crate::i18n::tr_fmt!(
                            "主力 llama-server が予期せず終了しました ({})",
                            "The main llama-server exited unexpectedly ({})",
                            exit_status
                        ));
                    }
                }
            }
        }
        if let Ok(mut guard) = self.router_child.lock() {
            if let Some(child) = guard.as_mut() {
                if let Ok(Some(exit_status)) = child.try_wait() {
                    *guard = None;
                    self.router_pid = None;
                    self.router_launch_args = None;
                    if self.phase == "starting" {
                        self.phase = "error".to_string();
                        self.last_error = Some(crate::i18n::tr_fmt!(
                            "126M ルーター llama-server が予期せず終了しました ({})",
                            "The routing llama-server exited unexpectedly ({})",
                            exit_status
                        ));
                    }
                }
            }
        }
        if !self.has_managed_main() && !self.main_external && self.phase == "ready" {
            self.phase = "stopped".to_string();
        }
    }

    /// 主力サーバー（＋任意で 126M ルーター）を起動し、非同期ヘルスチェックで準備完了を通知する
    pub async fn start_managed(
        shared: &SharedServer,
        app: &tauri::AppHandle,
        http_client: &reqwest::Client,
        cfg: &ServerLaunchConfig,
    ) -> Result<ServerStatus, String> {
        cfg.validate()?;

        let host = if cfg.host.trim().is_empty() {
            "127.0.0.1"
        } else {
            cfg.host.trim()
        };
        let main_url = format!("http://{}:{}", host, cfg.port);
        let router_url = if cfg.launch_router {
            Some(format!("http://{}:{}", host, cfg.router_port))
        } else {
            None
        };

        // 外部稼働チェックはロック外で実行する（UI ブロック防止）
        let main_already_healthy = probe_llama_health(http_client, &main_url).await;
        if main_already_healthy {
            verify_external_llama_compatibility(http_client, &main_url, cfg).await?;
        } else {
            ensure_port_available(host, cfg.port).await?;
        }

        let router_already_healthy = if let Some(ref rurl) = router_url {
            let ok = probe_llama_health(http_client, rurl).await;
            if !ok {
                ensure_port_available(host, cfg.router_port).await?;
            }
            ok
        } else {
            false
        };

        let bin = Path::new(cfg.binary_path.trim());
        let need_spawn_any =
            !main_already_healthy || (cfg.launch_router && !router_already_healthy);
        if need_spawn_any && !bin.is_file() {
            return Err(crate::i18n::tr_fmt!("実行ファイルが見つかりません: {}","Executable not found: {}", bin.display()));
        }
        if !main_already_healthy {
            if cfg.router_mode {
                let models_dir = Path::new(cfg.models_dir.trim());
                if crate::tools::is_symlink_or_junction(models_dir) {
                    return Err(crate::i18n::tr_fmt!(
                        "[SECURITY_BLOCKED] シンボリックリンク/ジャンクションのモデルフォルダは使用できません: {}",
                        "[SECURITY_BLOCKED] A symlinked or junctioned model folder can't be used: {}",
                        cfg.models_dir.trim()
                    ));
                }
                if !models_dir.is_dir() {
                    return Err(crate::i18n::tr_fmt!(
                        "ルーターモードの GGUF モデルフォルダが見つかりません: {}",
                        "GGUF model folder for router mode not found: {}",
                        cfg.models_dir.trim()
                    ));
                }
                if !cfg.models_preset_path.trim().is_empty() {
                    let preset_path = Path::new(cfg.models_preset_path.trim());
                    if crate::tools::is_symlink_or_junction(preset_path) {
                        return Err(crate::i18n::tr_fmt!(
                            "[SECURITY_BLOCKED] シンボリックリンク/ジャンクションのプリセットファイルは使用できません: {}",
                            "[SECURITY_BLOCKED] A symlinked or junctioned preset file can't be used: {}",
                            cfg.models_preset_path.trim()
                        ));
                    }
                    if !preset_path.is_file() {
                        return Err(crate::i18n::tr_fmt!(
                            "プリセット INI ファイルが見つかりません: {}",
                            "Preset INI file not found: {}",
                            cfg.models_preset_path.trim()
                        ));
                    }
                }
            } else {
                if !Path::new(cfg.model_path.trim()).is_file() {
                    return Err(crate::i18n::tr_fmt!(
                        "GGUF モデルが見つかりません: {}",
                        "GGUF model not found: {}",
                        cfg.model_path.trim()
                    ));
                }
                if cfg.with_vision && !Path::new(cfg.mmproj_path.trim()).is_file() {
                    return Err(crate::i18n::tr_fmt!(
                        "Vision mmproj ファイルが見つかりません: {}",
                        "Vision mmproj file not found: {}",
                        cfg.mmproj_path.trim()
                    ));
                }
                if cfg.uses_draft_model() {
                    let draft_path = Path::new(cfg.spec_draft_model_path.trim());
                    if crate::tools::is_symlink_or_junction(draft_path) {
                        return Err(crate::i18n::tr_fmt!(
                            "[SECURITY_BLOCKED] シンボリックリンク/ジャンクションのドラフトモデルは使用できません: {}",
                            "[SECURITY_BLOCKED] A symlinked or junctioned draft model can't be used: {}",
                            cfg.spec_draft_model_path.trim()
                        ));
                    }
                    if !draft_path.is_file() {
                        return Err(crate::i18n::tr_fmt!(
                            "ドラフト GGUF モデルが見つかりません: {}",
                            "Draft GGUF model not found: {}",
                            cfg.spec_draft_model_path.trim()
                        ));
                    }
                }
            }
        }
        if cfg.launch_router
            && !router_already_healthy
            && !Path::new(cfg.router_model_path.trim()).is_file()
        {
            return Err(crate::i18n::tr_fmt!(
                "ルーター GGUF モデルが見つかりません: {}",
                "Routing GGUF model not found: {}",
                cfg.router_model_path.trim()
            ));
        }

        let (status, watch_gen, watch_main, watch_router) = {
            let mut mgr = shared.lock().await;
            mgr.refresh_exited();
            if mgr.has_managed_main() || mgr.has_managed_router() {
                return Err(crate::i18n::pick(
                    "ローカルサーバーはすでに動いています。先に停止してください。",
                    "The local server is already running. Stop it first.",
                )
                .to_string());
            }

            mgr.set_auto_stop_on_exit(cfg.auto_stop_on_exit);
            mgr.launch_gen = mgr.launch_gen.wrapping_add(1);
            let current_gen = mgr.launch_gen;
            mgr.last_error = None;
            mgr.main_external = false;
            mgr.router_external = false;
            mgr.main_pid = None;
            mgr.router_pid = None;
            mgr.main_launch_args = None;
            mgr.router_launch_args = None;

            {
                let mut logs = mgr.logs.lock().await;
                logs.clear();
            }

            // 1) 126M ルーターを先に起動（軽量かつ高速起動）
            let mut spawned_router_url: Option<String> = None;
            if let Some(ref rurl) = router_url {
                if router_already_healthy {
                    mgr.router_external = true;
                    mgr.router_url = Some(rurl.clone());
                    let mut logs = mgr.logs.lock().await;
                    push_log_bounded(
                        &mut logs,
                        format!(
                            "[launcher] router already healthy externally at {} (attached, will not stop on exit)",
                            rurl
                        ),
                    );
                } else {
                    let r_args = build_router_server_args(cfg);
                    #[cfg(windows)]
                    let mut child = spawn_llama_process(
                        bin,
                        &r_args,
                        cfg.auto_stop_on_exit,
                        mgr.kill_job.as_ref(),
                    )?;
                    #[cfg(not(windows))]
                    let mut child = spawn_llama_process(bin, &r_args, cfg.auto_stop_on_exit)?;

                    let pid = child.id();
                    if let Some(stdout) = child.stdout.take() {
                        spawn_log_reader(app.clone(), Arc::clone(&mgr.logs), stdout, "router:out");
                    }
                    if let Some(stderr) = child.stderr.take() {
                        spawn_log_reader(app.clone(), Arc::clone(&mgr.logs), stderr, "router:err");
                    }
                    if let Ok(mut guard) = mgr.router_child.lock() {
                        *guard = Some(child);
                    }
                    mgr.router_pid = pid;
                    mgr.router_launch_args = Some(launch_command(cfg, r_args));
                    mgr.router_url = Some(rurl.clone());
                    spawned_router_url = Some(rurl.clone());
                    let mode_label = if cfg.router_cpu_only {
                        "CPU 0MiB"
                    } else {
                        "GPU"
                    };
                    let mut logs = mgr.logs.lock().await;
                    push_log_bounded(
                        &mut logs,
                        format!(
                            "[launcher] started 126M router PID={:?} at {} ({})",
                            pid, rurl, mode_label
                        ),
                    );
                }
            } else {
                mgr.router_url = None;
            }

            // 2) 主力 9B サーバーを起動
            let mut spawned_main_url: Option<String> = None;
            if main_already_healthy {
                mgr.main_external = true;
                mgr.main_url = Some(main_url.clone());
                let mut logs = mgr.logs.lock().await;
                push_log_bounded(
                    &mut logs,
                    format!(
                        "[launcher] main already healthy externally at {} (attached, will not stop on exit)",
                        main_url
                    ),
                );
            } else {
                let effective_ctx = cfg.effective_main_ctx_size();
                if effective_ctx != cfg.ctx_size {
                    let mut logs = mgr.logs.lock().await;
                    push_log_bounded(
                        &mut logs,
                        format!(
                            "[auto-tune] Vision + GPU router: capped main ctx {} -> {} to preserve >1.2 GiB VRAM",
                            cfg.ctx_size, effective_ctx
                        ),
                    );
                }
                let m_args = build_main_server_args(cfg);
                #[cfg(windows)]
                let spawn_res = spawn_llama_process(
                    bin,
                    &m_args,
                    cfg.auto_stop_on_exit,
                    mgr.kill_job.as_ref(),
                );
                #[cfg(not(windows))]
                let spawn_res = spawn_llama_process(bin, &m_args, cfg.auto_stop_on_exit);

                let mut child = match spawn_res {
                    Ok(c) => c,
                    Err(err) => {
                        // 主力起動に失敗した場合は直前に起動した管理下ルーターもロールバック停止する
                        kill_child_sync(&mgr.router_child);
                        mgr.router_pid = None;
                        mgr.router_launch_args = None;
                        mgr.phase = "error".to_string();
                        mgr.last_error = Some(err.clone());
                        let st = mgr.status().await;
                        let _ = app.emit(SERVER_STATUS_EVENT_NAME, &st);
                        return Err(err);
                    }
                };

                let pid = child.id();
                if let Some(stdout) = child.stdout.take() {
                    spawn_log_reader(app.clone(), Arc::clone(&mgr.logs), stdout, "main:out");
                }
                if let Some(stderr) = child.stderr.take() {
                    spawn_log_reader(app.clone(), Arc::clone(&mgr.logs), stderr, "main:err");
                }
                if let Ok(mut guard) = mgr.main_child.lock() {
                    *guard = Some(child);
                }
                mgr.main_pid = pid;
                mgr.main_launch_args = Some(launch_command(cfg, m_args));
                mgr.main_url = Some(main_url.clone());
                spawned_main_url = Some(main_url.clone());
                let mut logs = mgr.logs.lock().await;
                push_log_bounded(
                    &mut logs,
                    format!(
                        "[launcher] started main PID={:?} at {} (ctx={}, vision={})",
                        pid, main_url, effective_ctx, cfg.with_vision
                    ),
                );
            }

            let all_ready_immediately =
                spawned_main_url.is_none() && spawned_router_url.is_none();
            mgr.phase = if all_ready_immediately {
                "ready".to_string()
            } else {
                "starting".to_string()
            };

            let snapshot = mgr.status().await;
            let _ = app.emit(SERVER_STATUS_EVENT_NAME, &snapshot);
            (snapshot, current_gen, spawned_main_url, spawned_router_url)
        };

        if watch_main.is_some() || watch_router.is_some() {
            spawn_readiness_watcher(
                Arc::clone(shared),
                app.clone(),
                http_client.clone(),
                watch_gen,
                watch_main,
                watch_router,
            );
        }

        Ok(status)
    }

    pub async fn stop(&mut self, app: Option<&tauri::AppHandle>) -> Result<ServerStatus, String> {
        self.launch_gen = self.launch_gen.wrapping_add(1);

        let mut stopped_any = false;
        let main_taken = self.main_child.lock().ok().and_then(|mut g| g.take());
        if let Some(mut child) = main_taken {
            let _ = child.start_kill();
            let _ = child.wait().await;
            stopped_any = true;
        }
        let router_taken = self.router_child.lock().ok().and_then(|mut g| g.take());
        if let Some(mut child) = router_taken {
            let _ = child.start_kill();
            let _ = child.wait().await;
            stopped_any = true;
        }

        if stopped_any {
            let mut logs = self.logs.lock().await;
            push_log_bounded(
                &mut logs,
                "[launcher] managed llama-server process(es) stopped (VRAM released)".to_string(),
            );
        }

        self.main_pid = None;
        self.router_pid = None;
        self.main_launch_args = None;
        self.router_launch_args = None;
        self.main_external = false;
        self.router_external = false;
        self.phase = "stopped".to_string();
        self.last_error = None;

        let snapshot = self.status().await;
        if let Some(handle) = app {
            let _ = handle.emit(SERVER_STATUS_EVENT_NAME, &snapshot);
        }
        Ok(snapshot)
    }
}

fn spawn_readiness_watcher(
    shared: SharedServer,
    app: tauri::AppHandle,
    http_client: reqwest::Client,
    expected_gen: u64,
    main_url: Option<String>,
    router_url: Option<String>,
) {
    tauri::async_runtime::spawn(async move {
        let deadline =
            tokio::time::Instant::now() + std::time::Duration::from_secs(HEALTH_POLL_TIMEOUT_SECS);
        let mut main_ready = main_url.is_none();
        let mut router_ready = router_url.is_none();

        while tokio::time::Instant::now() < deadline {
            // 1) ロック外でヘルスプローブ
            if !router_ready {
                if let Some(ref url) = router_url {
                    if probe_llama_health(&http_client, url).await {
                        router_ready = true;
                    }
                }
            }
            if !main_ready {
                if let Some(ref url) = main_url {
                    if probe_llama_health(&http_client, url).await {
                        main_ready = true;
                    }
                }
            }

            // 2) 短時間ロックで世代一致・早期クラッシュ・完了状態を確認
            let done = {
                let mut mgr = shared.lock().await;
                if mgr.launch_gen != expected_gen {
                    return;
                }
                mgr.refresh_exited();
                if mgr.phase == "error" {
                    let st = mgr.status().await;
                    let _ = app.emit(SERVER_STATUS_EVENT_NAME, &st);
                    return;
                }
                if main_ready && router_ready {
                    mgr.phase = "ready".to_string();
                    {
                        let mut logs = mgr.logs.lock().await;
                        push_log_bounded(
                            &mut logs,
                            "[launcher] all managed servers ready (/health 200)".to_string(),
                        );
                    }
                    let st = mgr.status().await;
                    let _ = app.emit(SERVER_STATUS_EVENT_NAME, &st);
                    true
                } else {
                    false
                }
            };

            if done {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(HEALTH_POLL_INTERVAL_MS)).await;
        }

        // タイムアウト到達
        let mut mgr = shared.lock().await;
        if mgr.launch_gen != expected_gen {
            return;
        }
        mgr.phase = "error".to_string();
        mgr.last_error = Some(crate::i18n::tr_fmt!(
            "サーバー起動がタイムアウトしました (mainReady={}, routerReady={})",
            "Timed out waiting for the server to start (mainReady={}, routerReady={})",
            main_ready, router_ready
        ));
        {
            let mut logs = mgr.logs.lock().await;
            push_log_bounded(
                &mut logs,
                format!(
                    "[launcher] startup timeout (mainReady={}, routerReady={})",
                    main_ready, router_ready
                ),
            );
        }
        let st = mgr.status().await;
        let _ = app.emit(SERVER_STATUS_EVENT_NAME, &st);
    });
}

fn push_log_bounded(logs: &mut VecDeque<String>, line: String) {
    if logs.len() >= MAX_LOG_LINES {
        logs.pop_front();
    }
    logs.push_back(line);
}

const MAX_SINGLE_LOG_LINE_BYTES: usize = 8192;

/// 非 UTF-8（日本語 Windows の CP932 パス等）や改行なし長大出力が含まれても
/// パイプ読み取りを一切停止せず、8 KB 上限で安全に 1 行ずつ取り出す
async fn read_next_lossy_log_line<R>(
    reader: &mut BufReader<R>,
    line_buf: &mut Vec<u8>,
    stream_label: &'static str,
) -> Option<String>
where
    R: tokio::io::AsyncRead + Unpin,
{
    loop {
        let chunk = match reader.fill_buf().await {
            Ok([]) => {
                if line_buf.is_empty() {
                    return None;
                }
                if line_buf.last() == Some(&b'\r') {
                    line_buf.pop();
                }
                let formatted =
                    format!("[{}] {}", stream_label, String::from_utf8_lossy(line_buf));
                line_buf.clear();
                return Some(formatted);
            }
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        };
        let should_emit = if let Some(pos) = chunk.iter().position(|&b| b == b'\n') {
            let room = MAX_SINGLE_LOG_LINE_BYTES.saturating_sub(line_buf.len());
            line_buf.extend_from_slice(&chunk[..pos.min(room)]);
            reader.consume(pos + 1);
            true
        } else {
            let chunk_len = chunk.len();
            let room = MAX_SINGLE_LOG_LINE_BYTES.saturating_sub(line_buf.len());
            line_buf.extend_from_slice(&chunk[..chunk_len.min(room)]);
            reader.consume(chunk_len);
            line_buf.len() >= MAX_SINGLE_LOG_LINE_BYTES
        };
        if should_emit {
            if line_buf.last() == Some(&b'\r') {
                line_buf.pop();
            }
            let formatted = format!("[{}] {}", stream_label, String::from_utf8_lossy(line_buf));
            line_buf.clear();
            return Some(formatted);
        }
    }
}

fn spawn_log_reader<R>(
    app: tauri::AppHandle,
    logs: Arc<Mutex<VecDeque<String>>>,
    reader: R,
    stream_label: &'static str,
) where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tauri::async_runtime::spawn(async move {
        let mut reader = BufReader::new(reader);
        let mut line_buf: Vec<u8> = Vec::with_capacity(512);
        while let Some(formatted) =
            read_next_lossy_log_line(&mut reader, &mut line_buf, stream_label).await
        {
            {
                let mut guard = logs.lock().await;
                push_log_bounded(&mut guard, formatted.clone());
            }
            let _ = app.emit(SERVER_LOG_EVENT_NAME, &formatted);
        }
    });
}

/// 指定ディレクトリ（または LM Studio 等の標準モデルディレクトリ）から `.gguf` ファイルを自動検出する
pub fn scan_gguf_models(custom_dir: Option<&str>) -> Vec<GgufModelEntry> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(dir) = custom_dir.map(str::trim).filter(|s| !s.is_empty()) {
        roots.push(PathBuf::from(dir));
    } else {
        if let Ok(app_data) = std::env::var("APPDATA") {
            let app_data_path = PathBuf::from(app_data);
            roots.push(
                app_data_path
                    .join("io.github.yumeml.noahs-ark")
                    .join("models"),
            );
            roots.push(app_data_path.join("com.llmdesktop.app").join("models"));
        }
        if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
            let home_path = PathBuf::from(home);
            roots.push(home_path.join(".lmstudio").join("models"));
            roots.push(home_path.join(".cache").join("lm-studio").join("models"));
        }
    }

    let mut found = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = roots
        .into_iter()
        .filter(|p| p.exists())
        .map(|p| (p, 0))
        .collect();

    while let Some((dir, depth)) = stack.pop() {
        if depth > 6 || found.len() >= 200 {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            if ft.is_dir() {
                stack.push((path, depth + 1));
            } else if ft.is_file() {
                let is_gguf = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("gguf"))
                    .unwrap_or(false);
                if is_gguf {
                    let size_mb = fs::metadata(&path)
                        .map(|m| m.len() / (1024 * 1024))
                        .unwrap_or(0);
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("model.gguf")
                        .to_string();
                    found.push(GgufModelEntry {
                        name,
                        path: path.to_string_lossy().to_string(),
                        size_mb,
                    });
                }
            }
        }
    }

    found.sort_by(|a, b| b.size_mb.cmp(&a.size_mb).then_with(|| a.name.cmp(&b.name)));
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn scans_gguf_files_recursively_and_ignores_other_extensions() {
        let dir = std::env::temp_dir().join(format!("llm_desktop_gguf_{}", uuid::Uuid::new_v4()));
        let nested = dir.join("author").join("repo");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("qwen3.6-q4.gguf"), vec![0u8; 1024]).unwrap();
        fs::write(nested.join("readme.md"), "not a model").unwrap();

        let models = scan_gguf_models(Some(dir.to_str().unwrap()));
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].name, "qwen3.6-q4.gguf");

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn port_collision_guard_rejects_already_listening_port() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let err = ensure_port_available("127.0.0.1", port).await.unwrap_err();
        assert!(err.contains(&port.to_string()));
        assert!(err.contains("使用中"));

        drop(listener);
        assert!(ensure_port_available("127.0.0.1", port).await.is_ok());
    }

    #[test]
    fn builds_3tier_main_and_router_args_with_vision_vram_autotune_and_cpu_router() {
        let cfg = ServerLaunchConfig {
            binary_path: "C:/llama/llama-server.exe".to_string(),
            model_path: "C:/models/main.gguf".to_string(),
            host: "127.0.0.1".to_string(),
            port: 1235,
            ctx_size: 32768,
            gpu_layers: 99,
            kv_cache_type: "q8_0".to_string(),
            flash_attn: true,
            auto_start: true,
            auto_stop_on_exit: true,
            model_alias: "mimo-9b-orpo".to_string(),
            with_vision: true,
            mmproj_path: "C:/models/mmproj.gguf".to_string(),
            launch_router: true,
            router_model_path: "C:/models/router.gguf".to_string(),
            router_port: 1236,
            router_alias: "scratch-126m-v2".to_string(),
            router_cpu_only: false,
            ..Default::default()
        };
        assert!(cfg.validate().is_ok());
        // Vision + GPU router auto-caps 32768 -> 24576 to preserve >1.2 GiB VRAM on 11GB GPU
        assert_eq!(cfg.effective_main_ctx_size(), 24576);
        let main_args = build_main_server_args(&cfg);
        assert!(main_args.windows(2).any(|w| w == ["-c", "24576"]));
        assert!(main_args.windows(2).any(|w| w == ["--alias", "mimo-9b-orpo"]));
        assert!(main_args
            .windows(2)
            .any(|w| w == ["--mmproj", "C:/models/mmproj.gguf"]));
        assert!(main_args.windows(2).any(|w| w == ["-fa", "on"]));
        assert!(main_args.windows(2).any(|w| w == ["-np", "1"]));

        let router_gpu_args = build_router_server_args(&cfg);
        assert!(router_gpu_args.windows(2).any(|w| w == ["-ngl", "99"]));
        assert!(!router_gpu_args.iter().any(|a| a == "--device"));

        let cpu_cfg = ServerLaunchConfig {
            router_cpu_only: true,
            ..cfg
        };
        // Vision + CPU router keeps full 32768 ctx
        assert_eq!(cpu_cfg.effective_main_ctx_size(), 32768);
        let router_cpu_args = build_router_server_args(&cpu_cfg);
        assert!(router_cpu_args.windows(2).any(|w| w == ["-ngl", "0"]));
        assert!(router_cpu_args.windows(2).any(|w| w == ["--device", "none"]));
    }

    #[test]
    fn detects_saved_settings_that_need_a_restart() {
        let cfg = ServerLaunchConfig {
            binary_path: "C:/llama/llama-server.exe".to_string(),
            model_path: "C:/models/main.gguf".to_string(),
            port: 1235,
            ctx_size: 32768,
            ..Default::default()
        };
        let launched = launch_command(&cfg, build_main_server_args(&cfg));

        // 起動時と同じ設定なら再起動は不要。主力を起動していなければ判定しない
        assert!(!launch_args_outdated(Some(&launched), None, false, &cfg));
        assert!(!launch_args_outdated(None, None, false, &ServerLaunchConfig::default()));

        // 引数に出る設定を変えたら再起動が必要
        let mut bigger_ctx = cfg.clone();
        bigger_ctx.ctx_size = 65536;
        assert!(launch_args_outdated(Some(&launched), None, false, &bigger_ctx));

        // 引数に出ない設定（終了時に止めるか）は再起動不要
        let mut stop_on_exit = cfg.clone();
        stop_on_exit.auto_stop_on_exit = !cfg.auto_stop_on_exit;
        assert!(!launch_args_outdated(Some(&launched), None, false, &stop_on_exit));

        // ルーターをオンにしたのに未起動なら再起動が必要。外部で動いていれば不要
        let mut with_router = cfg.clone();
        with_router.launch_router = true;
        with_router.router_model_path = "C:/models/router.gguf".to_string();
        with_router.router_port = 1240;
        assert!(launch_args_outdated(Some(&launched), None, false, &with_router));
        assert!(!launch_args_outdated(Some(&launched), None, true, &with_router));

        // 起動中のルーターをオフにしたら再起動が必要
        let router_args = launch_command(&with_router, build_router_server_args(&with_router));
        assert!(!launch_args_outdated(Some(&launched), Some(&router_args), false, &with_router));
        assert!(launch_args_outdated(Some(&launched), Some(&router_args), false, &cfg));

        // 実行ファイルを差し替えたら、引数が同じでも再起動が必要
        let mut other_binary = cfg.clone();
        other_binary.binary_path = "C:/llama-new/llama-server.exe".to_string();
        assert!(launch_args_outdated(Some(&launched), None, false, &other_binary));

        // 主力は外部で動いていて、ルーターだけこのアプリが起動した場合もルーターの変更を検出する
        assert!(!launch_args_outdated(None, Some(&router_args), false, &with_router));
        let mut moved_router = with_router.clone();
        moved_router.router_port = 1241;
        assert!(launch_args_outdated(None, Some(&router_args), false, &moved_router));
    }

    #[test]
    fn rejects_alias_flag_injection_and_duplicate_router_port() {
        let mut cfg = ServerLaunchConfig {
            binary_path: "C:/llama/llama-server.exe".to_string(),
            model_path: "C:/models/main.gguf".to_string(),
            port: 1235,
            launch_router: true,
            router_model_path: "C:/models/router.gguf".to_string(),
            router_port: 1235,
            ..Default::default()
        };
        assert!(cfg.validate().is_err());

        cfg.router_port = 1236;
        cfg.model_alias = "--evil-flag".to_string();
        assert!(cfg.validate().is_err());

        cfg.model_alias = "mimo-9b-orpo".to_string();
        cfg.router_alias = "bad space".to_string();
        assert!(cfg.validate().is_err());

        cfg.router_alias = "scratch-126m-v2".to_string();
        assert!(cfg.validate().is_ok());
    }

    #[tokio::test]
    async fn health_probe_detects_200_vs_503_and_closed_port() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base_url = format!("http://127.0.0.1:{}", port);

        let server = tokio::spawn(async move {
            // 1st request -> 200 OK
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 512];
                let _ = sock.read(&mut buf).await;
                let _ = sock
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 15\r\nConnection: close\r\n\r\n{\"status\":\"ok\"}")
                    .await;
            }
            // 2nd request -> 503 Service Unavailable (loading model)
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 512];
                let _ = sock.read(&mut buf).await;
                let _ = sock
                    .write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                    .await;
            }
        });

        let client = crate::state::build_app_http_client();
        assert!(probe_llama_health(&client, &base_url).await);
        assert!(!probe_llama_health(&client, &base_url).await);
        let _ = server.await;
        // After listener drops -> false
        assert!(!probe_llama_health(&client, &base_url).await);
    }

    #[test]
    fn builds_speculative_decoding_and_cache_reuse_args_and_validates_security() {
        let base = ServerLaunchConfig {
            binary_path: "C:/llama/llama-server.exe".to_string(),
            model_path: "C:/models/noahs-ark-9b-q4.gguf".to_string(),
            port: 1235,
            gpu_layers: 99,
            ..Default::default()
        };

        // 1) Default ("off") omits all speculative & cache-reuse flags
        assert!(base.validate().is_ok());
        let off_args = build_main_server_args(&base);
        assert!(!off_args.iter().any(|a| a.starts_with("--spec-") || a == "-md" || a == "--cache-reuse"));

        // 2) N-gram fast edit + cache_reuse
        let ngram_cfg = ServerLaunchConfig {
            spec_mode: "ngram".to_string(),
            cache_reuse: 256,
            ..base.clone()
        };
        assert!(ngram_cfg.validate().is_ok());
        let ngram_args = build_main_server_args(&ngram_cfg);
        assert!(ngram_args.windows(2).any(|w| w == ["--spec-type", "ngram-simple"]));
        assert!(ngram_args.windows(2).any(|w| w == ["--spec-ngram-simple-size-n", "4"]));
        assert!(ngram_args.windows(2).any(|w| w == ["--spec-ngram-simple-size-m", "16"]));
        assert!(ngram_args.windows(2).any(|w| w == ["--cache-reuse", "256"]));
        assert!(!ngram_args.iter().any(|a| a == "-md"));

        // 3) DFlash auto n-max (defaults to 8 instead of llama-server's 3) and explicit n-max
        let dflash_cfg = ServerLaunchConfig {
            spec_mode: "dflash".to_string(),
            spec_draft_model_path: "C:/models/Qwen3.5-9B-DFlash.gguf".to_string(),
            ..base.clone()
        };
        assert!(dflash_cfg.validate().is_ok());
        let dflash_args = build_main_server_args(&dflash_cfg);
        assert!(dflash_args.windows(2).any(|w| w == ["-md", "C:/models/Qwen3.5-9B-DFlash.gguf"]));
        assert!(dflash_args.windows(2).any(|w| w == ["--spec-type", "draft-dflash"]));
        assert!(dflash_args.windows(2).any(|w| w == ["--spec-draft-ngl", "99"]));
        assert!(dflash_args.windows(2).any(|w| w == ["--spec-draft-n-max", "8"]));

        // 4) Stacked DFlash + N-gram with explicit n-max=15 and CPU-only gpu_layers=0
        let stacked_cfg = ServerLaunchConfig {
            spec_mode: "dflash_ngram".to_string(),
            spec_draft_model_path: "C:/models/Qwen3.5-9B-DFlash.gguf".to_string(),
            spec_draft_n_max: 15,
            gpu_layers: 0,
            ..base.clone()
        };
        assert!(stacked_cfg.validate().is_ok());
        let stacked_args = build_main_server_args(&stacked_cfg);
        assert!(stacked_args.windows(2).any(|w| w == ["--spec-type", "draft-dflash,ngram-simple"]));
        assert!(stacked_args.windows(2).any(|w| w == ["--spec-draft-n-max", "15"]));
        assert!(stacked_args.windows(2).any(|w| w == ["--spec-draft-ngl", "0"]));
        assert!(stacked_args.windows(2).any(|w| w == ["--spec-ngram-simple-size-n", "4"]));

        // 5) Standard draft-simple
        let draft_cfg = ServerLaunchConfig {
            spec_mode: "draft".to_string(),
            spec_draft_model_path: "C:/models/Qwen3.5-0.8B-Q4_K_M.gguf".to_string(),
            spec_draft_n_max: 0,
            ..base.clone()
        };
        assert!(draft_cfg.validate().is_ok());
        let draft_args = build_main_server_args(&draft_cfg);
        assert!(draft_args.windows(2).any(|w| w == ["--spec-type", "draft-simple"]));
        assert!(!draft_args.iter().any(|a| a == "--spec-draft-n-max"));

        // 6) Router mode omits single-model -md cleanly while permitting ngram + cache-reuse
        let router_dflash = ServerLaunchConfig {
            router_mode: true,
            models_dir: "C:/models".to_string(),
            spec_mode: "dflash".to_string(),
            spec_draft_model_path: String::new(),
            cache_reuse: 512,
            ..base.clone()
        };
        assert!(router_dflash.validate().is_ok());
        let router_args = build_main_server_args(&router_dflash);
        assert!(!router_args.iter().any(|a| a == "-md" || a == "--spec-type"));
        assert!(router_args.windows(2).any(|w| w == ["--cache-reuse", "512"]));

        // 7) Security & boundary rejections
        assert!(ServerLaunchConfig {
            spec_mode: "draft-dflash;rm -rf".to_string(),
            ..base.clone()
        }
        .validate()
        .is_err());
        assert!(ServerLaunchConfig {
            spec_mode: "dflash".to_string(),
            spec_draft_model_path: String::new(),
            ..base.clone()
        }
        .validate()
        .is_err());
        assert!(ServerLaunchConfig {
            spec_mode: "dflash".to_string(),
            spec_draft_model_path: r"\\evil-server\share\draft.gguf".to_string(),
            ..base.clone()
        }
        .validate()
        .is_err());
        assert!(ServerLaunchConfig {
            spec_mode: "dflash".to_string(),
            spec_draft_model_path: "--evil.gguf".to_string(),
            ..base.clone()
        }
        .validate()
        .is_err());
        assert!(ServerLaunchConfig {
            spec_mode: "dflash".to_string(),
            spec_draft_model_path: "C:/models/draft.bin".to_string(),
            ..base.clone()
        }
        .validate()
        .is_err());
        assert!(ServerLaunchConfig {
            spec_draft_n_max: 64,
            ..base.clone()
        }
        .validate()
        .is_err());
        assert!(ServerLaunchConfig {
            cache_reuse: 100_000,
            ..base.clone()
        }
        .validate()
        .is_err());

        // 8) Legacy JSON backward compatibility (missing new keys)
        let legacy_json = serde_json::json!({
            "binaryPath": "C:/llama/llama-server.exe",
            "modelPath": "C:/models/main.gguf"
        });
        let parsed: ServerLaunchConfig = serde_json::from_value(legacy_json).unwrap();
        assert_eq!(parsed.normalized_spec_mode(), "off");
        assert_eq!(parsed.spec_draft_model_path, "");
        assert_eq!(parsed.spec_draft_n_max, 0);
        assert_eq!(parsed.cache_reuse, 0);
    }

    #[cfg(windows)]
    #[test]
    fn windows_kill_on_close_job_object_creates_cleanly() {
        let job = win_job::KillOnCloseJob::new();
        assert!(job.is_some());
    }

    #[test]
    fn companion_gguf_compatibility_prevents_flat_models_dir_mismatch() {
        // 1) Model Hub フラット共有フォルダ (.../models): Noah's Ark 9B と Qwen3.5 9B 系は一致、無関係な Llama / Gemma には誤結合しない
        let hub_noah = "C:/Users/demo/AppData/Roaming/io.github.yumeml.noahs-ark/models/Noahs-Ark-9B-Q4_K_M.gguf";
        let hub_mmproj = "C:/Users/demo/AppData/Roaming/io.github.yumeml.noahs-ark/models/Noahs-Ark-9B-mmproj-F16.gguf";
        let hub_dflash = "C:/Users/demo/AppData/Roaming/io.github.yumeml.noahs-ark/models/Qwen3.5-9B-DFlash-Q4_K_M.gguf";
        let hub_llama = "C:/Users/demo/AppData/Roaming/io.github.yumeml.noahs-ark/models/Llama-3.2-3B-Instruct-Q4_K_M.gguf";
        let hub_generic_mmproj = "C:/Users/demo/AppData/Roaming/io.github.yumeml.noahs-ark/models/mmproj-model-f16.gguf";

        assert!(are_companion_ggufs_compatible(hub_noah, hub_mmproj, true));
        assert!(are_companion_ggufs_compatible(hub_noah, hub_dflash, false));
        assert!(!are_companion_ggufs_compatible(hub_llama, hub_mmproj, true));
        assert!(!are_companion_ggufs_compatible(hub_llama, hub_dflash, false));
        assert!(!are_companion_ggufs_compatible(hub_llama, hub_generic_mmproj, true));

        // 2) LM Studio 専用リポジトリサブフォルダ内の汎用 mmproj-model-f16.gguf は引き続き一致
        let lms_gemma = "C:/Users/demo/.lmstudio/models/ggml-org/gemma-3-12b-it-GGUF/gemma-3-12b-it-Q4_K_M.gguf";
        let lms_mmproj = "C:/Users/demo/.lmstudio/models/ggml-org/gemma-3-12b-it-GGUF/mmproj-model-f16.gguf";
        assert!(are_companion_ggufs_compatible(lms_gemma, lms_mmproj, true));
        // ただし専用サブフォルダ内でも別系統名が明記された mmproj は拒否
        let lms_wrong_mmproj = "C:/Users/demo/.lmstudio/models/ggml-org/gemma-3-12b-it-GGUF/Noahs-Ark-9B-mmproj-F16.gguf";
        assert!(!are_companion_ggufs_compatible(lms_gemma, lms_wrong_mmproj, true));

        // 3) Qwen3.5 系のより大きな BF16 mmproj が別フォルダにあっても、Noahs-Ark-9B には専用/同フォルダの mmproj を最優先選択する
        let noah_main = "C:/Users/demo/.lmstudio/models/y0mes/Noahs-Ark-9B-GGUF/Noahs-Ark-9B-Q4_K_M.gguf";
        let qwen_main = "C:/Users/demo/.lmstudio/models/lmstudio-community/Qwen3.5-9B-GGUF/Qwen3.5-9B-Q4_K_M.gguf";
        let candidates = vec![
            GgufModelEntry {
                name: "mmproj-Qwen3.5-9B-BF16.gguf".to_string(),
                path: "C:/Users/demo/.lmstudio/models/lmstudio-community/Qwen3.5-9B-GGUF/mmproj-Qwen3.5-9B-BF16.gguf".to_string(),
                size_mb: 879,
            },
            GgufModelEntry {
                name: "Noahs-Ark-9B-mmproj-F16.gguf".to_string(),
                path: "C:/Users/demo/.lmstudio/models/y0mes/Noahs-Ark-9B-GGUF/Noahs-Ark-9B-mmproj-F16.gguf".to_string(),
                size_mb: 875,
            },
        ];
        assert_eq!(
            pick_best_compatible_mmproj(noah_main, &candidates).as_deref(),
            Some("C:/Users/demo/.lmstudio/models/y0mes/Noahs-Ark-9B-GGUF/Noahs-Ark-9B-mmproj-F16.gguf")
        );
        assert_eq!(
            pick_best_compatible_mmproj(qwen_main, &candidates).as_deref(),
            Some("C:/Users/demo/.lmstudio/models/lmstudio-community/Qwen3.5-9B-GGUF/mmproj-Qwen3.5-9B-BF16.gguf")
        );
    }

    #[tokio::test]
    async fn log_reader_drains_non_utf8_cp932_bytes_without_stopping() {
        // Shift-JIS "モデル" (0x83 0x82 0x83 0x66 0x83 0x8B) を含む行の後も後続ログが欠落しないことを検証
        let mut raw = Vec::new();
        raw.extend_from_slice(b"loading path C:\\Users\\");
        raw.extend_from_slice(&[0x83, 0x82, 0x83, 0x66, 0x83, 0x8B]);
        raw.extend_from_slice(b"\\model.gguf\r\n");
        raw.extend_from_slice(b"server is listening on http://127.0.0.1:1235\n");

        let mut reader = BufReader::new(std::io::Cursor::new(raw));
        let mut buf = Vec::new();
        let mut collected = Vec::new();
        while let Some(line) = read_next_lossy_log_line(&mut reader, &mut buf, "main:err").await {
            collected.push(line);
        }

        assert_eq!(collected.len(), 2);
        assert!(collected[0].starts_with("[main:err] loading path"));
        assert_eq!(
            collected[1],
            "[main:err] server is listening on http://127.0.0.1:1235"
        );
    }

    #[tokio::test]
    async fn external_attach_verifies_props_model_and_vision_modality() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base_url = format!("http://127.0.0.1:{}", port);

        let server = tokio::spawn(async move {
            let responses = [
                // 1) 一致モデル + Vision 有効 -> OK
                r#"{"model_path":"C:\\models\\Noahs-Ark-9B-Q4_K_M.gguf","modalities":{"vision":true}}"#,
                // 2) 一致モデルだが Vision 無効 -> with_vision=true 時に拒否
                r#"{"model_path":"C:\\models\\Noahs-Ark-9B-Q4_K_M.gguf","modalities":{"vision":false}}"#,
                // 3) 別モデルが稼働中 -> 拒否
                r#"{"model_path":"C:\\models\\Llama-3.2-3B-Q4_K_M.gguf","modalities":{"vision":true}}"#,
            ];
            for body in responses {
                if let Ok((mut sock, _)) = listener.accept().await {
                    let mut buf = [0u8; 512];
                    let _ = sock.read(&mut buf).await;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                }
            }
        });

        let client = crate::state::build_app_http_client();
        let cfg = ServerLaunchConfig {
            binary_path: "C:/llama/llama-server.exe".to_string(),
            model_path: "D:/hub/Noahs-Ark-9B-Q4_K_M.gguf".to_string(),
            port,
            with_vision: true,
            mmproj_path: "D:/hub/Noahs-Ark-9B-mmproj-F16.gguf".to_string(),
            ..Default::default()
        };

        assert!(verify_external_llama_compatibility(&client, &base_url, &cfg)
            .await
            .is_ok());
        let err_no_vision = verify_external_llama_compatibility(&client, &base_url, &cfg)
            .await
            .unwrap_err();
        assert!(err_no_vision.contains("Vision"));

        let err_wrong_model = verify_external_llama_compatibility(&client, &base_url, &cfg)
            .await
            .unwrap_err();
        assert!(err_wrong_model.contains("llama-3.2-3b-q4_k_m.gguf"));

        let _ = server.await;
    }
}
