//! Backup places in Google Drive (ADR 0020): sign in once in the browser, then the same
//! copy as a folder place goes up through Drive's API, each file checked against Drive's
//! own MD5. A fake Drive on a loopback port stands in for accounts.google.com and the
//! Drive v3 API, resumable uploads included.

use crate::{env_lock, must_finish};
use argus_engine::commands::dispatch;
use argus_engine::library::{BackupWhen, Copies, DriveAccount, ImportOptions, Library, Place};
use argus_engine::tools::Tools;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};

const ME: &str = "greg@example.com";

#[derive(Clone, Default)]
struct FFile {
    name: String,
    parent: String,
    folder: bool,
    data: Vec<u8>,
    trashed: bool,
    revisions: usize,
}

struct Session {
    /// None: a new file with this name and parent; Some: a new revision of that file.
    replace: Option<String>,
    name: String,
    parent: String,
    total: usize,
    data: Vec<u8>,
}

#[derive(Default)]
struct Fake {
    base: String,
    files: BTreeMap<String, FFile>,
    sessions: HashMap<String, Session>,
    next: usize,
    /// Drive's storage limit, bytes (None: unlimited).
    limit: Option<u64>,
    /// Flip a byte in the next finished upload whose name ends so (a bad network copy).
    corrupt: Option<String>,
    /// Upload sessions started, by file name.
    uploads: Vec<String>,
    /// Every file Argus moved to the bin, by name.
    binned: Vec<String>,
    /// Requests after the first chunk of a session answer 308 with half the bytes, once.
    short_once: bool,
}

impl Fake {
    fn id(&mut self) -> String {
        self.next += 1;
        format!("f{}", self.next)
    }
    fn meta(&self, id: &str) -> Value {
        let f = &self.files[id];
        let mut v = json!({ "id": id, "name": f.name, "trashed": f.trashed });
        if f.folder {
            v["mimeType"] = json!("application/vnd.google-apps.folder");
        } else {
            v["size"] = json!(f.data.len().to_string());
            v["md5Checksum"] = json!(md5_hex(&f.data));
        }
        v
    }
    /// Live files called `name` (any, if None) in `parent`.
    fn find(&self, parent: &str, name: Option<&str>) -> Vec<String> {
        self.files
            .iter()
            .filter(|(_, f)| !f.trashed && f.parent == parent && name.is_none_or(|n| f.name == n))
            .map(|(id, _)| id.clone())
            .collect()
    }
    /// The live file at `path` ("Argus-Backup/library/originals/..."), from My Drive's top.
    fn at(&self, path: &str) -> Option<String> {
        let mut parent = "root".to_string();
        for part in path.split('/') {
            parent = self.find(&parent, Some(part)).into_iter().next()?;
        }
        Some(parent)
    }
    fn usage(&self) -> u64 {
        self.files.values().map(|f| f.data.len() as u64).sum()
    }
}

fn md5_hex(data: &[u8]) -> String {
    let d = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(d.path(), data).unwrap();
    argus_engine::google_drive::hashes(d.path()).unwrap().0
}

fn serve(fake: Arc<Mutex<Fake>>) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    fake.lock().unwrap().base = base.clone();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let fake = fake.clone();
            std::thread::spawn(move || handle(s, &fake));
        }
    });
    base
}

fn unenc(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                let h = std::str::from_utf8(&b[i + 1..i + 3]).unwrap();
                out.push(u8::from_str_radix(h, 16).unwrap());
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap()
}

fn param(query: &str, key: &str) -> Option<String> {
    query
        .split('&')
        .find_map(|kv| kv.strip_prefix(&format!("{key}=")))
        .map(unenc)
}

/// The quoted strings in a Drive query, unescaped.
fn literals(q: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    let mut it = q.chars();
    while let Some(c) = it.next() {
        match (&mut cur, c) {
            (Some(s), '\\') => s.push(it.next().unwrap()),
            (Some(_), '\'') => out.push(cur.take().unwrap()),
            (Some(s), c) => s.push(c),
            (None, '\'') => cur = Some(String::new()),
            (None, _) => {}
        }
    }
    out
}

