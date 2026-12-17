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

/// Where a URL's host is, for the Offline Lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostClass {
    /// This PC: `localhost`, 127.0.0.0/8, `::1`.
    Loopback,
    /// Another device on the local network: 10/8, 172.16/12, 192.168/16, IPv6 unique-local
    /// (fc00::/7) and link-local (fe80::/10), and `.local` / `.lan` names.
    Lan,
    /// Anything else, including names that need DNS and 169.254/16 (cloud metadata).
    Remote,
}

fn url_host(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let after_scheme = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))?;
    let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let host = authority
        .strip_prefix('[')
        .and_then(|s| s.split(']').next())
        .unwrap_or_else(|| authority.split(':').next().unwrap_or(authority));
    Some(host.trim_end_matches('.').to_ascii_lowercase())
}

/// Classify a URL's host from its text only (no DNS lookup, so a name can't be made to
/// look local later). Unparseable URLs count as remote.
pub fn classify_host(url: &str) -> HostClass {
    let Some(host) = url_host(url) else {
        return HostClass::Remote;
    };
    if host == "localhost" {
        return HostClass::Loopback;
    }
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        if ip.is_loopback() {
            return HostClass::Loopback;
        }
        return if ip.is_private() {
            HostClass::Lan
        } else {
            HostClass::Remote
        };
    }
    if let Ok(ip6) = host.parse::<std::net::Ipv6Addr>() {
        if ip6.is_loopback() {
            return HostClass::Loopback;
        }
        let first = ip6.segments()[0];
        let unique_local = (first & 0xfe00) == 0xfc00;
        let link_local = (first & 0xffc0) == 0xfe80;
        return if unique_local || link_local {
            HostClass::Lan
        } else {
            HostClass::Remote
        };
    }
    if host.ends_with(".local") || host.ends_with(".lan") {
        return HostClass::Lan;
    }
    HostClass::Remote
}

/// The one rule for outbound requests under the Offline Lock. Every check that depends on
/// a URL goes through `allows`; actions that always reach the internet (Hugging Face,
/// updates, opening links) check `offline` directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkPolicy {
    pub offline: bool,
    /// Under the Offline Lock, whether other devices on the local network may be reached.
    pub allow_lan: bool,
}

impl NetworkPolicy {
    pub fn allows(self, url: &str) -> bool {
        if !self.offline {
            return true;
        }
        match classify_host(url) {
            HostClass::Loopback => true,
            HostClass::Lan => self.allow_lan,
            HostClass::Remote => false,
        }
    }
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

/// Bearer API キーを HTTP リクエストへ付与して安全かを判定する。
/// 非ローカルの平文 `http://` エンドポイントへの Bearer 送出（盗聴によるシークレット漏洩）を遮断し、
/// `https://` またはローカル／同一 LAN 推論エンドポイント（`is_local_llm_endpoint`）のみ許可する。
pub fn should_attach_bearer_auth(api_url: &str, api_key: &str) -> bool {
    // An undecryptable stored key stays as `dpapi:v1:` text; it is never sent.
    if api_key.trim().is_empty() || crate::secret::is_unreadable_secret(api_key) {
        return false;
    }
    let lower = api_url.trim().to_ascii_lowercase();
    lower.starts_with("https://") || is_local_llm_endpoint(api_url)
}

static OFFLINE_LOCK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Offline Lock の写し。設定の読み込み時と切り替え時に更新する。
/// 状態ロックを取れない場所（WebView2 のイベントハンドラ）から読むためのもの。
/// テストは並列に動くので、共有の値は書き換えない（常にオフ）。
pub fn set_offline_lock_mirror(enabled: bool) {
    if cfg!(test) {
        return;
    }
    OFFLINE_LOCK.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

pub fn offline_lock_mirror() -> bool {
    OFFLINE_LOCK.load(std::sync::atomic::Ordering::Relaxed)
}
