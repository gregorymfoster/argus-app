//! One Shoot's local work. Use the Queue's claim, policy and settlement without
//! ticking a general worker (which also schedules backups, deliveries and recovery).
use super::*;
use std::collections::{BTreeMap, HashSet};
use std::time::Instant;

#[derive(Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Action {
    #[default]
    Status,
    Wait,
    Next,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    shoot_id: ShootId,
    job_ids: Option<Vec<JobId>>,
    #[serde(default)]
    action: Action,
    wait_ms: Option<u64>,
    max_jobs: Option<usize>,
    #[serde(default)]
    now: bool,
}

/// Treat the job's real target as authoritative. A caller-supplied shoot_id
/// alone cannot qualify a cross-Shoot list, an implicit latest Shoot or a send.
fn local(job: &Job, shoot: ShootId, members: &HashSet<PhotoId>) -> bool {
    let a = &job.args;
    let owns = |v: &Value| v.as_i64().is_some_and(|id| members.contains(&id));
    let whole = a["shoot_id"] == shoot;
    let one = owns(&a["photo_id"]);
    let list = a["photo_ids"]
        .as_array()
        .is_some_and(|v| !v.is_empty() && v.iter().all(owns));
    if (!a["shoot_id"].is_null() && !whole)
        || (!a["photo_id"].is_null() && !one)
        || (!a["photo_ids"].is_null() && !list)
        || (!a["reference_id"].is_null() && !owns(&a["reference_id"]))
    {
        return false;
    }
    let provider = a["provider"].as_str();
    match Kind::parse(&job.kind) {
        Some(Kind::RenderPreviews | Kind::PreEditShoot | Kind::CheckShoot) => whole,
        Some(Kind::Analyze) => whole || list,
        Some(Kind::Denoise | Kind::DenoiseFull) => one,
        Some(Kind::Suggest) => one && suggest::provider(provider) == "rules",
        Some(Kind::SuggestShoot) => (whole || list) && suggest::provider(provider) == "rules",
        Some(Kind::RankPresets) => whole && provider.is_none_or(|p| p == "rules"),
        Some(Kind::CullShoot) => {
            whole
                && (provider == Some("rules")
                    || a["check"] == "rules"
                    || (provider.is_none()
                        && a["check"].is_null()
                        && crate::cull::check(None) == crate::cull::Check::Rules))
        }
        _ => false,
    }
}

fn brief(job: &Job) -> Value {
    let mut out = json!({"id":job.id,"kind":job.kind,"status":job.status});
    if let Some(id) = job.args["photo_id"].as_i64() {
        out["photo_id"] = json!(id);
    }
    if job.total > 0 {
        out["done"] = json!(job.done);
        out["total"] = json!(job.total);
    }
    if let Some(error) = &job.error {
        out["error"] = json!(error.chars().take(200).collect::<String>());
    }
    if let Some(reason) = job.result.as_ref().and_then(|v| v.get("skipped")) {
        out["skipped"] = reason.clone();
    }
    if let Some(why) = &job.interrupted {
        out["interrupted"] = json!(why);
    }
    out
}

impl Request {
    fn jobs(&self, lib: &Library, claiming: bool) -> Result<Vec<Job>> {
        let photos = lib.photo_ids_in(Some(self.shoot_id))?;
        if photos.is_empty() && !lib.shoots()?.iter().any(|s| s.id == self.shoot_id) {
            return Err(Error(format!("No Shoot with ID {}", self.shoot_id)));
        }
        let members = photos.into_iter().collect();
        let mut jobs = lib.shoot_candidates(self.shoot_id, self.job_ids.as_deref(), claiming)?;
        jobs.retain(|j| local(j, self.shoot_id, &members));
        if let Some(ids) = &self.job_ids {
            if ids.is_empty() || ids.len() != jobs.len() {
                return Err(Error("Select distinct local job IDs belonging only to this Shoot. Cloud providers, transfers, maintenance and deliveries are excluded.".into()));
            }
        }
        Ok(jobs)
    }

    fn gate(&self, lib: &Library) -> Result<Gate> {
        let mut cfg = config(lib)?;
        // Transient. Never write the settings or use the global Run it all override.
        if self.now {
            cfg.idle_only = false;
        }
        Ok(gate(lib, &cfg))
    }

    fn claim(&self, lib: &mut Library) -> Result<Option<(Job, Compute)>> {
        let gate = self.gate(lib)?;
        lib.atomic(|lib| {
            let jobs = self.jobs(lib, true)?;
            let active: HashSet<_> = jobs
                .iter()
                .filter(|j| j.status == JobStatus::Running)
                .map(|j| j.id)
                .collect();
            lib.requeue_stale_in(|id| active.contains(&id))?;
            let Gate::Run { compute, .. } = gate else {
                return Ok(None);
            };
            if config(lib)?.paused {
                return Ok(None);
            }
            let eligible = jobs
                .iter()
                .filter(|j| matches!(j.status, JobStatus::Queued | JobStatus::Running))
                .map(|j| j.id)
                .collect::<Vec<_>>();
            next(lib, &gate, &eligible)?
                .map(|job| lib.start_job(job).map(|j| (j, compute)))
                .transpose()
        })
    }

