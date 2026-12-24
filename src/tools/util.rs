//! Clipboard text and desktop notifications.

use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;

#[derive(Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum UtilOp {
    /// Read the clipboard's text.
    Getclip,
    /// Put text on the clipboard (needs text).
    Setclip,
    /// Show a Windows notification (needs text; title optional).
    Notify,
}

#[derive(Deserialize, JsonSchema, Debug)]
pub struct UtilArgs {
    pub op: UtilOp,
    pub text: Option<String>,
    pub title: Option<String>,
}

/// Other apps hold the clipboard open for a few milliseconds at a time; retry briefly.
fn with_clipboard<T>(mut f: impl FnMut(&mut arboard::Clipboard) -> Result<T, arboard::Error>) -> anyhow::Result<T> {
    let mut last = None::<arboard::Error>;
    for _ in 0..20 {
        match arboard::Clipboard::new().and_then(|mut cb| f(&mut cb)) {
            Ok(v) => return Ok(v),
            Err(arboard::Error::ClipboardOccupied) => {
                last = Some(arboard::Error::ClipboardOccupied);
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => return Err(e.into()),
        }
    }
    let _ = last;
    anyhow::bail!("the clipboard is busy (another app holds it, or the screen is locked); try again in a moment")
}

pub fn set_clipboard(text: &str) -> anyhow::Result<()> {
    with_clipboard(|cb| cb.set_text(text.to_string()))
}

pub fn run(args: UtilArgs) -> anyhow::Result<String> {
    match args.op {
        UtilOp::Getclip => with_clipboard(|cb| match cb.get_text() {
            Err(arboard::Error::ContentNotAvailable) => Ok(String::new()),
            r => r,
        }),
        UtilOp::Setclip => {
            let text = args.text.ok_or_else(|| anyhow::anyhow!("setclip needs text"))?;
            with_clipboard(|cb| cb.set_text(text.clone()))?;
            Ok(format!("ok, {} characters on the clipboard", text.chars().count()))
        }
        UtilOp::Notify => {
            let text = args.text.ok_or_else(|| anyhow::anyhow!("notify needs text"))?;
            let mut n = notify_rust::Notification::new();
            n.summary(args.title.as_deref().unwrap_or("Nuchdesk")).body(&text);
            #[cfg(windows)]
            if let Some(id) = crate::platform::windows::package::app_id() {
                n.app_id(&id);
            }
            n.show()?;
            Ok("ok".into())
        }
    }
}
