//! Which actions are worth asking the user about: ones that lose data, spend
//! money or send something that cannot be taken back.

use super::steps::{KeyCombo, KeyName};

const WORDS: &[&str] = &[
    "delete", "remove", "erase", "uninstall", "format", "discard", "shred", "wipe", "reset", "empty recycle", "send", "publish", "pay",
    "buy", "purchase", "checkout", "transfer", "sign out", "shut down", "restart", "hapus", "buang", "kosongkan", "copot", "kirim",
    "bayar", "beli", "terbitkan", "keluar akun", "matikan",
];

/// A button, menu item or link with this name does something dangerous.
pub fn name(text: &str) -> bool {
    let words: Vec<String> = text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
    let joined = format!(" {} ", words.join(" "));
    WORDS.iter().any(|w| joined.contains(&format!(" {w} ")))
}

/// Shift+Delete deletes for good; in the file manager, Delete alone removes files.
pub fn key(k: &KeyCombo, exe: &str) -> bool {
    k.key == KeyName::Delete && (k.shift || exe.eq_ignore_ascii_case("explorer.exe"))
}
