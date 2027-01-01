//! Google Drive, for Backup places that live in the person's Drive (ADR 0020).
//!
//! The person signs in once in the browser (OAuth for installed apps: loopback redirect and
//! PKCE, [`crate::google_oauth`]). Argus asks only for `drive.file`: it can see and change
//! the files it made and nothing else in the person's Drive, which also keeps it clear of
//! Google's security review. One OAuth client ships with Argus, its ID and its "secret"
//! built in at release (`ARGUS_GOOGLE_DRIVE_CLIENT_ID` and `_SECRET`). Google treats a
//! desktop client's secret as public, so it grants nothing without the person's consent
//! (Greg, 2026-11-29: "Yes, one public Argus ID"). It is never in the repo.
//!
//! The refresh token is kept in the macOS Keychain (one item per account); other systems and
//! tests use a 0600 file. The list of signed-in accounts (emails only) sits beside the
//! Library-independent settings, so a Library backup never carries a token.
//!
//! [`Drive`] is the narrow seam the Backup code uses: find or make a folder, list one,
//! upload a new file or a new revision with a resumable upload, read a file's metadata
//! (size and Drive's own MD5, which is how a copy is checked without downloading it), and
//! move a file Argus made to the bin. Tests point every URL at a fake server with
//! `ARGUS_GOOGLE_AUTH`, `ARGUS_GOOGLE_TOKEN`, `ARGUS_GOOGLE_DRIVE_API`,
//! `ARGUS_GOOGLE_DRIVE_UPLOAD` and `ARGUS_GOOGLE_DRIVE_TOKENS`.

use crate::google_oauth::{await_redirect, enc, open_in_browser, pkce_challenge, random};
use crate::http::{Agent, Answer, Failed, Read as _, Response};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const PRODUCT: &str = "Google Drive";
/// Bytes per upload request: a multiple of 256 KiB, as Drive asks. A dropped connection
/// costs at most this much again.
const CHUNK: usize = 16 * 1024 * 1024;
/// Tries per chunk before a file's upload gives up (the next run starts it again).
const TRIES: u32 = 5;
const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
const KEYCHAIN_SERVICE: &str = "Argus Google Drive";

/// Where Argus talks to Google, with which client, and where tokens are kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub auth_url: String,
    pub token_url: String,
    pub api: String,
    pub upload: String,
    pub client_id: String,
    pub client_secret: String,
    pub tokens: Tokens,
}

/// Where refresh tokens live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tokens {
    /// The macOS Keychain; `index` lists the signed-in accounts (emails, no secrets).
    Keychain { index: PathBuf },
    /// A 0600 JSON file of account -> refresh token (other systems, tests).
    File(PathBuf),
}

fn app_support() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Argus")
    } else {
        home.join(".local/share/argus")
    }
}

impl Config {
    pub fn from_env() -> Self {
        let env = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.to_string());
        let built = |k: &str, b: Option<&'static str>| {
            std::env::var(k)
                .ok()
                .or(b.map(String::from))
                .unwrap_or_default()
        };
        let tokens = match std::env::var_os("ARGUS_GOOGLE_DRIVE_TOKENS") {
            Some(f) => Tokens::File(PathBuf::from(f)),
            None if cfg!(target_os = "macos") => Tokens::Keychain {
                index: app_support().join("google-drive-accounts.json"),
            },
            None => Tokens::File(app_support().join("google-drive.json")),
        };
        Config {
            auth_url: env(
                "ARGUS_GOOGLE_AUTH",
                "https://accounts.google.com/o/oauth2/v2/auth",
            ),
            token_url: env("ARGUS_GOOGLE_TOKEN", "https://oauth2.googleapis.com/token"),
            api: env(
                "ARGUS_GOOGLE_DRIVE_API",
                "https://www.googleapis.com/drive/v3",
            ),
            upload: env(
                "ARGUS_GOOGLE_DRIVE_UPLOAD",
                "https://www.googleapis.com/upload/drive/v3",
            ),
            client_id: built(
                "ARGUS_GOOGLE_DRIVE_CLIENT_ID",
                option_env!("ARGUS_GOOGLE_DRIVE_CLIENT_ID"),
            ),
            client_secret: built(
                "ARGUS_GOOGLE_DRIVE_CLIENT_SECRET",
                option_env!("ARGUS_GOOGLE_DRIVE_CLIENT_SECRET"),
            ),
            tokens,
        }
    }

    /// Whether this build of Argus can sign in to Google Drive at all.
    pub fn configured(&self) -> bool {
        !self.client_id.is_empty()
    }
}

