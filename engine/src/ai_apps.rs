//! AI apps: the person's own Claude or ChatGPT, on their own plan, driving Argus through
//! `argus mcp`. This module connects them (Settings › AI apps, `argus connect`) and says
//! whether they are; what they may do is [`crate::library::Rules`]. Argus never calls their
//! models and holds no key: the app starts the helper, and the person starts the app.
//!
//! Claude takes a desktop extension (`.mcpb`, a zip with a manifest) that its own window
//! asks the person to install. Extensions a person adds don't update themselves, so ours
//! only starts the helper inside Argus.app and never needs to. The ChatGPT app reads
//! `~/.codex/config.toml`, which it shares with Codex, and offers what's there in its Codex
//! and Work chats only (openai/codex #38162, still open 2026-12-30).

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Write as _;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiApp {
    Claude,
    Chatgpt,
}

impl AiApp {
    pub const ALL: [AiApp; 2] = [AiApp::Claude, AiApp::Chatgpt];

    pub fn name(self) -> &'static str {
        match self {
            AiApp::Claude => "Claude",
            AiApp::Chatgpt => "ChatGPT",
        }
    }

    /// Which app a client is, from the name it gives when it connects.
    pub fn of_client(client: &str) -> Option<Self> {
        let c = client.to_lowercase();
        if c.contains("claude") {
            Some(AiApp::Claude)
        } else if ["codex", "chatgpt", "openai"].iter().any(|n| c.contains(n)) {
            Some(AiApp::Chatgpt)
        } else {
            None
        }
    }

    /// A link that opens a new chat with `prompt` typed and not sent: the person presses
    /// Return, on their own plan.
    pub fn link(self, prompt: &str) -> String {
        let q = crate::google_oauth::enc(prompt);
        match self {
            AiApp::Claude => format!("claude://claude.ai/new?q={q}"),
            AiApp::Chatgpt => format!("codex://new?prompt={q}"),
        }
    }

    /// The Mac apps that count as this one.
    fn bundles(self) -> &'static [&'static str] {
        match self {
            AiApp::Claude => &["Claude.app"],
            AiApp::Chatgpt => &["ChatGPT.app", "Codex.app"],
        }
    }
}

/// Where everything lives, so tests can use a folder of their own.
pub struct Places {
    pub home: PathBuf,
    /// Argus's own config folder, beside `libraries.json`.
    pub config: PathBuf,
}

impl Places {
    pub fn of_this_mac() -> Self {
        Self {
            home: crate::libraries::home(),
            config: crate::libraries::config_file()
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default(),
        }
    }

    fn codex(&self) -> PathBuf {
        std::env::var_os("CODEX_HOME")
            .map_or_else(|| self.home.join(".codex"), PathBuf::from)
            .join("config.toml")
    }

    fn seen(&self) -> PathBuf {
        self.config.join("ai-apps.json")
    }

    fn bundle(&self, app: AiApp) -> Option<PathBuf> {
        [
            PathBuf::from("/Applications"),
            self.home.join("Applications"),
        ]
        .iter()
        .flat_map(|dir| app.bundles().iter().map(move |b| dir.join(b)))
        .find(|p| p.exists())
    }

    /// Each app: whether it's on this Mac, whether Argus is set up in it, and when it last
    /// started the helper.
    pub fn status(&self) -> Value {
        let seen = self.read_seen();
        let apps: Vec<Value> = AiApp::ALL
            .into_iter()
            .map(|app| {
                let last = seen.get(app.name()).cloned().unwrap_or_default();
                let set_up = match app {
                    // Claude keeps its extensions to itself: having called is the proof.
                    AiApp::Claude => !last.is_null(),
                    AiApp::Chatgpt => self.codex_entry().is_some(),
                };
                json!({ "id": app, "name": app.name(), "installed": self.bundle(app).is_some(),
                        "connected": set_up, "last_seen": last })
            })
            .collect();
        json!({ "apps": apps })
    }

