//! New versions from the project's GitHub releases. Nothing about this computer
//! is sent: two files are read, and the new program must match its checksum.

use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;
use std::time::Duration;

const LATEST: &str = "https://api.github.com/repos/NurlChl/nuchdesk/releases/latest";
const DOWNLOADS: &str = "https://github.com/NurlChl/nuchdesk/releases/download";
/// Far above the program's size; stops a runaway download.
const LIMIT: u64 = 200 * 1024 * 1024;

fn numbers(v: &str) -> Option<(u64, u64, u64)> {
    let mut it = v.strip_prefix('v').unwrap_or(v).split('.').map(|p| p.parse().ok());
    let n = (it.next()??, it.next()??, it.next()??);
    it.next().is_none().then_some(n)
}

/// Whether release `tag` (like v1.2.3) is newer than `current`. Anything that
/// is not a plain version, such as a pre-release, never is.
pub fn newer(current: &str, tag: &str) -> bool {
    matches!((numbers(current), numbers(tag)), (Some(a), Some(b)) if b > a)
}

/// The SHA-256 of `file` in a `sha256sum` list.
pub fn checksum<'a>(list: &'a str, file: &str) -> Option<&'a str> {
    list.lines().find_map(|l| {
        let (sum, name) = l.split_once(char::is_whitespace)?;
        (name.trim().trim_start_matches('*') == file && sum.len() == 64).then_some(sum)
    })
}

fn get(url: &str) -> anyhow::Result<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(600))).https_only(true).build().into();
    let mut body = agent.get(url).header("User-Agent", "nuchdesk").call()?.into_body();
    let mut out = Vec::new();
    body.as_reader().take(LIMIT).read_to_end(&mut out)?;
    Ok(out)
}

/// The tag of a newer release, if there is one.
pub fn check(current: &str) -> anyhow::Result<Option<String>> {
    let json: serde_json::Value = serde_json::from_slice(&get(LATEST)?)?;
    let tag = json["tag_name"].as_str().unwrap_or("");
    Ok(newer(current, tag).then(|| tag.to_string()))
}

/// Put `bytes` where `exe` is. A running program cannot be overwritten, but it
/// can be moved aside; `clean_up` removes it on the next start.
pub fn swap(exe: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let fresh = exe.with_extension("new");
    std::fs::write(&fresh, bytes)?;
    // An earlier old copy may still be running: then take the next free name.
    let old = (0..100)
        .map(|n| old_name(exe, n))
        .find(|p| {
            let _ = std::fs::remove_file(p);
            !p.exists()
        })
        .ok_or_else(|| anyhow::anyhow!("restart the computer and try again"))?;
    if exe.exists() {
        std::fs::rename(exe, &old)?;
    }
    if let Err(e) = std::fs::rename(&fresh, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(e.into());
    }
    Ok(())
}

fn old_name(exe: &Path, n: u32) -> std::path::PathBuf {
    exe.with_extension(if n == 0 { "old".to_string() } else { format!("old{n}") })
}

/// Remove the copies moved aside earlier that are no longer running.
pub fn clean_up(exe: &Path) {
    for n in 0..100 {
        let _ = std::fs::remove_file(old_name(exe, n));
    }
}

/// Download release `tag`, check it, and put it in place of `exe`.
pub fn apply(tag: &str, exe: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(numbers(tag).is_some(), "not a version: {tag}");
    let sums = String::from_utf8(get(&format!("{DOWNLOADS}/{tag}/SHA256SUMS.txt"))?)?;
    let want = checksum(&sums, "nuchdesk.exe").ok_or_else(|| anyhow::anyhow!("the release has no checksum"))?;
    let bytes = get(&format!("{DOWNLOADS}/{tag}/nuchdesk.exe"))?;
    let got: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    anyhow::ensure!(got.eq_ignore_ascii_case(want), "the download does not match its checksum; nothing was changed");
    swap(exe, &bytes)
}
