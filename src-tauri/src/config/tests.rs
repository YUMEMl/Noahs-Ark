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

    // M10: Bearer トークンは https:// またはローカル/LAN のみ付与し、非ローカル平文 http:// への漏洩を遮断
    assert!(should_attach_bearer_auth("https://api.openai.com", "sk-secret"));
    assert!(should_attach_bearer_auth("http://127.0.0.1:1235", "local-key"));
    assert!(should_attach_bearer_auth("http://192.168.1.50:8080", "lan-key"));
    assert!(!should_attach_bearer_auth("http://api.openai.com", "sk-secret"));
    assert!(!should_attach_bearer_auth("http://evil.example.com:8080", "sk-secret"));
    assert!(!should_attach_bearer_auth("https://api.openai.com", "   "));

    // M9: オリジン変更時に旧ホストの API キーを自動消去（同一オリジン内のパス変更では保持）
    let mut cfg = AppConfig {
        api_url: "https://openrouter.ai/api".to_string(),
        api_key: "sk-or-secret".to_string(),
        ..Default::default()
    };
    cfg.apply_normalized_api_url("https://openrouter.ai/custom".to_string());
    assert_eq!(cfg.api_key, "sk-or-secret");
    cfg.apply_normalized_api_url("http://127.0.0.1:1235".to_string());
    assert!(cfg.api_key.is_empty());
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
fn model_params_without_thinking_mode_remain_backward_compatible() {
    let mut value = serde_json::to_value(ModelParams::default()).unwrap();
    value.as_object_mut().unwrap().remove("enableThinking");

    let restored: ModelParams = serde_json::from_value(value).unwrap();
    assert_eq!(restored.enable_thinking, None);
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

#[test]
fn masked_keys_are_restored_only_for_the_origin_they_were_saved_with() {
    let mut cfg = AppConfig {
        api_url: "https://api.openai.com/v1".to_string(),
        api_key: "sk-active".to_string(),
        ..Default::default()
    };
    cfg.profiles = vec![EndpointProfile {
        id: "p1".to_string(),
        name: "OpenRouter".to_string(),
        api_url: "https://openrouter.ai/api/v1".to_string(),
        api_key: "sk-profile".to_string(),
        default_model: String::new(),
    }];
    let profile = crate::secret::redacted_profile_sentinel("p1");
    let active = crate::secret::REDACTED_API_KEY_SENTINEL;

    // 保存されていた接続先と同じオリジン（パス違いは可）なら実キーに戻る
    assert_eq!(cfg.resolve_api_key_input(&profile, "https://openrouter.ai/api/v2"), "sk-profile");
    assert_eq!(cfg.resolve_api_key_input(active, "https://api.openai.com/v1"), "sk-active");

    // 別のホスト・似せたホスト・別スキーム・空の宛先には渡さない
    for other in [
        "https://attacker.example/v1",
        "https://openrouter.ai.attacker.example/v1",
        "http://openrouter.ai/api/v1",
        "https://openrouter.ai:8443/api/v1",
        "",
    ] {
        assert_eq!(cfg.resolve_api_key_input(&profile, other), "", "{other}");
    }
    assert_eq!(cfg.resolve_api_key_input(active, "https://attacker.example/v1"), "");
    // 存在しないプロファイルのマスク値は空、生の入力はそのまま
    let unknown = crate::secret::redacted_profile_sentinel("nope");
    assert_eq!(cfg.resolve_api_key_input(&unknown, "https://openrouter.ai/api/v1"), "");
    assert_eq!(cfg.resolve_api_key_input("  sk-new  ", "https://attacker.example/v1"), "sk-new");
}
