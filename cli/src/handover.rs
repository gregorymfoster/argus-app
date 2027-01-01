//! An AI app keeps the helper it started for as long as it's open, which is days, while Argus
//! updates underneath. So once another version has taken this program's place, the helper
//! starts that one and passes every call on to it: the AI gets the new tools and the new guide
//! without the person restarting their app. Not while the Argus from before the update is
//! still open, when the new one would have to upgrade the Library under it.

use rmcp::model::{ClientCapabilities, ClientConfig, Implementation};
use rmcp::service::{Peer, RunningService};
use rmcp::transport::{ConfigureCommandExt, TokioChildProcess};
use rmcp::{RoleClient, ServiceExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How long the new version gets to start. macOS checks a program it hasn't run before.
const START: Duration = Duration::from_secs(30);

/// Set for a helper that is to take over from one that still works.
pub const TAKES_OVER: &str = "ARGUS_TAKES_OVER";

pub struct Handover {
    /// The program file this helper runs from, and when it was written.
    file: PathBuf,
    written: Option<SystemTime>,
    /// The helper that took over. It goes when this one does.
    next: tokio::sync::Mutex<Option<RunningService<RoleClient, ClientConfig>>>,
}

/// Who answers a call.
pub enum Who {
    /// This helper.
    Us,
    /// The new version, `first` when it was only started for this call.
    Next { peer: Peer<RoleClient>, first: bool },
}

impl Handover {
    pub fn watch() -> Self {
        let file = std::env::current_exe().unwrap_or_default();
        Handover {
            written: written(&file),
            file,
            next: Default::default(),
        }
    }

    /// Who answers a call by `client`. When the new version doesn't start, this one goes on
    /// and the next call tries again.
    pub async fn who(&self, client: Option<Implementation>) -> Who {
        let mut next = self.next.lock().await;
        if let Some(n) = next.as_ref().filter(|n| !n.is_transport_closed()) {
            let peer = n.peer().clone();
            return Who::Next { peer, first: false };
        }
        // Missing for a moment while the app is replaced: not yet.
        if !written(&self.file).is_some_and(|now| Some(now) != self.written) {
            return Who::Us;
        }
        match self.start(client).await {
            Ok(n) => {
                let peer = next.insert(n).peer().clone();
                Who::Next { peer, first: true }
            }
            Err(e) => {
                eprintln!("argus mcp: Argus was updated, but the new helper didn't start: {e}");
                Who::Us
            }
        }
    }

    /// Started the way the AI app started this one, under that app's name.
    async fn start(
        &self,
        client: Option<Implementation>,
    ) -> Result<RunningService<RoleClient, ClientConfig>, Box<dyn std::error::Error + Send + Sync>>
    {
        let program = tokio::process::Command::new(&self.file).configure(|c| {
            c.args(std::env::args_os().skip(1)).env(TAKES_OVER, "1");
        });
        let name = client.unwrap_or_else(|| Implementation::new("", ""));
        let app = ClientConfig::new(ClientCapabilities::default(), name);
        let started = app.serve(TokioChildProcess::new(program)?);
        Ok(tokio::time::timeout(START, started).await??)
    }
}

fn written(file: &Path) -> Option<SystemTime> {
    file.metadata().and_then(|m| m.modified()).ok()
}
