//! The chat seam every AI feature shares: [`Chat`] takes one model turn (a system prompt and
//! the conversation so far, with images) and returns the model's raw reply, which each
//! caller parses against its own JSON Schema (Suggestions, Keywords, Preset ranking, Shoot
//! names). Ollama enforces the schema as structured output; Claude Code and the Claude API
//! are told the shape in the prompt; `rules` is no model at all.
//!
//! The Agent chat that used to live here was removed on 2026-11-28 (Greg: "remove the agent
//! chat feature and therefore our dependency on the heavier models").

use crate::compute::{Compute, OllamaProcesses, Throttle};
use crate::providers::{Claude, ClaudeCode, Ollama};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::Duration;

/// One message of the conversation as the model sees it.
#[derive(Debug, Clone)]
pub struct Msg {
    pub role: Role,
    pub text: String,
    /// JPEGs that go with the text.
    pub images: Vec<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// The person, or tool results handed back.
    User,
    /// The model's own earlier replies.
    Model,
}

/// A Provider that can take one model turn: the conversation so far in, the model's raw
/// reply (JSON) out. `system` is the same on every turn.
pub trait Chat {
    fn next(&self, system: &str, convo: &[Msg]) -> Result<String>;
    /// Hold each reply to at most `tokens` output tokens, for a caller that knows how long
    /// a good reply runs. Providers without a per-request cap ignore it.
    fn cap_output(&mut self, _tokens: u32) {}
    /// Run on the first of `models` that is installed locally, if any, for batch work that
    /// has a faster model benched for it. Providers without a model choice ignore it.
    fn prefer_models(&mut self, _models: &[&str]) {}
}

/// A model by Provider name whose replies follow `format` (a JSON Schema). Ollama enforces
/// it as structured output; the others are told the shape in the prompt.
pub fn chat_with_format(
    name: Option<&str>,
    compute: Option<Compute>,
    format: Value,
) -> Result<Box<dyn Chat>> {
    let env = std::env::var("ARGUS_PROVIDER").ok();
    match name.or(env.as_deref()).unwrap_or("ollama") {
        "ollama" => {
            let mut o = Ollama::for_chat();
            if let Some(c) = compute {
                o.compute = c;
            }
            let mut chat = OllamaChat {
                o,
                format,
                think: std::env::var("ARGUS_OLLAMA_THINK").is_ok_and(|v| v == "1")
                    || crate::variant::current().is_ok_and(|v| v.think == Some(true)),
                max_tokens: None,
                throttle: Mutex::new(None),
                installed: None,
            };
            // The same model's MLX build, when installed, runs faster at the same quality.
            chat.prefer_models(&[]);
            Ok(Box::new(chat))
        }
        "claude-code" => Ok(Box::new(ClaudeCodeChat::new(ClaudeCode::from_env())?)),
        "claude-api" | "claude" => Ok(Box::new(Claude::from_env()?)),
        "rules" => Ok(Box::new(NoModel)),
        other => Err(Error(format!(
            "unknown provider {other:?}; use ollama, claude-code, claude-api or rules"
        ))),
    }
}

/// No model: every Suggestion is its take's starting edit (Auto, the Edit head, the
/// Adaptive layer and the character's look) with nothing changed, so benches can score
/// what the model adds on top (thread "Depend on fewer AI models", 2026-11-28).
struct NoModel;