    fn status(&self, lib: &Library) -> Result<Value> {
        let gate = self.gate(lib)?;
        lib.snapshot(|lib| {
            let jobs = self.jobs(lib, false)?;
            let stale = lib.stale_claims(|id| jobs.iter().any(|j| j.id == id))?;
            let mut queued = Vec::new();
            let mut running = Vec::new();
            let mut errors = Vec::new();
            let mut done = 0;
            let mut cancelled = 0;
            let mut kinds = BTreeMap::new();
            for job in &jobs {
                match job.status {
                    JobStatus::Done => done += 1,
                    JobStatus::Cancelled => cancelled += 1,
                    JobStatus::Failed => errors.push(brief(job)),
                    JobStatus::Running if stale.iter().any(|(id, _)| *id == job.id) => {}
                    JobStatus::Running => running.push(brief(job)),
                    JobStatus::Queued => {
                        queued.push(job.id);
                        *kinds.entry(&job.kind).or_insert(0usize) += 1;
                    }
                }
            }
            let next = next(lib, &gate, &queued)?;
            let hold = if next.is_some() || queued.is_empty() {
                None
            } else {
                Some(match gate {
                    Gate::Wait(reason) => reason,
                    Gate::Run { min_priority: PRIORITY_FOCUS, .. } => {
                        if power::thermal_serious() { "Mac is hot" } else { "waiting for power" }
                    }
                    _ if denoise_waits() && kinds.keys().any(|k| SIDE_KINDS.contains(&k.as_str())) => {
                        "Denoise is waiting for the Mac to be less busy"
                    }
                    _ => "waiting for idle or overnight",
                })
            };
            let state = if !stale.is_empty() {
                "recoverable"
            } else if next.is_some() {
                "ready"
            } else if !running.is_empty() {
                "running"
            } else if hold.is_some() {
                "held"
            } else if !errors.is_empty() {
                "failed"
            } else if done == 0 && cancelled > 0 {
                "cancelled"
            } else if done == 0 {
                "empty"
            } else {
                "complete"
            };
            let failed = errors.len();
            errors.truncate(5);
            Ok(json!({
                "shoot_id":self.shoot_id, "state":state, "worker_present":worker_present(lib.root()),
                "queued":queued.len(), "queued_by_kind":kinds, "running":running,
                "recoverable":stale.len(), "done":done, "cancelled":cancelled,
                "failed":failed, "failures":errors, "hold":hold, "next":next.as_ref().map(brief)
            }))
        })
    }
}

fn next(lib: &Library, gate: &Gate, ids: &[JobId]) -> Result<Option<Job>> {
    let Gate::Run {
        min_priority,
        held,
        first,
        ..
    } = gate
    else {
        return Ok(None);
    };
    if ids.is_empty() {
        return Ok(None);
    }
    lib.next_matching(
        &crate::library::Claim {
            min_priority: *min_priority,
            held,
            held_below: PRIORITY_FOCUS_NEXT,
            first: (!first.is_empty()).then_some((first, crate::prepare::LATER)),
            blocked: &[],
            lane: None,
        },
        Some(ids),
    )
}

pub(crate) fn work(tools: &Tools, request: Request) -> Result<Value> {
    let ms = request.wait_ms.unwrap_or(2000);
    let limit = request.max_jobs.unwrap_or(1);
    if !(1..=10000).contains(&ms) || (request.wait_ms.is_some() && request.action != Action::Wait) {
        return Err(Error("Use wait_ms from 1 to 10000 with action wait".into()));
    }
    if !(1..=16).contains(&limit)
        || ((request.max_jobs.is_some() || request.now) && request.action != Action::Next)
    {
        return Err(Error(
            "Use max_jobs from 1 to 16 and now only with action next".into(),
        ));
    }
    let mut ran = Vec::new();
    if request.action == Action::Next {
        for _ in 0..limit {
            let Some((job, compute)) = request.claim(&mut Library::open(tools.library())?)? else {
                break;
            };
            let job = run::run_claimed(tools, job, compute)?;
            ran.push(brief(&job));
            if job.status != JobStatus::Done {
                break;
            }
        }
    }
    let lib = Library::open(tools.library())?;
    let mut out = request.status(&lib)?;
    if request.action == Action::Wait && (out["queued"] != 0 || out["state"] == "running") {
        let end = Instant::now() + Duration::from_millis(ms);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                out["timed_out"] = json!(true);
                break;
            }
            std::thread::park_timeout(left.min(Duration::from_millis(200)));
            let latest = request.status(&lib)?;
            if latest != out {
                out = latest;
                out["timed_out"] = json!(false);
                break;
            }
        }
    }
    if request.action == Action::Wait && out["timed_out"].is_null() {
        out["timed_out"] = json!(false);
    }
    out["ran"] = json!(ran);
    Ok(out)
}
