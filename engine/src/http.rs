//! The engine's one way to build a ureq agent and read its answers.
//!
//! ureq 3 turns a 4xx or 5xx into a bare status code and drops the body, which is where
//! Google, Claude and Ollama say what went wrong. Every agent here hands those answers
//! back instead, and [`Answer::answer`] turns them into [`Failed::Status`] with the body
//! read, so callers can still match on the code and show the server's words.

use std::fmt;

pub type Agent = ureq::Agent;
pub type Response = ureq::http::Response<ureq::Body>;
pub type Config = ureq::config::ConfigBuilder<ureq::typestate::AgentScope>;

/// An agent that returns 4xx and 5xx answers as responses; `configure` sets its timeouts.
pub fn agent(configure: impl FnOnce(Config) -> Config) -> Agent {
    configure(Agent::config_builder().http_status_as_error(false))
        .build()
        .into()
}

/// Why a request didn't get a usable answer.
#[derive(Debug)]
pub enum Failed {
    /// The server answered 400 or above, with this body.
    Status(u16, String),
    /// No answer: connect, TLS, timeout or a broken connection.
    Transport(ureq::Error),
}

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failed::Status(code, body) => write!(f, "{code} {}", body.trim()),
            Failed::Transport(e) => write!(f, "{e}"),
        }
    }
}

pub trait Answer {
    /// The response when it is below 400, else [`Failed`].
    fn answer(self) -> Result<Response, Failed>;
}

impl Answer for Result<Response, ureq::Error> {
    fn answer(self) -> Result<Response, Failed> {
        let r = self.map_err(Failed::Transport)?;
        let code = r.status().as_u16();
        if code < 400 {
            return Ok(r);
        }
        let body = r.into_body().read_to_string().unwrap_or_default();
        Err(Failed::Status(code, body))
    }
}

/// Reading a response's body and headers.
pub trait Read {
    fn json<T: serde::de::DeserializeOwned>(self) -> Result<T, ureq::Error>;
    fn text(self) -> Result<String, ureq::Error>;
    fn header_str(&self, name: &str) -> Option<&str>;
}

impl Read for Response {
    fn json<T: serde::de::DeserializeOwned>(self) -> Result<T, ureq::Error> {
        self.into_body().read_json()
    }

    fn text(self) -> Result<String, ureq::Error> {
        self.into_body().read_to_string()
    }

    fn header_str(&self, name: &str) -> Option<&str> {
        self.headers().get(name).and_then(|v| v.to_str().ok())
    }
}