// ---- Tokens ------------------------------------------------------------------------

#[derive(Debug, Default, Serialize, Deserialize)]
struct TokenFile {
    #[serde(default)]
    accounts: BTreeMap<String, String>,
}

fn read_json<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Write `v` to `path` through a temporary name, readable only by this user.
fn write_private(path: &Path, v: &impl Serialize) -> Result<()> {
    let err = |e: std::io::Error| Error(format!("{PRODUCT}: can't save the sign-in: {e}"));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(err)?;
    }
    let tmp = path.with_extension("json.tmp");
    {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let mut f = o.open(&tmp).map_err(err)?;
        f.write_all(&serde_json::to_vec_pretty(v).unwrap_or_default())
            .map_err(err)?;
    }
    std::fs::rename(&tmp, path).map_err(err)
}

impl Tokens {
    /// Signed-in accounts (emails).
    pub fn accounts(&self) -> Vec<String> {
        match self {
            Tokens::File(f) => read_json::<TokenFile>(f).accounts.into_keys().collect(),
            Tokens::Keychain { index } => read_json::<Vec<String>>(index),
        }
    }

    fn get(&self, account: &str) -> Result<Option<String>> {
        match self {
            Tokens::File(f) => Ok(read_json::<TokenFile>(f).accounts.remove(account)),
            Tokens::Keychain { .. } => {
                released_build()?;
                keychain::get(KEYCHAIN_SERVICE, account)
            }
        }
    }

    fn put(&self, account: &str, refresh: &str) -> Result<()> {
        match self {
            Tokens::File(f) => {
                let mut t: TokenFile = read_json(f);
                t.accounts.insert(account.to_string(), refresh.to_string());
                write_private(f, &t)
            }
            Tokens::Keychain { index } => {
                released_build()?;
                keychain::set(KEYCHAIN_SERVICE, account, refresh)?;
                clear_session(account);
                let mut list: Vec<String> = read_json(index);
                if !list.iter().any(|a| a == account) {
                    list.push(account.to_string());
                }
                write_private(index, &list)
            }
        }
    }

    fn forget(&self, account: &str) -> Result<()> {
        match self {
            Tokens::File(f) => {
                let mut t: TokenFile = read_json(f);
                t.accounts.remove(account);
                write_private(f, &t)
            }
            Tokens::Keychain { index } => {
                released_build()?;
                clear_session(account);
                keychain::delete(KEYCHAIN_SERVICE, account);
                let mut list: Vec<String> = read_json(index);
                list.retain(|a| a != account);
                write_private(index, &list)
            }
        }
    }
}

/// Only a released Argus (built by `scripts/release/local.sh`, Developer ID signed) may touch
/// the person's "Argus Google Drive" Keychain item. A development build is ad-hoc signed, so
/// macOS doesn't know it and asks for the login password: Greg got that prompt on 2027-01-01
/// from the release watcher's `target/fast/argus`. Dev builds and tests use
/// `ARGUS_GOOGLE_DRIVE_TOKENS` (a file store) instead.
fn released_build() -> Result<()> {
    keychain_allowed(option_env!("ARGUS_RELEASE_VERSION").is_some())
}

fn keychain_allowed(released: bool) -> Result<()> {
    if released {
        Ok(())
    } else {
        Err(Error(format!(
            "{PRODUCT}: this development build of Argus doesn't use your saved sign-in in Keychain, so macOS never asks you for it. Use the installed Argus, or set ARGUS_GOOGLE_DRIVE_TOKENS to a test file."
        )))
    }
}

