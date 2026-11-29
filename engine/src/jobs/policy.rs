//! When the queue may run what: its settings, the idle and overnight boosts, battery
//! and heat holds, and the [`gate`] the Worker and `argus work` both go by.

use super::*;

/// The queue's own settings, kept in the Library.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QueueConfig {
    pub compute: Compute,
    /// Stop taking new jobs (the one running finishes).
    pub paused: bool,
    /// Go to Full while the Mac has been idle this many minutes (0 = never).
    pub idle_boost_min: u32,
    /// Go to Full overnight, between [`OVERNIGHT`] local hours.
    pub overnight: bool,
    /// The Photo open in Loupe or Edit jumps the queue (`focus_photo`).
    pub focus_first: bool,
    /// Suggestions per Photo when a job doesn't say.
    pub takes: u8,
    /// Run background work on battery too. Off: on battery only the open Photo's work runs
    /// (Greg, 2026-10-18).
    pub run_on_battery: bool,
    /// "Run anyway" from the Background work panel: run on battery until the next time the
    /// Mac is plugged in.
    pub battery_override: bool,
    /// Background model work (Suggestions, culls) waits until the Mac is idle and plugged
    /// in, or overnight (Greg, 2026-10-19, after an overnight cull fought the CLI). The
    /// open Photo's work still runs.
    pub idle_only: bool,
    /// "Run now" from the Background work panel: run model work while the person works,
    /// until the queue is empty.
    pub go_ahead: bool,
    /// The Shoot match reads the Shoot's hand edits as a Gaussian process and leans on the
    /// Edit head for frames unlike them (lab notebook E10). Off: the first shipped rule
    /// (Greg, 2026-10-24: "turn it on, with an off switch").
    pub shoot_match_smart: bool,
    /// The Shoot being prepared ([`crate::prepare`]): its jobs go first and skip the idle
    /// and overnight holds.
    pub preparing: bool,
    /// "Cull now": Prepare carries on at the queue's own level instead of Full.
    pub prepare_gentle: bool,
}

impl Default for QueueConfig {
    fn default() -> Self {
        Self {
            compute: Compute::from_env(),
            paused: false,
            idle_boost_min: 3,
            overnight: true,
            focus_first: true,
            takes: 3,
            run_on_battery: false,
            battery_override: false,
            idle_only: true,
            go_ahead: false,
            shoot_match_smart: true,
            preparing: false,
            prepare_gentle: false,
        }
    }
}

/// The overnight window, in local hours: from 1:00 up to 7:00.
pub const OVERNIGHT: (u32, u32) = (1, 7);

pub(super) const CONFIG_KEY: &str = "queue";

pub fn config(lib: &Library) -> Result<QueueConfig> {
    Ok(lib
        .setting(CONFIG_KEY)?
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default())
}

pub fn set_config(lib: &Library, c: &QueueConfig) -> Result<()> {
    lib.set_setting(
        CONFIG_KEY,
        &serde_json::to_value(c).expect("config serializes"),
    )
}

/// Seconds the person hasn't touched the keyboard or mouse (macOS), or None.
pub fn idle_seconds() -> Option<f64> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let out = std::process::Command::new("ioreg")
        .args(["-c", "IOHIDSystem", "-d", "4"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().find(|l| l.contains("\"HIDIdleTime\""))?;
    let ns: f64 = line.rsplit('=').next()?.trim().parse().ok()?;
    Some(ns / 1e9)
}

/// The local hour of day, 0-23.
pub(super) fn local_hour() -> u32 {
    let now = unsafe { libc::time(std::ptr::null_mut()) };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&now, &mut tm) };
    tm.tm_hour as u32
}

/// Why the queue runs at Full beyond its own level right now: "idle" or "overnight".
/// Never on battery.
pub fn boost(c: &QueueConfig) -> Option<&'static str> {
    if power::on_battery() {
        return None;
    }
    boost_at(c, idle_seconds(), local_hour())
}

/// The kinds that run a big model (the local LLM, or AI Denoise's minutes per Photo), which
/// wait for an idle Mac ([`QueueConfig::idle_only`]). The open Photo's always run.
pub const MODEL_KINDS: &[&str] = &[
    "suggest",
    "suggest_shoot",
    "match_hero",
    "cull_shoot",
    "rank_presets",
    "tag_photos",
    "denoise",
    "denoise_full",
];

