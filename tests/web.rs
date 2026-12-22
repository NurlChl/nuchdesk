use nuchdesk::tools::web::{html_to_text, is_blocked_host};
use std::net::IpAddr;

fn ips(list: &[&str]) -> Vec<IpAddr> {
    list.iter().map(|s| s.parse().unwrap()).collect()
}

#[test]
fn blocks_private_and_loopback() {
    for ip in [
        "127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "0.0.0.0", "100.64.0.1",
        "::1", "fd00::1", "fe80::1", "::ffff:127.0.0.1", "::ffff:192.168.0.1",
    ] {
        assert!(is_blocked_host("example.com", &ips(&[ip])), "{ip} should be blocked");
    }
    assert!(is_blocked_host("localhost", &ips(&["93.184.215.14"])));
    assert!(is_blocked_host("printer.LOCALHOST", &[]));
    // One bad address among good ones is enough to refuse (DNS rebinding).
    assert!(is_blocked_host("mixed.example", &ips(&["93.184.215.14", "10.0.0.5"])));
    // No addresses at all: refuse.
    assert!(is_blocked_host("nothing.example", &[]));
}

#[test]
fn allows_public() {
    assert!(!is_blocked_host("example.com", &ips(&["93.184.215.14", "2606:2800:21f:cb07:6820:80da:af6b:8b2c"])));
    assert!(!is_blocked_host("dns.google", &ips(&["8.8.8.8"])));
}

#[test]
fn html_to_text_keeps_links_and_caps() {
    let html = r#"<html><head><title>T</title><script>var secret = 1;</script><style>p{}</style></head>
        <body><h1>Example Domain</h1><p>This domain is for <a href="https://iana.org/domains">examples</a>.</p></body></html>"#;
    let text = html_to_text(html, 8000);
    assert!(text.contains("Example Domain"), "{text}");
    assert!(text.contains("examples") && text.contains("https://iana.org/domains"), "{text}");
    assert!(!text.contains("secret"), "{text}");
    assert!(!text.contains("p{}"), "{text}");

    let long = format!("<p>{}</p>", "kata ".repeat(5000));
    let capped = html_to_text(&long, 300);
    assert!(capped.chars().count() <= 300 + 60, "{}", capped.chars().count());
    assert!(capped.contains("more characters"), "{capped}");
}

#[test]
fn fetch_refuses_local_and_non_http() {
    use nuchdesk::tools::web::fetch;
    let e = fetch("http://127.0.0.1:9/", 100).unwrap_err().to_string();
    assert!(e.contains("refusing"), "{e}");
    let e = fetch("http://localhost/", 100).unwrap_err().to_string();
    assert!(e.contains("refusing"), "{e}");
    let e = fetch("http://[::1]/", 100).unwrap_err().to_string();
    assert!(e.contains("refusing"), "{e}");
    let e = fetch("file:///C:/Windows/win.ini", 100).unwrap_err().to_string();
    assert!(e.contains("only http"), "{e}");
}

#[test]
fn html_to_text_starts_with_title() {
    let html = "<html><head><TITLE> Example &amp; Co </TITLE></head><body><p>Hi</p></body></html>";
    let text = html_to_text(html, 8000);
    assert!(text.starts_with("# Example & Co\n"), "{text}");
    assert!(text.contains("Hi"), "{text}");
    assert_eq!(html_to_text("<p>No title</p>", 8000), "No title");
}