fn handle(s: TcpStream, fake: &Mutex<Fake>) {
    let mut r = BufReader::new(s.try_clone().unwrap());
    let mut line = String::new();
    r.read_line(&mut line).unwrap();
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("").to_string();
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let (mut len, mut auth, mut range) = (0usize, String::new(), String::new());
    loop {
        let mut h = String::new();
        r.read_line(&mut h).unwrap();
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        let (k, v) = h.split_once(':').unwrap();
        match k.to_ascii_lowercase().as_str() {
            "content-length" => len = v.trim().parse().unwrap(),
            "authorization" => auth = v.trim().to_string(),
            "content-range" => range = v.trim().to_string(),
            _ => {}
        }
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body).unwrap();
    let text = String::from_utf8_lossy(&body).into_owned();
    let mut f = fake.lock().unwrap();
    if path != "/token" {
        assert!(
            auth == "Bearer a2" || (auth == "Bearer a1" && path == "/drive/v3/about"),
            "{method} {path}: {auth}: sign-in's token only asks whose account it is"
        );
    }
    let json_body = || serde_json::from_str::<Value>(&text).unwrap_or(Value::Null);
    let ok = |v: Value| (200, Vec::<(String, String)>::new(), v.to_string());
    let (code, headers, reply) = match (method.as_str(), path) {
        ("POST", "/token") if text.contains("grant_type=authorization_code") => {
            assert!(text.contains("code=good-code"), "{text}");
            assert!(
                text.contains("code_verifier="),
                "PKCE verifier sent: {text}"
            );
            ok(json!({ "access_token": "a1", "refresh_token": "r1" }))
        }
        ("POST", "/token") => {
            assert!(text.contains("refresh_token=r1"), "{text}");
            ok(json!({ "access_token": "a2" }))
        }
        ("GET", "/drive/v3/about") if auth == "Bearer a1" => {
            ok(json!({ "user": { "emailAddress": ME } }))
        }
        ("GET", "/drive/v3/about") => ok(json!({ "storageQuota": {
            "limit": f.limit.map(|l| l.to_string()),
            "usage": f.usage().to_string(),
        } })),
        ("GET", "/drive/v3/files") => {
            let q = param(query, "q").unwrap();
            assert!(q.contains("trashed = false"), "{q}");
            let lits = literals(&q);
            let name = q.contains(" name = ").then(|| lits[1].as_str());
            let ids = f.find(&lits[0], name);
            let files: Vec<Value> = ids.iter().map(|id| f.meta(id)).collect();
            ok(json!({ "files": files }))
        }
        ("POST", "/drive/v3/files") => {
            let v = json_body();
            assert_eq!(v["mimeType"], "application/vnd.google-apps.folder");
            let id = f.id();
            f.files.insert(
                id.clone(),
                FFile {
                    name: v["name"].as_str().unwrap().into(),
                    parent: v["parents"][0].as_str().unwrap().into(),
                    folder: true,
                    ..Default::default()
                },
            );
            ok(json!({ "id": id }))
        }
        ("GET", p) if p.starts_with("/drive/v3/files/") => {
            let id = &p["/drive/v3/files/".len()..];
            match f.files.get(id) {
                None => (
                    404,
                    vec![],
                    json!({ "error": { "message": "File not found" } }).to_string(),
                ),
                Some(file) if query.contains("alt=media") => {
                    let data = String::from_utf8_lossy(&file.data).into_owned();
                    (200, vec![], data)
                }
                Some(_) => ok(f.meta(id)),
            }
        }
        ("PATCH", p) if p.starts_with("/drive/v3/files/") => {
            let id = p["/drive/v3/files/".len()..].to_string();
            assert_eq!(
                json_body(),
                json!({ "trashed": true }),
                "Argus only ever bins"
            );
            let file = f.files.get_mut(&id).unwrap();
            file.trashed = true;
            let name = file.name.clone();
            f.binned.push(name);
            ok(json!({ "id": id }))
        }
        (m @ ("POST" | "PATCH"), p) if p.starts_with("/upload/drive/v3/files") => {
            assert_eq!(param(query, "uploadType").as_deref(), Some("resumable"));
            let v = json_body();
            let replace = (m == "PATCH").then(|| p["/upload/drive/v3/files/".len()..].to_string());
            let (name, parent) = match &replace {
                Some(id) => (f.files[id].name.clone(), f.files[id].parent.clone()),
                None => (
                    v["name"].as_str().unwrap().to_string(),
                    v["parents"][0].as_str().unwrap().to_string(),
                ),
            };
            f.uploads.push(name.clone());
            f.next += 1;
            let sid = format!("s{}", f.next);
            f.sessions.insert(
                sid.clone(),
                Session {
                    replace,
                    name,
                    parent,
                    total: 0,
                    data: Vec::new(),
                },
            );
            let loc = format!("{}/session/{sid}", f.base);
            (200, vec![("Location".into(), loc)], "{}".into())
        }
        ("PUT", p) if p.starts_with("/session/") => {
            let sid = p["/session/".len()..].to_string();
            let (span, total) = range
                .strip_prefix("bytes ")
                .unwrap()
                .split_once('/')
                .unwrap();
            let total: usize = total.parse().unwrap();
            let short = f.short_once && !body.is_empty();
            if short {
                f.short_once = false;
            }
            let sess = f.sessions.get_mut(&sid).unwrap();
            sess.total = total;
            if span != "*" {
                let start: usize = span.split_once('-').unwrap().0.parse().unwrap();
                assert_eq!(
                    start,
                    sess.data.len(),
                    "chunks follow on from what Drive has"
                );
                let take = if short { body.len() / 2 } else { body.len() };
                sess.data.extend_from_slice(&body[..take]);
            }
            if sess.data.len() < total {
                let have = sess.data.len();
                let h = if have == 0 {
                    vec![]
                } else {
                    vec![("Range".into(), format!("bytes=0-{}", have - 1))]
                };
                (308, h, String::new())
            } else {
                let sess = f.sessions.remove(&sid).unwrap();
                let mut data = sess.data;
                if f.corrupt
                    .as_ref()
                    .is_some_and(|c| sess.name.ends_with(c.as_str()))
                {
                    f.corrupt = None;
                    data[0] ^= 0xff;
                }
                let id = match sess.replace {
                    Some(id) => {
                        let file = f.files.get_mut(&id).unwrap();
                        file.data = data;
                        file.revisions += 1;
                        id
                    }
                    None => {
                        let id = f.id();
                        f.files.insert(
                            id.clone(),
                            FFile {
                                name: sess.name,
                                parent: sess.parent,
                                data,
                                ..Default::default()
                            },
                        );
                        id
                    }
                };
                ok(f.meta(&id))
            }
        }
        _ => (
            404,
            vec![],
            json!({ "error": { "message": format!("no {method} {path}") } }).to_string(),
        ),
    };
    drop(f);
    let mut s = s;
    let mut head = format!(
        "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        reply.len()
    );
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(reply.as_bytes());
}