#[test]
fn a_development_build_never_reaches_the_keychain() {
    assert!(keychain_allowed(true).is_ok());
    let err = keychain_allowed(false).unwrap_err();
    assert!(err.0.contains("development build") && err.0.contains("ARGUS_GOOGLE_DRIVE_TOKENS"));
    // This test binary is a development build, so the real gate refuses too.
    if option_env!("ARGUS_RELEASE_VERSION").is_none() {
        let t = Tokens::Keychain {
            index: std::env::temp_dir().join("argus-no-such-index.json"),
        };
        assert!(t.get("someone@example.com").is_err());
        assert!(t.put("someone@example.com", "x").is_err());
        assert!(t.forget("someone@example.com").is_err());
    }
}

#[cfg(target_os = "macos")]
mod keychain {
    use crate::{Error, Result};
    use security_framework::passwords;

    pub fn get(service: &str, account: &str) -> Result<Option<String>> {
        read_sign_in(passwords::get_generic_password(service, account))
    }

    // macOS asks for access when the item doesn't trust this build: once after the first
    // Developer ID release (ADR 0004), and after every update of an ad-hoc signed build.
    // A declined or unavailable prompt says nothing about the Google sign-in.
    fn read_sign_in(item: security_framework::base::Result<Vec<u8>>) -> Result<Option<String>> {
        const ITEM_NOT_FOUND: i32 = -25300; // errSecItemNotFound
        match item {
            Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| {
                Error("Google Drive: unreadable Keychain entry. Sign in again in Settings › Storage and backup.".into())
            }),
            Err(e) if e.code() == ITEM_NOT_FOUND => Ok(None),
            Err(e) => Err(Error(format!(
                "Google Drive: Argus couldn't read your saved sign-in from Keychain ({}). Unlock your Mac and retry. If macOS asks, allow Argus to access “Argus Google Drive”.",
                e.code()
            ))),
        }
    }
    #[test]
    fn only_a_missing_keychain_item_calls_for_another_sign_in() {
        use security_framework::base::Error as MacError;
        assert_eq!(
            read_sign_in(Err(MacError::from_code(-25300))).unwrap(),
            None
        );
        for code in [-128, -25293, -25308] {
            let err = read_sign_in(Err(MacError::from_code(code))).unwrap_err();
            assert!(err.0.contains("Keychain") && !err.0.contains("sign in again"));
        }
        assert_eq!(
            read_sign_in(Ok(b"example".to_vec())).unwrap().as_deref(),
            Some("example")
        );
    }

    pub fn set(service: &str, account: &str, secret: &str) -> Result<()> {
        passwords::set_generic_password(service, account, secret.as_bytes()).map_err(|e| {
            Error(format!(
                "Google Drive: can't save the sign-in in the Keychain: {e}"
            ))
        })
    }
    pub fn delete(service: &str, account: &str) {
        let _ = passwords::delete_generic_password(service, account);
    }
}

#[cfg(not(target_os = "macos"))]
mod keychain {
    use crate::{Error, Result};
    pub fn get(_: &str, _: &str) -> Result<Option<String>> {
        Ok(None)
    }
    pub fn set(_: &str, _: &str, _: &str) -> Result<()> {
        Err(Error("Google Drive: no Keychain on this system".into()))
    }
    pub fn delete(_: &str, _: &str) {}
}

// ---- Sign-in -----------------------------------------------------------------------

#[derive(Default)]
struct SignIn {
    waiting: bool,
    started: Option<Instant>,
    auth_url: Option<String>,
    error: Option<String>,
    account: Option<String>,
}
static SIGN_IN: Mutex<SignIn> = Mutex::new(SignIn {
    waiting: false,
    started: None,
    auth_url: None,
    error: None,
    account: None,
});

/// What Settings shows: {configured, accounts, waiting, waited_s, auth_url, error, account}
/// (`account`: who the last sign-in was).
pub fn status(c: &Config) -> Value {
    let s = SIGN_IN.lock().unwrap_or_else(|e| e.into_inner());
    json!({
        "configured": c.configured(),
        "accounts": c.tokens.accounts(),
        "waiting": s.waiting,
        "waited_s": s.started.filter(|_| s.waiting).map(|t| t.elapsed().as_secs()),
        "auth_url": s.auth_url.clone().filter(|_| s.waiting),
        "error": s.error.clone(),
        "account": s.account.clone(),
    })
}