/// Which of a process's two workers takes a job. Denoise is long and needs only the RAW, so
/// it has a lane of its own: previews, the Analyzers and Suggestions for a new Shoot never
/// sit behind a minute of Denoise, and Denoise never sits behind a Shoot's Suggestions
/// (2026-11-27: previews waited 2 min 12 s behind two Denoise jobs). Everything else keeps
/// its order in the main lane, one job at a time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Lane {
    /// One worker takes every kind (`argus work`, tests).
    #[default]
    All,
    /// Every kind but [`SIDE_KINDS`].
    Main,
    /// Only [`SIDE_KINDS`].
    Side,
}

/// The kinds the side lane runs beside the main lane's job.
pub const SIDE_KINDS: &[&str] = &["denoise", "denoise_full"];

impl Lane {
    /// The lane as a claim filter ([`crate::library::Claim::lane`]).
    pub fn kinds(self) -> Option<(&'static [&'static str], bool)> {
        match self {
            Lane::All => None,
            Lane::Main => Some((SIDE_KINDS, false)),
            Lane::Side => Some((SIDE_KINDS, true)),
        }
    }
}

/// Long model jobs: a whole-Shoot cull, a Shoot's Suggestions fanning out, or its tagging.
pub(super) const LONG_KINDS: &[&str] = &["suggest_shoot", "cull_shoot", "tag_photos"];

/// The most per-Photo model jobs (a few minutes each on a local model) the idle boost runs
/// back to back; a bigger backlog is a long run and waits for overnight, like a cull.
pub const IDLE_BATCH: usize = 3;

/// The job kinds the queue passes over now (the open Photo's always run). With idle_only,
/// model work waits for the person to step away, and long runs (a cull, a Shoot's
/// Suggestions, more than [`IDLE_BATCH`] Photos' worth) wait for overnight or Run now: a
/// few idle minutes are no promise of hours (Greg, 2026-10-19: heavy runs overnight or on
/// his go). `backlog` is how many per-Photo model jobs are queued.
///
/// `denoise_waits` ([`denoise_waits`]): the Mac is busy with other work, so Denoise made
/// ahead waits too, idle or overnight, until the person says Run it all.
pub fn held_kinds(
    c: &QueueConfig,
    boost: Option<&str>,
    backlog: usize,
    denoise_waits: bool,
) -> &'static [&'static str] {
    if c.go_ahead {
        return &[];
    }
    let model: &[&str] = if !c.idle_only || boost == Some("overnight") {
        &[]
    } else if boost == Some("idle") && backlog <= IDLE_BATCH {
        LONG_KINDS
    } else {
        return MODEL_KINDS;
    };
    match (denoise_waits, model.is_empty()) {
        (false, true) => &[],
        (false, false) => LONG_KINDS,
        (true, true) => SIDE_KINDS,
        (true, false) => LONG_AND_SIDE_KINDS,
    }
}

/// [`LONG_KINDS`] and [`SIDE_KINDS`]: what an idle but busy Mac holds.
pub(super) const LONG_AND_SIDE_KINDS: &[&str] = &[
    "suggest_shoot",
    "cull_shoot",
    "tag_photos",
    "denoise",
    "denoise_full",
];

/// Whether Denoise made ahead (a Pick's or a likely keeper's base, nobody waiting for it)
/// should wait now: the Mac is busy with other work ([`power::busy`]), or Core ML has a
/// batch out past its limit ([`crate::denoise::coreml_out`]). On 2026-11-28 idle precompute
/// ran into a Mac at load 60: a batch took over 120 s and the app went on at 1000% CPU.
/// The open Photo's Denoise never waits for this.
pub fn denoise_waits() -> bool {
    power::busy() || crate::denoise::coreml_out()
}

/// Whether the Queue should say Denoise made ahead waits for a calmer Mac: some is queued
/// (`ahead`), [`denoise_waits`] (`waits`), and nothing else holds it already.
pub fn denoise_waiting(
    c: &QueueConfig,
    boost: Option<&str>,
    backlog: usize,
    ahead: bool,
    waits: bool,
) -> bool {
    ahead
        && !held_kinds(c, boost, backlog, false).contains(&"denoise")
        && held_kinds(c, boost, backlog, waits).contains(&"denoise")
}

