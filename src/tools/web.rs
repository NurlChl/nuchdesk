//! Reading web pages as plain text: from an open browser window, or by URL.

use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};
use std::time::Duration;

pub const DEFAULT_MAX_CHARS: usize = 8000;
const MAX_BYTES: u64 = 5 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;

#[derive(Deserialize, JsonSchema, Default, Debug)]
pub struct WebArgs {
    /// Browser window id (w1): read the page it shows.
    pub win: Option<String>,
    /// Or fetch this http(s) URL directly (no login, no JavaScript).
    pub url: Option<String>,
    /// Max characters returned (default 8000).
    pub max_chars: Option<usize>,
}

fn blocked_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || o[0] == 0
        || (o[0] == 100 && o[1] & 0xC0 == 64) // 100.64.0.0/10, carrier-grade NAT
}

fn blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => blocked_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return blocked_v4(v4);
            }
            let s0 = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || s0 & 0xfe00 == 0xfc00 // unique local
                || s0 & 0xffc0 == 0xfe80 // link local
        }
    }
}

/// True when fetching `host` could reach this computer or a private network.
/// Every resolved address must be public; no addresses at all is also refused.
pub fn is_blocked_host(host: &str, resolved: &[IpAddr]) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    h == "localhost" || h.ends_with(".localhost") || resolved.is_empty() || resolved.iter().any(|ip| blocked_ip(*ip))
}

/// Shorten to `max_chars`, saying how much was left out.
pub fn cap(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    if total <= max_chars {
        return text.to_string();
    }
    let kept: String = text.chars().take(max_chars).collect();
    format!("{kept}\n… {} more characters (raise max_chars)", total - max_chars)
}

/// The page's <title>, with entities decoded.
fn title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let open_end = start + lower[start..].find('>')? + 1;
    let close = open_end + lower[open_end..].find("</title")?;
    let raw = &html[open_end..close];
    let t = html2text::from_read(format!("<p>{raw}</p>").as_bytes(), 10_000).ok()?;
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    (!t.is_empty()).then_some(t)
}

/// Readable text of an HTML page: title, headings, paragraphs, links with their URL.
pub fn html_to_text(html: &str, max_chars: usize) -> String {
    let text = html2text::from_read(html.as_bytes(), 100).unwrap_or_default();
    let mut out = String::with_capacity(text.len());
    if let Some(t) = title(html) {
        out.push_str(&format!("# {t}\n"));
    }
    let mut blank = 0;
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push_str(line);
        out.push('\n');
    }
    cap(out.trim(), max_chars)
}

fn check_url(u: &url::Url) -> anyhow::Result<()> {
    anyhow::ensure!(matches!(u.scheme(), "http" | "https"), "only http and https URLs can be fetched");
    let host = u.host_str().ok_or_else(|| anyhow::anyhow!("URL has no host"))?;
    let port = u.port_or_known_default().unwrap_or(80);
    let ips: Vec<IpAddr> = match u.host() {
        Some(url::Host::Ipv4(ip)) => vec![IpAddr::V4(ip)],
        Some(url::Host::Ipv6(ip)) => vec![IpAddr::V6(ip)],
        _ => (host, port).to_socket_addrs().map(|a| a.map(|s| s.ip()).collect()).unwrap_or_default(),
    };
    anyhow::ensure!(
        !is_blocked_host(host, &ips),
        "refusing to fetch {host}: it is this computer, a private network, or could not be resolved"
    );
    Ok(())
}

/// GET a public http(s) URL and return its text.
pub fn fetch(url: &str, max_chars: usize) -> anyhow::Result<String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .build()
        .into();
    let mut u = url::Url::parse(url)?;
    for _ in 0..=MAX_REDIRECTS {
        check_url(&u)?;
        let mut resp = agent.get(u.as_str()).call()?;
        let status = resp.status();
        if status.is_redirection() {
            let loc = resp
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| anyhow::anyhow!("redirect without a location"))?;
            u = u.join(loc)?;
            continue;
        }
        let html = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_none_or(|ct| ct.contains("html"));
        let mut bytes = Vec::new();
        resp.body_mut().as_reader().take(MAX_BYTES).read_to_end(&mut bytes)?;
        let body = String::from_utf8_lossy(&bytes);
        let text = if html { html_to_text(&body, max_chars) } else { cap(&body, max_chars) };
        let head = if status.is_success() { String::new() } else { format!("HTTP {}\n", status.as_u16()) };
        return Ok(format!("{head}{text}"));
    }
    anyhow::bail!("too many redirects")
}