/// Start signing in: listen on a loopback port, open Google's consent page and return at
/// once with {auth_url}. A thread waits for the browser, swaps the code for a refresh
/// token, asks Drive whose account it is and keeps the token under that email. [`status`]
/// says how it went.
pub fn connect(c: &Config, open: bool) -> Result<Value> {
    if !c.configured() {
        return Err(Error(
            "This copy of Argus was built without Google sign-in; use a Google Drive app folder instead"
                .into(),
        ));
    }
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| Error(format!("{PRODUCT}: can't listen for the sign-in: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| Error(format!("{PRODUCT}: {e}")))?
        .port();
    let redirect = format!("http://127.0.0.1:{port}");
    let verifier = random(48);
    let state = random(16);
    let url = format!(
        "{}?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={}&code_challenge_method=S256&state={}&access_type=offline&prompt=consent",
        c.auth_url,
        enc(&c.client_id),
        enc(&redirect),
        enc(SCOPE),
        pkce_challenge(&verifier),
        state
    );
    *SIGN_IN.lock().unwrap_or_else(|e| e.into_inner()) = SignIn {
        waiting: true,
        started: Some(Instant::now()),
        auth_url: Some(url.clone()),
        error: None,
        account: None,
    };
    let c2 = c.clone();
    std::thread::spawn(move || {
        let r = await_redirect(&listener, &state, PRODUCT).and_then(|code| {
            let (refresh, access) = exchange(&c2, &code, &verifier, &redirect)?;
            let about: Value = agent()
                .get(&format!("{}/about?fields=user(emailAddress)", c2.api))
                .header("Authorization", &format!("Bearer {access}"))
                .call()
                .answer()
                .map_err(|e| http_err("sign-in", e))?
                .json()
                .map_err(|e| Error(format!("{PRODUCT} sign-in: {e}")))?;
            let email = about["user"]["emailAddress"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| Error(format!("{PRODUCT} didn't say whose account this is")))?
                .to_string();
            c2.tokens.put(&email, &refresh)?;
            Ok(email)
        });
        let mut s = SIGN_IN.lock().unwrap_or_else(|e| e.into_inner());
        s.waiting = false;
        s.auth_url = None;
        match r {
            Ok(email) => s.account = Some(email),
            Err(e) => s.error = Some(e.0),
        }
    });
    if open {
        open_in_browser(&url);
    }
    Ok(json!({ "auth_url": url }))
}

/// Forget `account`'s sign-in. Its Backup places stay (and say they need a sign-in).
pub fn disconnect(c: &Config, account: &str) -> Result<Value> {
    c.tokens.forget(account)?;
    Ok(status(c))
}

/// A Drive agent: no redirects followed, because a resumable upload answers 308 to say
/// how much it has.
fn agent() -> Agent {
    crate::http::agent(|c| {
        c.max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_per_read(Some(Duration::from_secs(120)))
            .timeout_per_write(Some(Duration::from_secs(300)))
    })
}

fn http_err(what: &str, e: Failed) -> Error {
    crate::google_oauth::http_err(PRODUCT, what, e)
}

fn exchange(c: &Config, code: &str, verifier: &str, redirect: &str) -> Result<(String, String)> {
    let r: Value = agent()
        .post(&c.token_url)
        .send_form([
            ("client_id", c.client_id.as_str()),
            ("client_secret", c.client_secret.as_str()),
            ("code", code),
            ("code_verifier", verifier),
            ("grant_type", "authorization_code"),
            ("redirect_uri", redirect),
        ])
        .answer()
        .map_err(|e| http_err("sign-in", e))?
        .json()
        .map_err(|e| Error(format!("{PRODUCT} sign-in: {e}")))?;
    let refresh = r["refresh_token"].as_str().ok_or_else(|| {
        Error(format!(
            "{PRODUCT} didn't return a refresh token; sign in again"
        ))
    })?;
    let access = r["access_token"]
        .as_str()
        .ok_or_else(|| Error(format!("{PRODUCT} didn't return an access token")))?;
    Ok((refresh.to_string(), access.to_string()))
}

// ---- Drive -------------------------------------------------------------------------

/// A file or folder in Drive, as Argus needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteFile {
    pub id: String,
    pub name: String,
    pub size: u64,
    /// Drive's MD5 of the content, hex (None for folders).
    pub md5: Option<String>,
    pub trashed: bool,
}

const FIELDS: &str = "id,name,size,md5Checksum,trashed,mimeType";

fn remote(v: &Value) -> RemoteFile {
    RemoteFile {
        id: v["id"].as_str().unwrap_or_default().to_string(),
        name: v["name"].as_str().unwrap_or_default().to_string(),
        size: v["size"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .or_else(|| v["size"].as_u64())
            .unwrap_or(0),
        md5: v["md5Checksum"].as_str().map(str::to_lowercase),
        trashed: v["trashed"].as_bool().unwrap_or(false),
    }
}

/// How full the person's Drive is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Quota {
    /// None: no limit.
    pub limit: Option<u64>,
    pub usage: u64,
}

impl Quota {
    pub fn free(&self) -> Option<u64> {
        self.limit.map(|l| l.saturating_sub(self.usage))
    }
}

/// One signed-in account's Drive.
pub struct Drive {
    session: std::sync::Arc<Session>,
    c: Config,
    account: String,
}

struct Session {
    refresh: String,
    access: Mutex<Option<(String, Instant)>>,
}

struct Connection {
    config: Config,
    account: String,
    at: Instant,
    index_modified: Option<std::time::SystemTime>,
    session: std::sync::Arc<Session>,
}

// Only the Mac's in-memory session is shared. The file-based test store stays isolated.
static CONNECTIONS: Mutex<Vec<Connection>> = Mutex::new(Vec::new());
fn clear_session(account: &str) {
    CONNECTIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|s| s.account != account);
}

