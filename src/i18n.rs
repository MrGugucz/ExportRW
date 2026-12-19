//! Jazyk prostředí: čeština nebo angličtina. Výchozí podle jazyka Windows (čeština
//! a slovenština = česky, jinak anglicky), volba uživatele se pamatuje v `jazyk.txt`.
//! Používá ho aplikace i instalátor (`#[path]`).
//!
//! `tr!("česky", "English")` – text podle jazyka,
//! `trf!("{n} souborů", "{n} files")` – totéž s formátováním (jako `format!`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

static EN: AtomicBool = AtomicBool::new(false);

#[macro_export]
macro_rules! tr {
    ($cs:expr, $en:expr $(,)?) => {
        if $crate::i18n::en() {
            $en
        } else {
            $cs
        }
    };
}

#[macro_export]
macro_rules! trf {
    ($cs:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::en() {
            format!($en $(, $arg)*)
        } else {
            format!($cs $(, $arg)*)
        }
    };
}

pub fn en() -> bool {
    EN.load(Ordering::Relaxed)
}

fn file() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(|d| d.join("jazyk.txt"))
}

/// Nastaví jazyk: uložená volba, jinak podle Windows.
pub fn init(remember: bool) {
    let saved = if remember { file().and_then(|f| std::fs::read_to_string(f).ok()) } else { None };
    let en = match saved.as_deref().map(str::trim) {
        Some("en") => true,
        Some("cs") => false,
        _ => !system_is_czech(),
    };
    EN.store(en, Ordering::Relaxed);
}

/// Přepne jazyk a zapamatuje volbu.
pub fn set_en(v: bool) {
    EN.store(v, Ordering::Relaxed);
    if let Some(f) = file() {
        let _ = std::fs::write(f, if v { "en" } else { "cs" });
    }
}

#[cfg(windows)]
fn system_is_czech() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // primární jazyk: 0x05 čeština, 0x1B slovenština
    let primary = unsafe { GetUserDefaultUILanguage() } & 0x3ff;
    primary == 0x05 || primary == 0x1b
}

#[cfg(not(windows))]
fn system_is_czech() -> bool {
    std::env::var("LANG").map(|l| l.starts_with("cs") || l.starts_with("sk")).unwrap_or(false)
}