    /// Set Argus up in `app`, starting `helper` ([`helper`]). Claude asks the person to
    /// confirm; ChatGPT picks it up the next time it starts.
    pub fn connect(&self, app: AiApp, helper: &Path) -> Result<Value> {
        match app {
            AiApp::Claude => {
                let bundle = self.config.join("Argus.mcpb");
                replace(&bundle, &extension(helper))?;
                Ok(json!({ "file": bundle, "next": "Press Install in Claude." }))
            }
            AiApp::Chatgpt => {
                let file = self.codex();
                let old = match std::fs::read_to_string(&file) {
                    Ok(s) => s,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
                    Err(e) => return Err(Error(format!("{}: {e}", file.display()))),
                };
                let new = with_server(&old, helper)
                    .map_err(|e| Error(format!("{} isn't valid: {e}", file.display())))?;
                if new != old {
                    // A dotfiles link stays a link.
                    replace(&file.canonicalize().unwrap_or(file.clone()), new.as_bytes())?;
                }
                Ok(
                    json!({ "file": file, "next": "Quit ChatGPT and open it again. Argus works in its Codex and Work chats, not in a plain one." }),
                )
            }
        }
    }

    /// Bring `app` forward, with `target` (a file or a link) when there is one.
    pub fn open(&self, app: AiApp, target: Option<&str>) -> Result<()> {
        let bundle = self.bundle(app).ok_or_else(|| {
            Error(format!(
                "{} isn't on this Mac. Install its desktop app and sign in, then try again.",
                app.name()
            ))
        })?;
        let out = std::process::Command::new("/usr/bin/open")
            .arg("-a")
            .arg(&bundle)
            .args(target)
            .output()
            .map_err(|e| Error(format!("{}: {e}", bundle.display())))?;
        if out.status.success() {
            return Ok(());
        }
        Err(Error(format!(
            "{} didn't open. Open it yourself, then try again.",
            app.name()
        )))
    }

    fn codex_entry(&self) -> Option<String> {
        let doc: toml_edit::DocumentMut =
            std::fs::read_to_string(self.codex()).ok()?.parse().ok()?;
        let argus = doc.get("mcp_servers")?.get("argus")?;
        let on = argus.get("enabled").and_then(|e| e.as_bool()) != Some(false);
        argus
            .get("command")?
            .as_str()
            .filter(|_| on)
            .map(str::to_owned)
    }

    /// Remember that a client by this name started the helper just now.
    pub fn saw(&self, client: &str) {
        let Some(app) = AiApp::of_client(client) else {
            return;
        };
        let mut seen = self.read_seen();
        seen[app.name()] = json!(crate::library::time::now());
        let _ = replace(&self.seen(), seen.to_string().as_bytes());
    }

    fn read_seen(&self) -> Value {
        std::fs::read(self.seen())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({}))
    }
}

/// Set Argus up in `app` on this Mac, and for Claude open its Install window. `next` says
/// what the person does now.
pub fn connect(app: AiApp) -> Result<Value> {
    let places = Places::of_this_mac();
    let mut done = places.connect(app, &helper()?)?;
    if app == AiApp::Claude {
        if let Err(e) = places.open(app, done["file"].as_str()) {
            done["next"] = json!(e.to_string());
        }
    }
    Ok(done)
}

/// The `argus` command an AI app should start: this process when it is one, else the copy
/// inside the running Argus.app.
pub fn helper() -> Result<PathBuf> {
    let exe = std::env::current_exe().map_err(|e| Error(e.to_string()))?;
    let inside = exe
        .parent()
        .and_then(Path::parent)
        .map(|contents| contents.join("Resources/bin/argus"));
    if exe.file_stem().is_some_and(|n| n == "argus") {
        return Ok(exe);
    }
    inside.filter(|p| p.is_file()).ok_or_else(|| {
        Error("This copy of Argus was built without its helper. Install the released app.".into())
    })
}

/// Bring Argus to the front because `client` has put something there for the person to answer.
/// Only while they're still in that app: someone who has moved on isn't interrupted.
pub fn show_argus(client: &str) {
    let Some(app) = AiApp::of_client(client) else {
        return;
    };
    let argus = std::env::current_exe().ok();
    let argus = argus.as_deref().and_then(|exe| {
        exe.ancestors()
            .find(|p| p.extension() == Some("app".as_ref()))
    });
    let (Some(argus), Some(front)) = (argus, front_app()) else {
        return;
    };
    if app.bundles().iter().any(|b| front.ends_with(b)) {
        let _ = std::process::Command::new("/usr/bin/open")
            .arg(argus)
            .status();
    }
}

