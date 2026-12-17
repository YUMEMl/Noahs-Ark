//! API キー等のシークレットをディスク上で保護するための暗号化ラッパー
//! Windows では OS 標準 DPAPI (`CryptProtectData` / `CryptUnprotectData`) で現在ユーザー鍵に紐付けて暗号化する。

const DPAPI_PREFIX: &str = "dpapi:v1:";

/// フロントエンド IPC 返却時に生シークレットを露出させないためのマスクセンチネル
pub const REDACTED_API_KEY_SENTINEL: &str = "__REDACTED_KEEP_EXISTING__";
/// プロファイル個別の保存済みシークレットを指すマスクセンチネル接頭辞
pub const REDACTED_PROFILE_KEY_PREFIX: &str = "__REDACTED_PROFILE__:";
/// MCP サーバー個別の保存済み環境変数を指すマスクセンチネル接頭辞
pub const REDACTED_MCP_ENV_PREFIX: &str = "__REDACTED_MCP_ENV__:";

pub fn is_redacted_sentinel(value: &str) -> bool {
    value.trim() == REDACTED_API_KEY_SENTINEL
}

pub fn redacted_profile_sentinel(profile_id: &str) -> String {
    format!("{}{}", REDACTED_PROFILE_KEY_PREFIX, profile_id)
}

pub fn parse_redacted_profile_id(value: &str) -> Option<&str> {
    value.trim().strip_prefix(REDACTED_PROFILE_KEY_PREFIX)
}

pub fn redacted_mcp_env_sentinel(server_id: &str, env_key: &str) -> String {
    format!("{}{}:{}", REDACTED_MCP_ENV_PREFIX, server_id, env_key)
}

pub fn parse_redacted_mcp_env_sentinel(value: &str) -> Option<(&str, &str)> {
    let rest = value.trim().strip_prefix(REDACTED_MCP_ENV_PREFIX)?;
    rest.split_once(':')
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{:02x}", b);
    }
    out
}

fn hex_decode(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        let hi = (bytes[i] as char).to_digit(16)?;
        let lo = (bytes[i + 1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
        i += 2;
    }
    Some(out)
}

#[cfg(windows)]
mod win_dpapi {
    use std::ffi::c_void;
    use std::ptr;

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            p_data_in: *const DataBlob,
            sz_data_descr: *const u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut c_void,
            p_prompt_struct: *mut c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;

        fn CryptUnprotectData(
            p_data_in: *const DataBlob,
            ppsz_data_descr: *mut *mut u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut c_void,
            p_prompt_struct: *mut c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(hmem: *mut c_void) -> *mut c_void;
    }

    pub fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
        let mut input_buf = plain.to_vec();
        let in_blob = DataBlob {
            cb_data: input_buf.len() as u32,
            pb_data: input_buf.as_mut_ptr(),
        };
        let mut out_blob = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };

        let ok = unsafe {
            CryptProtectData(
                &in_blob,
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 || out_blob.pb_data.is_null() {
            return Err("Windows DPAPI CryptProtectData failed".to_string());
        }

        let protected =
            unsafe { std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize) }
                .to_vec();
        unsafe {
            LocalFree(out_blob.pb_data as *mut c_void);
        }
        Ok(protected)
    }

    pub fn unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
        let mut input_buf = cipher.to_vec();
        let in_blob = DataBlob {
            cb_data: input_buf.len() as u32,
            pb_data: input_buf.as_mut_ptr(),
        };
        let mut out_blob = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };

        let ok = unsafe {
            CryptUnprotectData(
                &in_blob,
                ptr::null_mut(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 || out_blob.pb_data.is_null() {
            return Err("Windows DPAPI CryptUnprotectData failed".to_string());
        }

        let plain =
            unsafe { std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize) }
                .to_vec();
        unsafe {
            LocalFree(out_blob.pb_data as *mut c_void);
        }
        Ok(plain)
    }
}

/// A stored secret that could not be decrypted (for example after the Windows user changed).
/// It is kept as the original `dpapi:v1:` text so saving again does not erase it, and it is
/// never sent anywhere.
pub fn is_unreadable_secret(value: &str) -> bool {
    value.trim().starts_with(DPAPI_PREFIX)
}

fn protect_with(
    raw: &str,
    protect: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>,
) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with(DPAPI_PREFIX) {
        return Ok(trimmed.to_string());
    }
    let cipher = protect(trimmed.as_bytes()).map_err(|e| {
        crate::i18n::tr_fmt!(
            "[SECRET_PROTECT_FAILED] API キーなどの秘密情報を暗号化できなかったため、保存しませんでした: {}",
            "[SECRET_PROTECT_FAILED] Couldn't encrypt the API key or other secret, so it was not saved: {}",
            e
        )
    })?;
    Ok(format!("{}{}", DPAPI_PREFIX, hex_encode(&cipher)))
}

/// シークレットを保存用に保護する（空文字はそのまま、Windows では DPAPI 暗号化）。
/// Windows で暗号化に失敗したら、平文で保存せずにエラーを返す。
/// Windows 以外（リリース対象外）では平文のまま保存する。
pub fn protect_secret_for_storage(raw: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        protect_with(raw, win_dpapi::protect)
    }
    #[cfg(not(windows))]
    {
        Ok(raw.trim().to_string())
    }
}

/// 保存済みシークレットを復号する（旧平文データも透過読み込みし次回保存時に自動暗号化）。
/// 復号できない値は空にせず、暗号文のまま返す（`is_unreadable_secret` が true になる）。
pub fn unprotect_secret_from_storage(stored: &str) -> String {
    let trimmed = stored.trim();
    if let Some(hex) = trimmed.strip_prefix(DPAPI_PREFIX) {
        #[cfg(windows)]
        {
            if let Some(cipher) = hex_decode(hex) {
                if let Ok(plain) = win_dpapi::unprotect(&cipher) {
                    return String::from_utf8_lossy(&plain).to_string();
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = hex;
        }
        return trimmed.to_string();
    }
    trimmed.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_roundtrip_hides_plaintext_on_windows_and_decodes_cleanly() {
        let secret = "sk-test-secret-key-987654321";
        let stored = protect_secret_for_storage(secret).unwrap();
        #[cfg(windows)]
        {
            assert!(stored.starts_with(DPAPI_PREFIX));
            assert!(!stored.contains(secret));
        }
        let restored = unprotect_secret_from_storage(&stored);
        assert_eq!(restored, secret);
        assert_eq!(protect_secret_for_storage("").unwrap(), "");
        assert_eq!(unprotect_secret_from_storage("legacy-plain"), "legacy-plain");
    }

    #[test]
    fn a_failed_encryption_is_an_error_and_never_plaintext() {
        let err = protect_with("sk-live-123", |_| Err("DPAPI unavailable".to_string())).unwrap_err();
        assert!(err.starts_with("[SECRET_PROTECT_FAILED]"));
        assert!(!err.contains("sk-live-123"));
        assert_eq!(protect_with("", |_| Err("unused".to_string())).unwrap(), "");
    }

    #[test]
    fn an_unreadable_secret_is_kept_as_is_and_saved_back_unchanged() {
        let stored = format!("{}zz-not-hex", DPAPI_PREFIX);
        let loaded = unprotect_secret_from_storage(&stored);
        assert_eq!(loaded, stored, "kept instead of being replaced by an empty string");
        assert!(is_unreadable_secret(&loaded));
        assert_eq!(protect_secret_for_storage(&loaded).unwrap(), stored);
        assert!(!is_unreadable_secret("sk-plain"));
    }
}