/// A Drive query string literal.
fn q_lit(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

impl Drive {
    /// `account`'s Drive, if it is signed in.
    pub fn open(c: &Config, account: &str) -> Result<Drive> {
        let read = || -> Result<_> {
            let refresh = c.tokens.get(account)?.ok_or_else(|| {
                Error(format!("{PRODUCT} needs you to sign in again as {account} (Settings › Storage and backup)"))
            })?;
            Ok(std::sync::Arc::new(Session {
                refresh,
                access: Mutex::new(None),
            }))
        };
        let session = if let Tokens::Keychain { index } = &c.tokens {
            let index_modified = std::fs::metadata(index).and_then(|m| m.modified()).ok();
            let mut cached = CONNECTIONS.lock().unwrap_or_else(|e| e.into_inner());
            cached.retain(|s| {
                s.at.elapsed() < Duration::from_secs(45 * 60)
                    && (s.account != account
                        || (s.config == *c && s.index_modified == index_modified))
            });
            if let Some(s) = cached.iter().find(|s| s.account == account) {
                s.session.clone()
            } else {
                let session = read()?;
                cached.push(Connection {
                    config: c.clone(),
                    account: account.into(),
                    at: Instant::now(),
                    index_modified,
                    session: session.clone(),
                });
                session
            }
        } else {
            read()?
        };
        Ok(Drive {
            c: c.clone(),
            account: account.to_string(),
            session,
        })
    }

    pub fn account(&self) -> &str {
        &self.account
    }

    /// A fresh access token, reused for 45 minutes (Google's last an hour).
    fn token(&self) -> Result<String> {
        let mut a = self
            .session
            .access
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some((t, at)) = a.as_ref() {
            if at.elapsed() < Duration::from_secs(45 * 60) {
                return Ok(t.clone());
            }
        }
        let r: Value = agent()
            .post(&self.c.token_url)
            .send_form([
                ("client_id", self.c.client_id.as_str()),
                ("client_secret", self.c.client_secret.as_str()),
                ("refresh_token", self.session.refresh.as_str()),
                ("grant_type", "refresh_token"),
            ])
            .answer()
            .map_err(|e| {
                let e = http_err("sign-in", e);
                if e.0.contains("invalid_grant") || e.0.contains("revoked") {
                    clear_session(&self.account);
                    Error(format!(
                        "{PRODUCT} sign-in for {} expired: sign in again in Settings › Storage and backup",
                        self.account
                    ))
                } else {
                    e
                }
            })?
            .json()
            .map_err(|e| Error(format!("{PRODUCT} sign-in: {e}")))?;
        let t = r["access_token"]
            .as_str()
            .ok_or_else(|| Error(format!("{PRODUCT} didn't return an access token")))?
            .to_string();
        *a = Some((t.clone(), Instant::now()));
        Ok(t)
    }

    /// `req` signed in as this account.
    fn auth<B>(&self, req: ureq::RequestBuilder<B>) -> Result<ureq::RequestBuilder<B>> {
        Ok(req.header("Authorization", &format!("Bearer {}", self.token()?)))
    }

    fn get(&self, url: &str) -> Result<ureq::RequestBuilder<ureq::typestate::WithoutBody>> {
        self.auth(agent().get(url))
    }

    fn json(&self, what: &str, r: std::result::Result<Response, ureq::Error>) -> Result<Value> {
        r.answer()
            .map_err(|e| http_err(what, e))?
            .json()
            .map_err(|e| Error(format!("{PRODUCT} {what}: {e}")))
    }

    pub fn quota(&self) -> Result<Quota> {
        let url = format!("{}/about?fields=storageQuota", self.c.api);
        let v = self.json("storage", self.get(&url)?.call())?;
        let n = |k: &str| {
            v["storageQuota"][k]
                .as_str()
                .and_then(|s| s.parse().ok())
                .or_else(|| v["storageQuota"][k].as_u64())
        };
        Ok(Quota {
            limit: n("limit"),
            usage: n("usage").unwrap_or(0),
        })
    }

    /// Everything Argus made in `parent` ("root" for the top of My Drive), not in the bin.
    pub fn list(&self, parent: &str) -> Result<Vec<RemoteFile>> {
        let q = format!("{} in parents and trashed = false", q_lit(parent));
        let mut out = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let mut url = format!(
                "{}/files?q={}&fields=nextPageToken,files({FIELDS})&pageSize=1000&spaces=drive",
                self.c.api,
                enc(&q)
            );
            if let Some(p) = &page {
                url.push_str(&format!("&pageToken={}", enc(p)));
            }
            let v = self.json("list", self.get(&url)?.call())?;
            out.extend(v["files"].as_array().into_iter().flatten().map(remote));
            match v["nextPageToken"].as_str() {
                Some(p) => page = Some(p.to_string()),
                None => return Ok(out),
            }
        }
    }

    /// The file or folder Argus made called `name` in `parent`, if there is one.
    pub fn child(&self, parent: &str, name: &str) -> Result<Option<RemoteFile>> {
        let q = format!(
            "{} in parents and name = {} and trashed = false",
            q_lit(parent),
            q_lit(name)
        );
        let url = format!(
            "{}/files?q={}&fields=files({FIELDS})&pageSize=10&spaces=drive",
            self.c.api,
            enc(&q)
        );
        let v = self.json("find", self.get(&url)?.call())?;
        Ok(v["files"].as_array().and_then(|a| a.first()).map(remote))
    }

    /// The folder called `name` in `parent`, made if it isn't there.
    pub fn folder(&self, parent: &str, name: &str) -> Result<String> {
        if let Some(f) = self.child(parent, name)? {
            return Ok(f.id);
        }
        let url = format!("{}/files?fields=id", self.c.api);
        let v = self.json(
            "new folder",
            self.auth(agent().post(&url))?.send_json(json!({
                "name": name, "mimeType": FOLDER_MIME, "parents": [parent]
            })),
        )?;
        v["id"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| Error(format!("{PRODUCT} made no folder for {name}")))
    }

    /// A file's metadata; None when it is gone.
    pub fn file(&self, id: &str) -> Result<Option<RemoteFile>> {
        let url = format!("{}/files/{}?fields={FIELDS}", self.c.api, enc(id));
        match self.get(&url)?.call().answer() {
            Ok(r) => Ok(Some(remote(
                &r.json()
                    .map_err(|e| Error(format!("{PRODUCT} file: {e}")))?,
            ))),
            Err(Failed::Status(404, _)) => Ok(None),
            Err(e) => Err(http_err("file", e)),
        }
    }

    pub fn download(&self, id: &str) -> Result<Vec<u8>> {
        let url = format!("{}/files/{}?alt=media", self.c.api, enc(id));
        let mut out = Vec::new();
        self.get(&url)?
            .call()
            .answer()
            .map_err(|e| http_err("download", e))?
            .into_body()
            .into_reader()
            .read_to_end(&mut out)
            .map_err(|e| Error(format!("{PRODUCT} download: {e}")))?;
        Ok(out)
    }

    /// Stream a file's content into an exclusive temporary file, with its MD5, blake3 and
    /// size from the same read. `progress(bytes)` follows the download about every 4 MB.
    pub fn download_to(
        &self,
        id: &str,
        to: &mut tempfile::NamedTempFile,
        progress: &dyn Fn(u64),
    ) -> Result<(String, String, u64)> {
        use md5::Digest;
        use std::io::Write;
        let url = format!("{}/files/{}?alt=media", self.c.api, enc(id));
        let resp = self
            .get(&url)?
            .call()
            .answer()
            .map_err(|e| http_err("download", e))?;
        let path = to.path().to_owned();
        let io = |e: std::io::Error| Error(format!("{}: {e}", path.display()));
        let out = to.as_file_mut();
        let mut body = resp.into_body();
        let mut r = body.as_reader();
        let (mut md, mut b3) = (md5::Md5::new(), blake3::Hasher::new());
        let mut buf = vec![0u8; 1 << 20];
        let (mut n, mut told) = (0u64, 0u64);
        loop {
            let k = r
                .read(&mut buf)
                .map_err(|e| Error(format!("{PRODUCT} download: {e}")))?;
            if k == 0 {
                break;
            }
            out.write_all(&buf[..k]).map_err(io)?;
            md.update(&buf[..k]);
            b3.update(&buf[..k]);
            n += k as u64;
            if n - told >= 4 << 20 {
                progress(n);
                told = n;
            }
        }
        out.sync_all().map_err(io)?;
        progress(n);
        let hex: String = md.finalize().iter().map(|b| format!("{b:02x}")).collect();
        Ok((hex, b3.finalize().to_hex().to_string(), n))
    }

    /// Move a file Argus made to the person's bin (Drive keeps it 30 days).
    pub fn trash(&self, id: &str) -> Result<()> {
        let url = format!("{}/files/{}?fields=id", self.c.api, enc(id));
        self.json(
            "bin",
            self.auth(agent().patch(&url))?
                .send_json(json!({ "trashed": true })),
        )
        .map(|_| ())
    }

    /// Upload `path` as a new file `name` in `parent`. `progress(bytes)` follows each chunk.
    pub fn upload(
        &self,
        parent: &str,
        name: &str,
        path: &Path,
        progress: &dyn Fn(u64),
    ) -> Result<RemoteFile> {
        let url = format!(
            "{}/files?uploadType=resumable&fields={FIELDS}",
            self.c.upload
        );
        self.resumable(
            "POST",
            &url,
            json!({ "name": name, "parents": [parent] }),
            path,
            progress,
        )
    }

    /// Upload `path` as the new content of file `id` (Drive keeps the old one as a revision).
    pub fn replace(&self, id: &str, path: &Path) -> Result<RemoteFile> {
        let url = format!(
            "{}/files/{}?uploadType=resumable&fields={FIELDS}",
            self.c.upload,
            enc(id)
        );
        self.resumable("PATCH", &url, json!({}), path, &|_| {})
    }

    fn resumable(
        &self,
        method: &str,
        url: &str,
        meta: Value,
        path: &Path,
        progress: &dyn Fn(u64),
    ) -> Result<RemoteFile> {
        let io = |e: std::io::Error| Error(format!("{}: {e}", path.display()));
        let mut f = std::fs::File::open(path).map_err(io)?;
        let total = f.metadata().map_err(io)?.len();
        let start = match method {
            "PATCH" => agent().patch(url),
            _ => agent().post(url),
        };
        let start = self
            .auth(start)?
            .header("X-Upload-Content-Type", "application/octet-stream")
            .header("X-Upload-Content-Length", &total.to_string())
            .send_json(meta)
            .answer()
            .map_err(|e| http_err("upload", e))?;
        let session = start
            .header_str("Location")
            .ok_or_else(|| Error(format!("{PRODUCT} gave no upload address")))?
            .to_string();
        let mut at = 0u64;
        let mut buf = vec![0u8; CHUNK];
        loop {
            use std::io::Seek;
            f.seek(std::io::SeekFrom::Start(at)).map_err(io)?;
            let want = ((total - at) as usize).min(CHUNK);
            f.read_exact(&mut buf[..want]).map_err(io)?;
            let range = if total == 0 {
                "bytes */0".to_string()
            } else {
                format!("bytes {at}-{}/{total}", at + want as u64 - 1)
            };
            let mut tries = 0;
            let answer = loop {
                let r = self
                    .auth(agent().put(&session))?
                    .header("Content-Range", &range)
                    .send(&buf[..want])
                    .answer();
                match r {
                    Ok(r) => break Ok(r),
                    // Drive says to retry these; anything else is an answer.
                    Err(Failed::Status(c, body)) if !matches!(c, 500 | 502 | 503 | 504) => {
                        break Err(http_err("upload", Failed::Status(c, body)))
                    }
                    Err(e) => {
                        tries += 1;
                        if tries >= TRIES {
                            break Err(http_err("upload", e));
                        }
                        std::thread::sleep(Duration::from_secs(1 << tries));
                        // Ask how much arrived; carry on from there.
                        if let Ok(r) = self
                            .auth(agent().put(&session))?
                            .header("Content-Range", &format!("bytes */{total}"))
                            .send_empty()
                            .answer()
                        {
                            // A 308 here says how far it got, read below like any other.
                            break Ok(r);
                        }
                    }
                }
            }?;
            match answer.status().as_u16() {
                308 => {
                    at = received(&answer);
                    progress(at);
                }
                200 | 201 => {
                    progress(total);
                    let v: Value = answer
                        .json()
                        .map_err(|e| Error(format!("{PRODUCT} upload: {e}")))?;
                    return Ok(remote(&v));
                }
                s => return Err(Error(format!("{PRODUCT} upload: unexpected answer {s}"))),
            }
        }
    }
}