/// The app in front, as `/Applications/Claude.app`. Needs no permission.
fn front_app() -> Option<String> {
    let ask = |args: &[&str]| {
        let out = std::process::Command::new("/usr/bin/lsappinfo")
            .args(args)
            .output()
            .ok()?;
        String::from_utf8(out.stdout).ok()
    };
    let front = ask(&["front"])?;
    bundle_path(&ask(&["info", "-only", "bundlepath", front.trim()])?)
}

/// `"LSBundlePath"="/Applications/Claude.app"` to its path.
fn bundle_path(info: &str) -> Option<String> {
    let path = info.trim().split_once('=')?.1.trim().trim_matches('"');
    path.starts_with('/').then(|| path.to_string())
}

/// How long a call may take: a close look at several RAWs, or a wait for the person.
const CALL_SECONDS: i64 = 300;

/// `config` with Argus among its MCP servers, everything else as it was.
fn with_server(config: &str, helper: &Path) -> std::result::Result<String, toml_edit::TomlError> {
    use toml_edit::{value, Array, DocumentMut, Item, Table};
    let mut doc: DocumentMut = config.parse()?;
    let servers = doc.entry("mcp_servers").or_insert_with(|| {
        let mut t = Table::new();
        t.set_implicit(true);
        Item::Table(t)
    });
    let server = &mut servers["argus"];
    if !server.is_table_like() {
        *server = Item::Table(Table::new());
    }
    server["command"] = value(helper.to_string_lossy().as_ref());
    server["args"] = value(Array::from_iter(["mcp", "--compact"]));
    // Connecting one that was switched off switches it on.
    if server.get("enabled").is_some() {
        server["enabled"] = value(true);
    }
    server["startup_timeout_sec"] = value(30);
    server["tool_timeout_sec"] = value(CALL_SECONDS);
    Ok(doc.to_string())
}

/// The desktop extension for Claude: a manifest, the icon, and a script that starts `helper`.
fn extension(helper: &Path) -> Vec<u8> {
    let manifest = json!({
        "manifest_version": "0.3",
        "name": "argus",
        "display_name": "Argus",
        "version": crate::VERSION,
        "description": "Cull, edit and export the photos in Argus on this Mac.",
        "author": { "name": "Argus" },
        "icon": "icon.png",
        "server": {
            "type": "binary",
            "entry_point": "server/argus.sh",
            "mcp_config": { "command": "/bin/sh", "args": ["${__dirname}/server/argus.sh"], "env": {} }
        },
        "tools_generated": true,
        "compatibility": { "platforms": ["darwin"] }
    });
    let quoted = helper.to_string_lossy().replace('\'', r"'\''");
    let script = format!(
        "#!/bin/sh\n\
         # Starts the helper inside Argus.app, so this extension never needs an update.\n\
         for helper in '{quoted}' /Applications/Argus.app/Contents/Resources/bin/argus \
         \"$HOME/Applications/Argus.app/Contents/Resources/bin/argus\"; do\n\
         \x20 [ -x \"$helper\" ] && exec \"$helper\" mcp --compact\n\
         done\n\
         echo 'Argus is not on this Mac any more. Install it, then connect Claude again in Settings, AI apps.' >&2\n\
         exit 1\n"
    );
    stored_zip(&[
        ("manifest.json", manifest.to_string().as_bytes()),
        ("icon.png", include_bytes!("../../app/icons/128x128@2x.png")),
        ("server/argus.sh", script.as_bytes()),
    ])
}