fn write_jpeg(path: &Path, seed: u8) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let data: Vec<u8> = (0..64 * 48 * 3)
        .map(|i| (i as u8).wrapping_mul(seed))
        .collect();
    jpeg_encoder::Encoder::new_file(path, 90)
        .unwrap()
        .encode(&data, 64, 48, jpeg_encoder::ColorType::Rgb)
        .unwrap();
}

/// A Library with one Shoot copied in: 2 Photos.
fn library(dir: &Path) -> std::path::PathBuf {
    let card = dir.join("card");
    write_jpeg(&card.join("a.jpg"), 3);
    write_jpeg(&card.join("b.jpg"), 5);
    let root = dir.join("library");
    let mut lib = Library::open(&root).unwrap();
    lib.import(
        &card,
        &ImportOptions {
            copy: true,
            ..Default::default()
        },
    )
    .unwrap();
    root
}

fn drive_place() -> Place {
    Place {
        id: String::new(),
        name: String::new(),
        folder: Default::default(),
        copies: Copies::Originals,
        include_elsewhere: false,
        when: BackupWhen::Manual,
        keep_snapshots: 3,
        verify_monthly: true,
        copy_name: String::new(),
        google_drive: Some(DriveAccount { account: ME.into() }),
    }
}

fn point_at(base: &str, dir: &Path) {
    std::env::set_var("ARGUS_GOOGLE_AUTH", format!("{base}/auth"));
    std::env::set_var("ARGUS_GOOGLE_TOKEN", format!("{base}/token"));
    std::env::set_var("ARGUS_GOOGLE_DRIVE_API", format!("{base}/drive/v3"));
    std::env::set_var(
        "ARGUS_GOOGLE_DRIVE_UPLOAD",
        format!("{base}/upload/drive/v3"),
    );
    std::env::set_var("ARGUS_GOOGLE_DRIVE_TOKENS", dir.join("google-drive.json"));
    std::env::set_var(
        "ARGUS_GOOGLE_DRIVE_CLIENT_ID",
        "argus.apps.googleusercontent.com",
    );
    std::env::set_var("ARGUS_GOOGLE_DRIVE_CLIENT_SECRET", "public-secret");
}

