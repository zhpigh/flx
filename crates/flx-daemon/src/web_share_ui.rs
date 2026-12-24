//! Embedded zero-dependency `< 15 KB` HTML/JS page and PIN crypto helpers for Web Share.

use std::fmt;
use std::net::SocketAddr;

use flx_mesh::{TransferError, encode_hex};
use serde::Serialize;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

/// Maximum allowed embedded HTML+JS payload size (`< 15 KB` hard redline).
pub const MAX_WEB_SHARE_HTML_BYTES: usize = 15 * 1024;
pub const DEFAULT_WEB_SHARE_IDLE_SECS: u64 = 60;
pub const MAX_WEB_SHARE_IDLE_SECS: u64 = 300;
pub const MAX_WEB_SHARE_PIN_ATTEMPTS: u32 = 5;

/// Operating mode of a one-time Web Share session (`Serialize`-only, RSI #06).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WebShareMode {
    Download,
    Upload,
}

impl WebShareMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Download => "download",
            Self::Upload => "upload",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "download" => Some(Self::Download),
            "upload" => Some(Self::Upload),
            _ => None,
        }
    }
}

/// Sanitized read-only Web Share status projection (`Serialize`-only, NEVER carries plaintext PIN).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WebShareStatusView {
    pub active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<WebShareMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub listen_addr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rel_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin_fingerprint_sha256: Option<String>,
    pub failed_pin_attempts: u32,
    pub max_pin_attempts: u32,
    pub idle_timeout_secs: u64,
    pub html_bytes: usize,
    pub transport_security: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destroy_reason: Option<String>,
}

impl Default for WebShareStatusView {
    fn default() -> Self {
        Self {
            active: false,
            session_id: None,
            mode: None,
            listen_addr: None,
            port: None,
            rel_path: None,
            pin_fingerprint_sha256: None,
            failed_pin_attempts: 0,
            max_pin_attempts: MAX_WEB_SHARE_PIN_ATTEMPTS,
            idle_timeout_secs: DEFAULT_WEB_SHARE_IDLE_SECS,
            html_bytes: WEB_SHARE_HTML.len(),
            transport_security: "disabled".to_string(),
            destroy_reason: None,
        }
    }
}

/// Ephemeral one-time creation receipt returned ONLY once to the Human RPC caller (RSI #10).
/// P1-1 / L-014: Manual redacted `Debug` impl NEVER prints plaintext `pin`.
pub struct WebShareCreated {
    pub session_id: String,
    pub mode: WebShareMode,
    pub listen_addr: SocketAddr,
    pub url: String,
    pub rel_path: Option<String>,
    pub pin: Zeroizing<String>,
    pub pin_fingerprint_sha256: String,
    pub idle_timeout_secs: u64,
    pub html_bytes: usize,
    pub transport_security: &'static str,
}

impl fmt::Debug for WebShareCreated {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebShareCreated")
            .field("session_id", &self.session_id)
            .field("mode", &self.mode)
            .field("listen_addr", &self.listen_addr)
            .field("url", &self.url)
            .field("rel_path", &self.rel_path)
            .field("pin", &"[REDACTED]")
            .field("pin_fingerprint_sha256", &self.pin_fingerprint_sha256)
            .field("idle_timeout_secs", &self.idle_timeout_secs)
            .field("html_bytes", &self.html_bytes)
            .field("transport_security", &self.transport_security)
            .finish()
    }
}