/// Per-Photo model jobs queued below the open Photo's priority.
pub fn model_backlog(lib: &Library) -> Result<usize> {
    let mut n = 0;
    for kind in ["suggest", "match_hero"] {
        n += lib
            .jobs(Some(crate::library::JobStatus::Queued), Some(kind), 10_000)?
            .iter()
            .filter(|j| j.priority < PRIORITY_FOCUS)
            .count();
    }
    Ok(n)
}

/// The kinds that ask the local language model, with the models each prefers
/// ([`crate::providers::pick_model`]). Suggestions and Preset ranking use no model unless a
/// cloud Provider is chosen (ADR 0019), so only Keywords wait for one.
pub const LOCAL_MODEL_KINDS: &[(&str, &[&str])] = &[("tag_photos", &[])];

/// The queued kinds that can't run because the local model isn't there, and what is missing
/// (Ollama not running, or the model not pulled). The Queue passes them over and says so,
/// rather than failing each job in turn; they run once the model is back.
pub fn model_blocked(
    tools: &Tools,
    lib: &Library,
) -> (Vec<&'static str>, Option<crate::providers::ModelNeed>) {
    let mut kinds = Vec::new();
    let mut need = None;
    for (kind, preferred) in LOCAL_MODEL_KINDS {
        let queued = lib
            .jobs(Some(JobStatus::Queued), Some(kind), 1)
            .is_ok_and(|j| !j.is_empty());
        if !queued {
            continue;
        }
        if let Some(n) = tools.model_need(preferred) {
            kinds.push(*kind);
            need.get_or_insert(n);
        }
    }
    (kinds, need)
}

/// Background work waits for the charger: on battery, unless the person said otherwise,
/// only the open Photo's jobs run.
pub fn held_on_battery(c: &QueueConfig, on_battery: bool) -> bool {
    on_battery && !c.run_on_battery && !c.battery_override
}

pub(super) fn boost_at(c: &QueueConfig, idle_s: Option<f64>, hour: u32) -> Option<&'static str> {
    if c.overnight && (OVERNIGHT.0..OVERNIGHT.1).contains(&hour) {
        return Some("overnight");
    }
    match idle_s {
        Some(s) if c.idle_boost_min > 0 && s >= c.idle_boost_min as f64 * 60.0 => Some("idle"),
        _ => None,
    }
}

/// The Compute level to run the next job at: the queue's, or Full while the Mac is idle
/// or overnight.
pub fn effective_compute(c: &QueueConfig) -> Compute {
    match boost(c) {
        Some(_) => Compute::Full,
        None => c.compute,
    }
}

/// Rest between jobs, by Compute level: a Gentle queue leaves gaps for the person.
pub(super) fn rest(c: Compute) -> Duration {
    match c {
        Compute::Gentle => Duration::from_secs(5),
        Compute::Balanced => Duration::from_secs(2),
        Compute::Full => Duration::ZERO,
    }
}

/// Whether the queue may start a job now and, if so, how it picks one. The app's worker and
/// `argus work` both go by it, so a shell run keeps the app's holds (battery, heat, idle and
/// overnight waits, pause).
pub enum Gate {
    /// Start nothing: why.
    Wait(&'static str),
    Run {
        compute: Compute,
        /// On battery or with the Mac running hot, only the open Photo's work.
        min_priority: i64,
        /// Kinds passed over now ([`held_kinds`]).
        held: &'static [&'static str],
        /// The Shoots being prepared: their jobs first, free of `held`.
        first: Vec<ShootId>,
    },
}

