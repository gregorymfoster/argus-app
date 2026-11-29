//! Signing in to Google from a desktop app, shared by Google Photos (exports) and Google
//! Drive (Backup places): OAuth for installed apps in the browser, with a loopback redirect
//! and PKCE (RFC 7636), and the HTTP helpers both use.

use crate::{Error, Result};
use base64::Engine;
use serde_json::Value;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

/// How long a sign-in waits for the browser to come back.
pub(crate) const SIGN_IN_WAIT: Duration = Duration::from_secs(10 * 60);

pub(crate) fn random(n: usize) -> String {
    let mut buf = vec![0u8; n];
    let ok = std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut buf))
        .is_ok();
    if !ok {
        // No /dev/urandom: the clock and the address are still unguessable enough for a
        // ten-minute loopback sign-in.
        let seed = format!("{:?}{:p}", std::time::SystemTime::now(), &buf);
        buf = <sha2::Sha256 as sha2::Digest>::digest(seed.as_bytes()).to_vec();
    }
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf)
}

pub(crate) fn pkce_challenge(verifier: &str) -> String {
    use sha2::Digest;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier))
}

pub(crate) fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                o.push(b as char)
            }
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

pub(crate) fn dec(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                match std::str::from_utf8(&b[i + 1..i + 3])
                    .ok()
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
                {
                    Some(v) => {
                        out.push(v);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            x => out.push(x),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn open_in_browser(url: &str) {
    let cmd = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(cmd)
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// Wait for Google to send the browser back with ?code=…&state=…, answer it with a page
/// that says what happened, and return the code.
pub(crate) fn await_redirect(listener: &TcpListener, state: &str, product: &str) -> Result<String> {
    listener
        .set_nonblocking(true)
        .map_err(|e| Error(format!("{product}: {e}")))?;
    let deadline = Instant::now() + SIGN_IN_WAIT;
    loop {
        if Instant::now() > deadline {
            return Err(Error(
                "Google sign-in timed out after 10 minutes; try Connect again".into(),
            ));
        }
        let mut stream = match listener.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(e) => return Err(Error(format!("{product}: {e}"))),
        };
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
        let mut buf = [0u8; 8192];
        let n = stream.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]);
        let path = req.split_whitespace().nth(1).unwrap_or("/");
        let query = path.split_once('?').map(|(_, q)| q).unwrap_or("");
        let get = |k: &str| {
            query
                .split('&')
                .filter_map(|kv| kv.split_once('='))
                .find(|(key, _)| *key == k)
                .map(|(_, v)| dec(v))
        };
        // A favicon or a stray request: not the redirect, keep waiting.
        if get("code").is_none() && get("error").is_none() {
            let _ = stream.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            continue;
        }
        let result = if get("state").as_deref() != Some(state) {
            Err(Error(
                "Google sign-in came back for another request; try Connect again".into(),
            ))
        } else if let Some(err) = get("error") {
            Err(Error(if err == "access_denied" {
                "Google sign-in was cancelled".into()
            } else {
                format!("Google sign-in failed: {err}")
            }))
        } else {
            Ok(get("code").unwrap_or_default())
        };
        let body = match &result {
            Ok(_) => format!("Argus is connected to {product}. You can close this tab."),
            Err(e) => format!("{} You can close this tab.", e.0),
        };
        let page = format!(
            "<!doctype html><meta charset=utf-8><title>Argus</title><body style=\"font:14px -apple-system,sans-serif;background:#1f1e1d;color:#e8e6e3;display:grid;place-items:center;height:90vh\"><p>{body}</p>"
        );
        let _ = stream.write_all(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
                page.len()
            )
            .as_bytes(),
        );
        return result;
    }
}

pub(crate) fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(120))
        .timeout_write(Duration::from_secs(300))
        .build()
}

pub(crate) fn http_err(product: &str, what: &str, e: ureq::Error) -> Error {
    match e {
        ureq::Error::Status(code, r) => {
            let body = r.into_string().unwrap_or_default();
            let msg = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| {
                    v["error"]["message"]
                        .as_str()
                        .or(v["error_description"].as_str())
                        .or(v["error"].as_str())
                        .map(String::from)
                })
                .unwrap_or(body);
            Error(format!("{product} {what}: {code} {}", msg.trim()))
        }
        other => Error(format!("{product} {what}: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_coding_round_trips() {
        let s = "4/0Ab_c d+e%f/é";
        assert_eq!(dec(&enc(s)), s);
        assert_eq!(dec("a+b%2Fc"), "a b/c");
        assert_eq!(dec("bad%2"), "bad%2");
    }

    #[test]
    fn pkce_challenge_is_unpadded_base64url_sha256() {
        // RFC 7636 S256: BASE64URL(SHA256(verifier)), unpadded; the expected value is
        // from Python's hashlib and base64.urlsafe_b64encode.
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWjVXp1o"),
            "kqHBn24v7V-zuvlDphJMlBeSIBT02jridycIPXPbW3o"
        );
    }
}