/// Zero-dependency inline HTML/JS Web Share UI (strictly `< 15 KB`, no CDN or external assets).
pub const WEB_SHARE_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>flx Web Share</title>
<style>
body{font-family:system-ui,-apple-system,sans-serif;background:#0b0f17;color:#e8edf5;margin:0;padding:24px;display:flex;justify-content:center}
main{width:100%;max-width:420px;background:#141b29;border:1px solid #263248;border-radius:14px;padding:22px}
h1{font-size:18px;margin:0 0 8px}p{font-size:13px;color:#9fb0cc;margin:0 0 16px}
input,button{width:100%;box-sizing:border-box;padding:11px 12px;border-radius:9px;font-size:15px;margin-bottom:10px}
input{background:#0b111c;border:1px solid #30415d;color:#fff;letter-spacing:2px}
button{background:#2f7cf6;border:0;color:#fff;font-weight:600;cursor:pointer}
button:disabled{opacity:.5;cursor:not-allowed}
#msg{font-size:13px;min-height:20px;color:#7ee2a8;word-break:break-word}
</style>
</head>
<body>
<main>
<h1>flx Sovereign Web Share</h1>
<p>One-time 6-digit PIN required. This port self-destructs after completion or 60s idle.</p>
<input id="pin" type="password" inputmode="numeric" maxlength="6" placeholder="6-digit PIN" autocomplete="off">
<div id="dl-box"><button id="dl-btn" type="button">Download File</button></div>
<div id="ul-box"><input id="file" type="file"><button id="ul-btn" type="button">Upload File</button></div>
<div id="msg"></div>
</main>
<script>
const $=id=>document.getElementById(id),msg=$("msg"),pin=$("pin");
const setMsg=(t,err)=>{msg.textContent=t;msg.style.color=err?"#ff7b7b":"#7ee2a8"};
$("dl-btn").onclick=async()=>{
  const p=pin.value.trim();if(p.length!==6)return setMsg("Enter 6-digit PIN",true);
  setMsg("Verifying PIN and streaming...");
  try{
    const r=await fetch("/download",{headers:{"X-Flx-Pin":p}});
    if(!r.ok){setMsg("Rejected ("+r.status+"): "+(await r.text()),true);return;}
    const cd=r.headers.get("Content-Disposition")||"";
    const m=/filename="([^"]+)"/.exec(cd);
    const blob=await r.blob();
    const a=document.createElement("a");
    a.href=URL.createObjectURL(blob);a.download=m?m[1]:"download.bin";a.click();
    setMsg("Complete. One-time share destroyed.");
  }catch(e){setMsg("Transfer error: "+e,true);}
};
$("ul-btn").onclick=async()=>{
  const p=pin.value.trim(),f=$("file").files[0];
  if(p.length!==6)return setMsg("Enter 6-digit PIN",true);
  if(!f)return setMsg("Select a file first",true);
  setMsg("Uploading "+f.name+"...");
  try{
    const r=await fetch("/upload",{method:"POST",headers:{"X-Flx-Pin":p,"X-Flx-Filename":f.name},body:f});
    if(!r.ok){setMsg("Rejected ("+r.status+"): "+(await r.text()),true);return;}
    setMsg("Uploaded & verified. One-time share destroyed.");
  }catch(e){setMsg("Upload error: "+e,true);}
};
</script>
</body>
</html>
"##;

pub(crate) fn generate_session_id() -> Result<String, TransferError> {
    let mut raw = [0u8; 12];
    getrandom::fill(&mut raw).map_err(|_| TransferError::Protocol("csprng failure".into()))?;
    Ok(format!("ws-{}", encode_hex(&raw)))
}

pub(crate) fn generate_six_digit_pin() -> Result<Zeroizing<String>, TransferError> {
    const REJECT_THRESHOLD: u32 = 4_294_000_000;
    loop {
        let mut raw = [0u8; 4];
        getrandom::fill(&mut raw).map_err(|_| TransferError::Protocol("csprng failure".into()))?;
        let val = u32::from_le_bytes(raw);
        if val < REJECT_THRESHOLD {
            return Ok(Zeroizing::new(format!("{:06}", val % 1_000_000)));
        }
    }
}

pub(crate) fn derive_pin_verifier(session_id: &str, pin: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"flx-webshare-pin-verify:");
    h.update(session_id.as_bytes());
    h.update(b":");
    h.update(pin.as_bytes());
    h.finalize().into()
}

pub(crate) fn derive_pin_fingerprint(session_id: &str, pin: &str) -> String {
    let mut h = Sha256::new();
    h.update(b"flx-webshare-pin-fp:");
    h.update(session_id.as_bytes());
    h.update(b":");
    h.update(pin.as_bytes());
    encode_hex(&h.finalize())
}

/// Strictly strip header-injection characters from a `Content-Disposition` filename (P1-3).
pub fn sanitize_content_disposition_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|&c| !c.is_control() && !matches!(c, '"' | '\\' | ';' | '/'))
        .take(128)
        .collect();
    if cleaned.is_empty() {
        "file.bin".to_string()
    } else {
        cleaned
    }
}