pub fn gate(lib: &Library, cfg: &QueueConfig) -> Gate {
    if cfg.paused {
        return Gate::Wait("the queue is paused");
    }
    // An Agent request or a cull (here or in another Argus process, such as `argus cull`)
    // has the model; start nothing new until it's done.
    if crate::compute::interactive() || crate::compute::foreground() {
        return Gate::Wait("the model is busy");
    }
    if crate::compute::exporting(lib.root()) {
        return Gate::Wait("an export is running");
    }
    let min_priority = if held_on_battery(cfg, power::on_battery()) || power::thermal_serious() {
        PRIORITY_FOCUS
    } else {
        i64::MIN
    };
    let why_full = boost(cfg);
    let backlog = model_backlog(lib).unwrap_or(usize::MAX);
    // Run it all, and Prepare unless the person said Cull now, go at Full: the person has
    // stepped away and asked for the hard work now (Greg, 2026-11-02).
    let asked = cfg.go_ahead || (cfg.preparing && !cfg.prepare_gentle);
    Gate::Run {
        compute: if asked {
            Compute::Full
        } else {
            why_full.map_or(cfg.compute, |_| Compute::Full)
        },
        min_priority,
        held: held_kinds(cfg, why_full, backlog, denoise_waits()),
        first: if cfg.preparing {
            crate::prepare::shoots(lib).unwrap_or_default()
        } else {
            Vec::new()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_model_runs_wait_for_overnight_even_when_idle() {
        let c = QueueConfig::default();
        assert_eq!(
            held_kinds(&c, None, 0, false),
            MODEL_KINDS,
            "nothing while the person works"
        );
        assert_eq!(
            held_kinds(&c, Some("idle"), IDLE_BATCH, false),
            LONG_KINDS,
            "a few Photos at idle"
        );
        assert_eq!(
            held_kinds(&c, Some("idle"), 95, false),
            MODEL_KINDS,
            "a big batch waits"
        );
        assert!(held_kinds(&c, Some("overnight"), 95, false).is_empty());
        assert!(held_kinds(
            &QueueConfig {
                go_ahead: true,
                ..c
            },
            None,
            95,
            false
        )
        .is_empty());
        assert!(held_kinds(
            &QueueConfig {
                idle_only: false,
                ..c
            },
            None,
            95,
            false
        )
        .is_empty());
    }

    #[test]
    fn a_busy_mac_holds_denoise_made_ahead() {
        let c = QueueConfig::default();
        assert_eq!(held_kinds(&c, None, 0, true), MODEL_KINDS);
        assert_eq!(
            held_kinds(&c, Some("idle"), 0, true),
            LONG_AND_SIDE_KINDS,
            "idle, but the Mac is busy with something else"
        );
        assert_eq!(held_kinds(&c, Some("overnight"), 95, true), SIDE_KINDS);
        let always = QueueConfig {
            idle_only: false,
            ..c
        };
        assert_eq!(held_kinds(&always, None, 0, true), SIDE_KINDS);
        let asked = QueueConfig {
            go_ahead: true,
            ..c
        };
        assert!(held_kinds(&asked, None, 0, true).is_empty(), "Run it all");
        for k in LONG_KINDS.iter().chain(SIDE_KINDS) {
            assert!(LONG_AND_SIDE_KINDS.contains(k));
        }
        // The Queue says so only when being busy is what holds it.
        assert!(denoise_waiting(&c, Some("idle"), 0, true, true));
        assert!(
            !denoise_waiting(&c, Some("idle"), 0, false, true),
            "none queued"
        );
        assert!(
            !denoise_waiting(&c, Some("idle"), 0, true, false),
            "a calm Mac"
        );
        assert!(
            !denoise_waiting(&c, None, 0, true, true),
            "waits for idle anyway"
        );
        assert!(!denoise_waiting(&asked, None, 0, true, true), "Run it all");
    }

    #[test]
    fn full_overnight_and_when_idle() {
        let c = QueueConfig {
            compute: Compute::Gentle,
            ..QueueConfig::default()
        };
        assert_eq!(boost_at(&c, None, 3), Some("overnight"));
        assert_eq!(boost_at(&c, None, 7), None);
        assert_eq!(boost_at(&c, Some(600.0), 14), Some("idle"));
        assert_eq!(boost_at(&c, Some(30.0), 14), None);
        let off = QueueConfig {
            overnight: false,
            idle_boost_min: 0,
            ..c
        };
        assert_eq!(boost_at(&off, Some(1e6), 3), None);
    }

    #[test]
    fn an_old_config_reads_with_the_new_defaults() {
        let c: QueueConfig = serde_json::from_value(
            json!({ "compute": "full", "paused": true, "idle_boost_min": 5 }),
        )
        .unwrap();
        assert!(c.overnight && c.focus_first && c.paused);
        assert!(!c.run_on_battery && !c.battery_override);
    }

    #[test]
    fn battery_holds_background_work_unless_told() {
        let c = QueueConfig::default();
        assert!(held_on_battery(&c, true));
        assert!(!held_on_battery(&c, false));
        let anyway = QueueConfig {
            battery_override: true,
            ..c
        };
        assert!(!held_on_battery(&anyway, true));
        let always = QueueConfig {
            run_on_battery: true,
            ..c
        };
        assert!(!held_on_battery(&always, true));
        assert_eq!(c.takes, 3);
    }
}
