//! Rust から画面に返すエラー文・状態文を、アプリの表示言語（日本語 / 英語）に合わせる。
//!
//! 言語は設定の読み込み時と変更時に `set_ui_language` で記録する。
//! 呼び出し側は `tr_fmt!("日本語 {}", "English {}", arg)` のように両方の文を並べて書く。

use std::sync::atomic::{AtomicBool, Ordering};

static UI_EN: AtomicBool = AtomicBool::new(false);

/// 表示言語を記録する。テストは並列に動くので、共有の言語は書き換えない（常に日本語）。
pub fn set_ui_language(language: &str) {
    if cfg!(test) {
        return;
    }
    UI_EN.store(language.eq_ignore_ascii_case("en"), Ordering::Relaxed);
}

pub fn is_en() -> bool {
    UI_EN.load(Ordering::Relaxed)
}

/// 表示言語に合わせて日本語か英語の文を選ぶ。
pub fn pick<'a>(ja: &'a str, en: &'a str) -> &'a str {
    if is_en() {
        en
    } else {
        ja
    }
}

/// `format!` の日英版。表示言語に合う方だけを組み立てる。
macro_rules! tr_fmt {
    ($ja:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::is_en() {
            format!($en $(, $arg)*)
        } else {
            format!($ja $(, $arg)*)
        }
    };
}
pub(crate) use tr_fmt;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_japanese_and_ignores_changes_under_test() {
        set_ui_language("en");
        assert!(!is_en());
        assert_eq!(pick("日本語", "English"), "日本語");
        assert_eq!(tr_fmt!("ポート {}", "Port {}", 1235), "ポート 1235");
    }
}