fn sign_in(root: &Path) {
    let tools = Tools::new(root.to_path_buf());
    let run = |cmd: &str, a: Value| dispatch(&tools, cmd, a);
    let url = run("google_drive_connect", json!({ "open": false })).unwrap()["auth_url"]
        .as_str()
        .unwrap()
        .to_string();
    let q = url.split_once('?').unwrap().1;
    assert_eq!(
        param(q, "scope").unwrap(),
        "https://www.googleapis.com/auth/drive.file",
        "Argus sees only the files it made"
    );
    assert_eq!(param(q, "code_challenge_method").unwrap(), "S256");
    let redirect = param(q, "redirect_uri").unwrap();
    assert!(redirect.starts_with("http://127.0.0.1:"), "{redirect}");
    let state = param(q, "state").unwrap();
    ureq::get(&format!("{redirect}/?state={state}&code=good-code"))
        .call()
        .unwrap();
    must_finish(10, "Drive sign-in", move || loop {
        let st = dispatch(&tools, "google_drive_status", json!({})).unwrap();
        if st["waiting"] == json!(false) {
            assert_eq!(st["error"], json!(null));
            assert_eq!(st["accounts"], json!([ME]));
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20)); // sleep-ok: polling a sign-in thread
    });
}

fn originals(f: &Fake) -> Vec<String> {
    let mut v: Vec<String> = f
        .files
        .values()
        .filter(|x| !x.trashed && x.name.ends_with(".jpg"))
        .map(|x| x.name.clone())
        .collect();
    v.sort();
    v
}