/// A zip of small files, uncompressed.
fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut index) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let at = out.len() as u32;
        // Version 2.0, no flags, stored, 1980-01-01 00:00, checksum, sizes, name.
        let mut head = Vec::new();
        head.extend([20u8, 0, 0, 0, 0, 0, 0, 0, 0x21, 0]);
        head.extend(crc.sum().to_le_bytes());
        head.extend((data.len() as u32).to_le_bytes());
        head.extend((data.len() as u32).to_le_bytes());
        head.extend((name.len() as u16).to_le_bytes());
        head.extend([0, 0]);
        out.extend(b"PK\x03\x04");
        out.extend(&head);
        out.extend(name.as_bytes());
        out.extend(*data);
        // Made by Unix, so the mode in the high half of the attributes counts.
        index.extend(b"PK\x01\x02");
        index.extend([20u8, 3]);
        index.extend(&head);
        index.extend([0u8; 6]);
        let mode: u32 = if name.ends_with(".sh") {
            0o100755
        } else {
            0o100644
        };
        index.extend((mode << 16).to_le_bytes());
        index.extend(at.to_le_bytes());
        index.extend(name.as_bytes());
    }
    let at = out.len() as u32;
    let n = (files.len() as u16).to_le_bytes();
    out.extend(&index);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(n);
    out.extend(n);
    out.extend((index.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

/// Write `data` whole or not at all.
fn replace(file: &Path, data: &[u8]) -> Result<()> {
    let fail = |e: std::io::Error| Error(format!("{}: {e}", file.display()));
    let dir = file.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(fail)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(fail)?;
    tmp.write_all(data).map_err(fail)?;
    if let Ok(m) = std::fs::metadata(file) {
        let _ = tmp.as_file().set_permissions(m.permissions());
    }
    tmp.persist(file).map_err(|e| fail(e.error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(dir: &Path) -> Places {
        Places {
            home: dir.join("home"),
            config: dir.join("argus"),
        }
    }

    #[test]
    fn chatgpts_config_gains_argus_and_loses_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let p = places(dir.path());
        let file = p.codex();
        let old = "# mine\nmodel = \"x\"  # keep\n\n[mcp_servers.other]\ncommand = \"npx\"\n\n[mcp_servers.argus]\ncommand = \"/old/argus\"\nenv = { A = \"b\" }\nenabled = false\n\n[tail]\na = 1\n";
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, old).unwrap();
        assert_eq!(p.status()["apps"][1]["connected"], false, "switched off");
        p.connect(AiApp::Chatgpt, Path::new("/Apps/It's/argus"))
            .unwrap();
        let new = std::fs::read_to_string(&file).unwrap();
        for kept in [
            "# mine\nmodel = \"x\"  # keep\n",
            "[mcp_servers.other]\ncommand = \"npx\"",
            "env = { A = \"b\" }\nenabled = true",
            "[tail]\na = 1",
        ] {
            assert!(new.contains(kept), "{kept:?} in\n{new}");
        }
        assert_eq!(p.codex_entry().unwrap(), "/Apps/It's/argus");
        assert!(new.contains("args = [\"mcp\", \"--compact\"]"), "{new}");
        p.connect(AiApp::Chatgpt, Path::new("/Apps/It's/argus"))
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            new,
            "twice is once"
        );
    }

    #[test]
    fn a_missing_config_is_made_and_a_broken_one_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let p = places(dir.path());
        p.connect(AiApp::Chatgpt, Path::new("/a/argus")).unwrap();
        let new = std::fs::read_to_string(p.codex()).unwrap();
        assert!(new.starts_with("[mcp_servers.argus]"), "{new}");
        std::fs::write(p.codex(), "model = ").unwrap();
        assert!(p.connect(AiApp::Chatgpt, Path::new("/a/argus")).is_err());
        assert_eq!(std::fs::read_to_string(p.codex()).unwrap(), "model = ");
    }

    #[test]
    fn a_link_carries_the_message_whole() {
        let link = AiApp::Claude.link("Edit these & say \"done\"");
        assert_eq!(
            link,
            "claude://claude.ai/new?q=Edit%20these%20%26%20say%20%22done%22"
        );
        assert!(AiApp::Chatgpt.link("hi").starts_with("codex://new?prompt="));
    }

    #[test]
    fn the_front_app_is_read_from_what_macos_prints() {
        let said = "\"LSBundlePath\"=\"/Applications/Claude.app\"\n";
        assert_eq!(bundle_path(said).unwrap(), "/Applications/Claude.app");
        assert_eq!(bundle_path("\"LSBundlePath\"=[ NULL ]\n"), None);
        assert_eq!(bundle_path(""), None);
    }

    #[test]
    fn a_client_that_called_is_remembered_by_app() {
        let dir = tempfile::tempdir().unwrap();
        let p = places(dir.path());
        assert_eq!(p.status()["apps"][0]["connected"], false);
        p.saw("claude-ai");
        p.saw("some other thing");
        let s = p.status();
        assert_eq!(s["apps"][0]["connected"], true, "{s}");
        assert_eq!(s["apps"][1]["connected"], false, "{s}");
        assert_eq!(AiApp::of_client("codex-mcp-client"), Some(AiApp::Chatgpt));
    }
}