impl Chat for NoModel {
    fn next(&self, _system: &str, _convo: &[Msg]) -> Result<String> {
        Ok(r#"{"suggestions":[{},{},{},{},{}]}"#.into())
    }
}

fn b64(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// A local model through Ollama, kept to the step schema by structured output. Loads the
/// model at full speed, then throttles it to the Compute level until the request is done.
struct OllamaChat {
    o: Ollama,
    format: Value,
    /// Let a thinking model (Qwen) reason before it answers. Off unless
    /// ARGUS_OLLAMA_THINK=1: a Suggestion or a Keyword reply is short JSON, and a thinking trace
    /// is thousands of tokens that multiplied Suggestions' time per Photo.
    think: bool,
    /// The caller's cap on output tokens ([`Chat::cap_output`]); else [`max_output_tokens`].
    max_tokens: Option<u32>,
    throttle: Mutex<Option<Throttle>>,
    /// The models Ollama has pulled, read once by [`Chat::prefer_models`].
    installed: Option<Vec<String>>,
}

impl OllamaChat {
    /// The /api/chat request body for one turn. Public to the crate for tests.
    fn body(&self, system: &str, convo: &[Msg]) -> Value {
        let mut messages = vec![json!({ "role": "system", "content": system })];
        for m in convo {
            let mut msg = json!({
                "role": if m.role == Role::User { "user" } else { "assistant" },
                "content": m.text,
            });
            if !m.images.is_empty() {
                msg["images"] = m.images.iter().map(|i| Value::String(b64(i))).collect();
            }
            messages.push(msg);
        }
        let mut options = self.o.options();
        options["num_predict"] = json!(self
            .max_tokens
            .map_or(max_output_tokens(), |n| n.min(max_output_tokens())));
        json!({
            "model": self.o.model,
            "stream": false,
            "format": self.format,
            "keep_alive": "30m",
            "think": self.think,
            "options": options,
            "messages": messages
        })
    }
}

/// Most output tokens one Ollama turn may produce. A step is a few hundred tokens of JSON,
/// but Qwen sometimes loops: one Suggestions turn ran 63k tokens for 40 minutes holding the
/// model lock (2026-10-19). `num_predict` is a per-request option, so it doesn't reload
/// the model. ARGUS_OLLAMA_MAX_TOKENS overrides.
fn max_output_tokens() -> u32 {
    std::env::var("ARGUS_OLLAMA_MAX_TOKENS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8192)
}

/// One line on stderr per model request: where its time went. Ollama reports durations in ns.
pub(crate) fn log_timing(model: &str, resp: &Value, wall: Duration) {
    let s = |k: &str| resp[k].as_f64().unwrap_or(0.0) / 1e9;
    let n = |k: &str| resp[k].as_u64().unwrap_or(0);
    let gen = s("eval_duration");
    eprintln!(
        "argus ollama: {model} {:.1}s wall, load {:.1}s, prompt {} tok in {:.1}s, \
         output {} tok in {:.1}s ({:.0} tok/s), thinking {} chars",
        wall.as_secs_f64(),
        s("load_duration"),
        n("prompt_eval_count"),
        s("prompt_eval_duration"),
        n("eval_count"),
        gen,
        if gen > 0.0 {
            n("eval_count") as f64 / gen
        } else {
            0.0
        },
        resp["message"]["thinking"].as_str().map_or(0, str::len),
    );
    let prompt_s = s("prompt_eval_duration");
    crate::debug_log::event(
        "ollama",
        serde_json::json!({
            "model": model,
            "who": crate::model_lock::who(),
            "wall_s": wall.as_secs_f64(),
            "load_s": s("load_duration"),
            "prompt_tokens": n("prompt_eval_count"),
            "prompt_s": prompt_s,
            "prompt_tok_s": if prompt_s > 0.0 { n("prompt_eval_count") as f64 / prompt_s } else { 0.0 },
            "output_tokens": n("eval_count"),
            "output_s": gen,
            "output_tok_s": if gen > 0.0 { n("eval_count") as f64 / gen } else { 0.0 },
            "thinking_chars": resp["message"]["thinking"].as_str().map_or(0, str::len),
            "done_reason": resp["done_reason"],
        }),
    );
}

/// One `claude -p` run in the Debug log: what it took and cost, from its JSON output.
pub(crate) fn log_claude(model: &str, out: &std::process::Output, wall: Duration) {
    let v: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
    crate::debug_log::event(
        "claude",
        serde_json::json!({
            "model": model,
            "who": crate::model_lock::who(),
            "wall_s": wall.as_secs_f64(),
            "exit": out.status.code(),
            "ok": out.status.success() && v["is_error"] != true,
            "duration_api_ms": v["duration_api_ms"],
            "turns": v["num_turns"],
            "cost_usd": v["total_cost_usd"],
            "usage": v["usage"],
            "stderr": String::from_utf8_lossy(&out.stderr).chars().take(500).collect::<String>(),
        }),
    );
}

impl Chat for OllamaChat {
    fn cap_output(&mut self, tokens: u32) {
        self.max_tokens = Some(tokens);
    }

    fn prefer_models(&mut self, models: &[&str]) {
        // Asked once per chat: a Queue job calls this again after chat_with_format did.
        if self.installed.is_none() {
            match self.o.model_names() {
                Ok(names) => self.installed = Some(names),
                Err(_) => return,
            }
        }
        self.o.model = crate::providers::pick_model(
            &self.o.model,
            crate::providers::model_pinned(),
            self.installed.as_deref().unwrap_or_default(),
            models,
        );
    }

    fn next(&self, system: &str, convo: &[Msg]) -> Result<String> {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(3 * 3600))
            .build();
        // lock-lint: ok, Throttle::start spawns its own thread (the name matches a parallel `start`).
        let mut throttle = self.throttle.lock().unwrap();
        if throttle.is_none() {
            self.o.post(&agent, self.o.load_body())?;
            let local = ["127.0.0.1", "localhost", "[::1]", "0.0.0.0"]
                .iter()
                .any(|h| self.o.base_url.contains(h));
            if local {
                *throttle = Some(Throttle::start(self.o.compute, OllamaProcesses));
            }
        }
        drop(throttle);
        let start = std::time::Instant::now();
        let mut body = self.body(system, convo);
        let cap = body["options"]["num_predict"].clone();
        let resp = match self.o.post(&agent, body.clone()) {
            // A model that can't think rejects even think: false on some Ollama versions.
            Err(e) if e.0.contains("does not support thinking") => {
                body.as_object_mut().unwrap().remove("think");
                self.o.post(&agent, body)?
            }
            r => r?,
        };
        log_timing(&self.o.model, &resp, start.elapsed());
        if resp["done_reason"] == "length" {
            return Err(Error::reply_cut_short(&self.o.model, cap));
        }
        Ok(resp["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_string())
    }
}

impl Chat for Claude {
    fn next(&self, system: &str, convo: &[Msg]) -> Result<String> {
        let messages: Vec<Value> = convo
            .iter()
            .map(|m| {
                let mut content = vec![json!({ "type": "text", "text": m.text })];
                for i in &m.images {
                    content.push(json!({ "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": b64(i) } }));
                }
                json!({ "role": if m.role == Role::User { "user" } else { "assistant" }, "content": content })
            })
            .collect();
        let body = json!({ "model": self.model, "max_tokens": 4000, "system": system, "messages": messages });
        let resp = self.send(body, None)?;
        if resp["stop_reason"] == "refusal" {
            return Err(Error("Claude declined this request".into()));
        }
        Ok(resp["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect())
    }
}

/// Claude Code on the person's plan (`claude -p`, ADR 0006). The first turn starts a
/// session and later turns resume it, so only new messages are sent. Images go to a temp
/// folder that Claude Code reads with its Read tool.
struct ClaudeCodeChat {
    cc: ClaudeCode,
    dir: tempfile::TempDir,
    /// The session id, how many messages it has seen, images written, and its system prompt.
    session: Mutex<(Option<String>, usize, usize, Option<String>)>,
}

impl ClaudeCodeChat {
    fn new(cc: ClaudeCode) -> Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix("argus-chat-")
            .tempdir()
            .map_err(|e| Error(format!("chat temp dir: {e}")))?;
        Ok(Self {
            cc,
            dir,
            session: Mutex::new((None, 0, 0, None)),
        })
    }
}

impl Chat for ClaudeCodeChat {
    fn next(&self, system: &str, convo: &[Msg]) -> Result<String> {
        let mut s = self.session.lock().unwrap();
        let (session, seen, images, last_system) = &mut *s;
        // A conversation that didn't grow from the last one (Suggestions' review rounds
        // reuse one Chat) starts a fresh session rather than resuming the old one.
        if convo.len() <= *seen || last_system.as_deref() != Some(system) {
            *session = None;
            *seen = 0;
            *last_system = Some(system.to_string());
        }
        let mut prompt = String::new();
        // The model's own replies are already in the session; send only the rest.
        for m in &convo[*seen..] {
            if m.role == Role::Model && session.is_some() {
                continue;
            }
            prompt += if m.role == Role::Model {
                "[Your earlier reply]\n"
            } else {
                ""
            };
            prompt += &m.text;
            prompt.push('\n');
            for img in &m.images {
                *images += 1;
                let path = self.dir.path().join(format!("{:03}.jpg", *images));
                std::fs::write(&path, img).map_err(|e| Error(format!("chat image: {e}")))?;
                prompt += &format!(
                    "Image: {} (look at it with the Read tool)\n",
                    path.display()
                );
            }
            prompt.push('\n');
        }
        prompt += "Reply with only the JSON object.";
        let mut extra = vec!["--system-prompt", system];
        if let Some(id) = session.as_deref() {
            extra.extend(["--resume", id]);
        }
        let v = self.cc.run(&prompt, self.dir.path(), &extra)?;
        *session = v["session_id"]
            .as_str()
            .map(String::from)
            .or(session.take());
        *seen = convo.len();
        Ok(v["result"].as_str().unwrap_or_default().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake `claude` that logs its arguments and answers `result`, or an error.
    #[cfg(unix)]
    fn fake_claude(dir: &std::path::Path, result: &str, is_error: bool) -> ClaudeCode {
        use std::os::unix::fs::PermissionsExt;
        let bin = dir.join("claude");
        let reply = json!({ "result": result, "is_error": is_error, "session_id": "s1" });
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\ncat <<'EOF'\n{}\nEOF\n",
            dir.join("args").display(),
            reply
        );
        std::fs::write(&bin, script).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        ClaudeCode {
            bin: bin.display().to_string(),
            model: "opus".into(),
        }
    }

    /// The cull and Chat start Claude Code through one `run`: same flags, same errors, and
    /// Chat's second turn resumes the session the first one started.
    #[cfg(unix)]
    #[test]
    fn claude_code_cull_and_chat_share_one_run() {
        use crate::cull::Provider;
        let t = tempfile::tempdir().unwrap();
        let cc = fake_claude(t.path(), r#"{"summary":"ok","photos":[]}"#, false);
        let sheet = crate::cull::ContactSheet {
            shoot: 1,
            shoot_name: "2026-12-05_test".into(),
            photos: vec![],
            context: None,
        };
        assert_eq!(cc.cull(&sheet).unwrap().summary, "ok");
        let chat = ClaudeCodeChat::new(fake_claude(t.path(), "{}", false)).unwrap();
        let turn = |text: &str| Msg {
            role: Role::User,
            text: text.into(),
            images: vec![],
        };
        assert_eq!(chat.next("sys", &[turn("a")]).unwrap(), "{}");
        let reply = Msg {
            role: Role::Model,
            text: "{}".into(),
            images: vec![],
        };
        chat.next("sys", &[turn("a"), reply, turn("b")]).unwrap();
        let args = std::fs::read_to_string(t.path().join("args")).unwrap();
        assert_eq!(args.matches("--allowedTools").count(), 3, "{args}");
        assert!(args.contains("--system-prompt\nsys"), "{args}");
        assert!(args.contains("--resume\ns1"), "{args}");
        let failing = fake_claude(t.path(), "not signed in", true);
        let err = failing.cull(&sheet).unwrap_err().0;
        assert!(err.contains("claude auth login"), "{err}");
    }

    #[test]
    fn ollama_turn_sends_images_and_the_schema() {
        let c = OllamaChat {
            format: json!({"type": "object", "required": ["say", "calls"]}),
            o: Ollama::from_env(),
            think: false,
            max_tokens: None,
            throttle: Mutex::new(None),
            installed: None,
        };
        let b = c.body(
            "sys",
            &[
                Msg {
                    role: Role::User,
                    text: "hi".into(),
                    images: vec![vec![1, 2]],
                },
                Msg {
                    role: Role::Model,
                    text: "{}".into(),
                    images: vec![],
                },
            ],
        );
        assert_eq!(b["messages"][0]["role"], "system");
        assert_eq!(b["messages"][1]["images"][0], "AQI=");
        assert_eq!(b["messages"][2]["role"], "assistant");
        assert_eq!(b["format"]["required"], json!(["say", "calls"]));
        assert_eq!(
            b["think"], false,
            "no thinking trace before a short JSON step"
        );
        assert!(
            b["options"]["num_predict"].as_u64().is_some_and(|n| n > 0),
            "a looping model can't hold the model lock for long"
        );
        let mut capped = OllamaChat {
            o: Ollama::from_env(),
            format: json!({}),
            think: false,
            max_tokens: None,
            throttle: Mutex::new(None),
            installed: None,
        };
        capped.cap_output(1500);
        assert_eq!(
            capped.body("sys", &[])["options"]["num_predict"],
            1500,
            "a caller that knows its reply's length caps it lower"
        );
        assert!(
            Ollama::from_env().load_body()["options"]
                .get("num_predict")
                .is_none(),
            "the cap is per request, not part of the model load"
        );
        if std::env::var_os("ARGUS_OLLAMA_CTX").is_none() {
            assert_eq!(
                Ollama::for_chat().options()["num_ctx"],
                crate::providers::CHAT_CTX,
                "one-Photo asks reserve a small context, not the Contact sheet's 64k"
            );
            assert_eq!(
                Ollama::from_env().options()["num_ctx"],
                crate::providers::SHEET_CTX
            );
        }
    }
}