#[test]
fn signs_in_backs_up_to_drive_checks_md5s_and_never_bins_a_good_copy() {
    let _env = env_lock();
    let tmp = tempfile::tempdir().unwrap();
    let fake = Arc::new(Mutex::new(Fake::default()));
    let base = serve(fake.clone());
    point_at(&base, tmp.path());
    let root = library(tmp.path());
    let lib = Library::open(&root).unwrap();

    // Not signed in: no place.
    let err = lib.add_backup_place(drive_place()).unwrap_err();
    assert!(err.0.contains("Sign in to Google Drive"), "{}", err.0);
    sign_in(&root);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let m = std::fs::metadata(tmp.path().join("google-drive.json")).unwrap();
        assert_eq!(
            m.permissions().mode() & 0o777,
            0o600,
            "the token is the person's alone"
        );
    }
    let p = lib.add_backup_place(drive_place()).unwrap();
    assert_eq!(p.name, "Google Drive");
    assert!(
        lib.add_backup_place(drive_place()).is_err(),
        "one place per account"
    );

    // First run: the database, a dated copy, both originals and the manifest, all under
    // Argus-Backup/library/. Uploads go in pieces and carry on from what Drive has.
    fake.lock().unwrap().short_once = true;
    let first = lib
        .run_backup(&p.id, None, false, "First", None, &|_, _| {})
        .unwrap();
    assert!(first.done && first.failed.is_empty(), "{:?}", first.failed);
    assert_eq!(first.copied_files, 2);
    {
        let f = fake.lock().unwrap();
        assert!(f.at("Argus-Backup/library/library.db").is_some());
        assert!(f.at("Argus-Backup/library/argus-backup.json").is_some());
        let dated = f.at("Argus-Backup/library/backups").unwrap();
        assert_eq!(f.find(&dated, None).len(), 1);
        assert_eq!(originals(&f).len(), 2);
        assert!(f.binned.is_empty());
    }
    let st = &lib.backup_status(&[]).unwrap()[0];
    assert_eq!((st.photos_in, st.waiting), (2, 0));
    assert_eq!(st.status, "up to date");

    // Again: nothing new goes up; the database is a new revision of the same file.
    fake.lock().unwrap().uploads.clear();
    let again = lib
        .run_backup(&p.id, None, false, "Again", None, &|_, _| {})
        .unwrap();
    assert_eq!((again.copied_files, again.skipped), (0, 2));
    {
        let f = fake.lock().unwrap();
        assert!(
            f.uploads.iter().all(|n| !n.ends_with(".jpg")),
            "{:?}",
            f.uploads
        );
        let db = f.at("Argus-Backup/library/library.db").unwrap();
        assert_eq!(f.files[&db].revisions, 1);
    }

    // A run killed before its manifest was saved: the next finds the uploads by name and
    // adopts them, because size and MD5 match, without uploading them again.
    {
        let mut f = fake.lock().unwrap();
        let m = f.at("Argus-Backup/library/argus-backup.json").unwrap();
        f.files.remove(&m);
        f.uploads.clear();
    }
    std::fs::remove_dir_all(root.join("cache/backup-drive")).unwrap();
    let adopt = lib
        .run_backup(&p.id, None, false, "After a crash", None, &|_, _| {})
        .unwrap();
    assert!(adopt.failed.is_empty(), "{:?}", adopt.failed);
    assert!(
        fake.lock()
            .unwrap()
            .uploads
            .iter()
            .all(|n| !n.ends_with(".jpg")),
        "adopted, not uploaded twice"
    );

    // The monthly check reads Drive's MD5s, downloads nothing, and all match.
    let ok = lib
        .run_backup(&p.id, None, true, "Check", None, &|_, _| {})
        .unwrap();
    assert!(ok.differ.is_empty(), "{:?}", ok.differ);
    assert_eq!(ok.verified_files, 2);

    // Something changes a copy in Drive (or bins it): the check finds both.
    {
        let mut f = fake.lock().unwrap();
        let names = originals(&f);
        let a = f.files.values_mut().find(|x| x.name == names[0]).unwrap();
        a.data[10] ^= 0xff;
        let b = f.files.values_mut().find(|x| x.name == names[1]).unwrap();
        b.trashed = true;
    }
    let bad = lib
        .run_backup(&p.id, None, true, "Check", None, &|_, _| {})
        .unwrap();
    assert_eq!(bad.differ.len(), 2);
    assert_eq!(lib.backup_status(&[]).unwrap()[0].status, "failed");
    assert!(
        fake.lock().unwrap().binned.is_empty(),
        "Argus never bins a copy it didn't just upload wrong"
    );
    // The Library's own originals are untouched by all of it.
    assert_eq!(
        Library::open(&root)
            .unwrap()
            .missing_originals()
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn a_bad_upload_goes_to_the_bin_and_up_again_and_a_full_drive_stops_before_starting() {
    let _env = env_lock();
    let tmp = tempfile::tempdir().unwrap();
    let fake = Arc::new(Mutex::new(Fake::default()));
    let base = serve(fake.clone());
    point_at(&base, tmp.path());
    let root = library(tmp.path());
    let tools = Tools::new(root.clone());
    let lib = Library::open(&root).unwrap();
    sign_in(&root);
    let p = lib.add_backup_place(drive_place()).unwrap();

    // Drive is full: nothing goes up, and the error says what to do.
    fake.lock().unwrap().limit = Some(1000);
    // Settings sees it coming: the estimate reads Drive's quota and says it won't fit.
    let est = dispatch(
        &tools,
        "estimate_backup",
        json!({ "google_drive_account": ME, "copies": "originals" }),
    )
    .unwrap();
    assert_eq!(est["fits"], json!(false), "{est}");
    assert!(est["free_bytes"].as_u64().unwrap() <= 1000, "{est}");
    assert!(est["bytes"].as_u64().unwrap() > 1000, "{est}");
    let err = lib
        .run_backup(&p.id, None, false, "First", None, &|_, _| {})
        .unwrap_err();
    assert!(err.0.contains("free some space in Drive"), "{}", err.0);
    assert!(fake.lock().unwrap().uploads.is_empty());
    fake.lock().unwrap().limit = Some(1 << 40);
    let est = dispatch(
        &tools,
        "estimate_backup",
        json!({ "google_drive_account": ME }),
    )
    .unwrap();
    assert_eq!(est["fits"], json!(true), "{est}");

    // One original arrives damaged: it goes to the bin, the run says so, the other counts.
    fake.lock().unwrap().corrupt = Some(".jpg".into());
    let first = lib
        .run_backup(&p.id, None, false, "First", None, &|_, _| {})
        .unwrap();
    assert_eq!(first.copied_files, 1);
    assert_eq!(first.failed.len(), 1);
    assert!(
        first.failed[0].contains("didn't match"),
        "{:?}",
        first.failed
    );
    {
        let f = fake.lock().unwrap();
        assert_eq!(f.binned.len(), 1);
        assert_eq!(originals(&f).len(), 1);
    }
    assert_eq!(lib.backup_status(&[]).unwrap()[0].waiting, 1);

    // The next run uploads it again, and it matches.
    let second = lib
        .run_backup(&p.id, None, false, "Again", None, &|_, _| {})
        .unwrap();
    assert!(second.failed.is_empty(), "{:?}", second.failed);
    assert_eq!(second.copied_files, 1);
    assert_eq!(originals(&fake.lock().unwrap()).len(), 2);

    // A different file under an original's name is left alone and reported.
    {
        let mut f = fake.lock().unwrap();
        let names = originals(&f);
        let (id, file) = f
            .files
            .iter()
            .find(|(_, x)| x.name == names[0] && !x.trashed)
            .map(|(i, x)| (i.clone(), x.clone()))
            .unwrap();
        f.files.get_mut(&id).unwrap().trashed = true;
        let nid = f.id();
        f.files.insert(
            nid,
            FFile {
                data: b"not a photo".to_vec(),
                ..file
            },
        );
    }
    std::fs::remove_dir_all(root.join("cache/backup-drive")).unwrap();
    {
        let mut f = fake.lock().unwrap();
        let m = f.at("Argus-Backup/library/argus-backup.json").unwrap();
        f.files.remove(&m);
    }
    let clash = lib
        .run_backup(&p.id, None, false, "Clash", None, &|_, _| {})
        .unwrap();
    assert_eq!(clash.failed.len(), 1);
    assert!(
        clash.failed[0].contains("different file"),
        "{:?}",
        clash.failed
    );
    assert_eq!(fake.lock().unwrap().binned.len(), 1, "the stranger stays");

    // Signing out keeps the place; it asks for a sign-in.
    dispatch(&tools, "google_drive_disconnect", json!({ "account": ME })).unwrap();
    assert!(lib.backup_places().unwrap().iter().any(|q| q.id == p.id));
    let err = lib
        .run_backup(&p.id, None, false, "Signed out", None, &|_, _| {})
        .unwrap_err();
    assert!(err.0.contains("sign in again"), "{}", err.0);
}