/// From a 308's `Range: bytes=0-N`, how many bytes Drive has.
fn received(r: &Response) -> u64 {
    r.header_str("Range")
        .and_then(|h| h.rsplit('-').next())
        .and_then(|n| n.trim().parse::<u64>().ok())
        .map_or(0, |n| n + 1)
}

/// MD5 of a file, hex, as Drive reports it; with its blake3 and size, from one read.
pub fn hashes(path: &Path) -> std::io::Result<(String, String, u64)> {
    use md5::Digest;
    let mut f = std::fs::File::open(path)?;
    let mut md = md5::Md5::new();
    let mut b3 = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut n = 0u64;
    loop {
        let k = f.read(&mut buf)?;
        if k == 0 {
            break;
        }
        md.update(&buf[..k]);
        b3.update(&buf[..k]);
        n += k as u64;
    }
    let hex: String = md.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok((hex, b3.finalize().to_hex().to_string(), n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_literals_escape_quotes_and_backslashes() {
        assert_eq!(q_lit("Greg's"), r"'Greg\'s'");
        assert_eq!(q_lit(r"a\b"), r"'a\\b'");
    }

    #[test]
    fn md5_matches_the_known_value() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x");
        std::fs::write(&p, b"The quick brown fox jumps over the lazy dog").unwrap();
        let (md5, _, n) = hashes(&p).unwrap();
        assert_eq!(md5, "9e107d9d372bb6826bd81d3542a419d6");
        assert_eq!(n, 43);
    }
}
