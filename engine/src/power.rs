//! Whether the Mac is running on battery. Background AI waits for the charger (Greg,
//! 2026-10-18): a Gentle cull still drains a laptop battery in an hour or two.
//!
//! macOS answers through `pmset -g batt` ("Now drawing from 'Battery Power'"), read at
//! most every 30 s. `ARGUS_POWER=battery|ac` fakes it for tests and the e2e loops.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How often the real power source is read: plugging in shows up within this.
const FRESH: Duration = Duration::from_secs(30);

static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

/// True on battery, false on AC or on a Mac with no battery (or not a Mac).
pub fn on_battery() -> bool {
    if let Ok(v) = std::env::var("ARGUS_POWER") {
        return v.eq_ignore_ascii_case("battery");
    }
    if !cfg!(target_os = "macos") {
        return false;
    }
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, v)) = *last {
        if at.elapsed() < FRESH {
            return v;
        }
    }
    let v = std::process::Command::new("pmset")
        .args(["-g", "batt"])
        .output()
        .map(|o| parse_pmset(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or(false);
    *last = Some((Instant::now(), v));
    v
}

static THERMAL: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

/// True while macOS says the Mac is running hot (thermal state serious or critical):
/// background work then waits, as on battery. `ARGUS_THERMAL=serious|nominal` fakes it.
pub fn thermal_serious() -> bool {
    if let Ok(v) = std::env::var("ARGUS_THERMAL") {
        return matches!(v.to_ascii_lowercase().as_str(), "serious" | "critical");
    }
    let mut last = THERMAL.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, v)) = *last {
        if at.elapsed() < FRESH {
            return v;
        }
    }
    // NSProcessInfoThermalState: 0 nominal, 1 fair, 2 serious, 3 critical.
    let v = thermal_state() >= 2;
    *last = Some((Instant::now(), v));
    v
}

/// `[[NSProcessInfo processInfo] thermalState]` through the Objective-C runtime, so the
/// engine needs no Objective-C crate. 0 when it can't tell.
#[cfg(target_os = "macos")]
fn thermal_state() -> isize {
    use std::ffi::{c_char, c_void};
    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
    }
    #[link(name = "Foundation", kind = "framework")]
    extern "C" {}
    type SendObj = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
    type SendInt = unsafe extern "C" fn(*mut c_void, *mut c_void) -> isize;
    // SAFETY: objc_msgSend is called through the exact signatures of the two methods
    // (`+processInfo` returns an object, `-thermalState` an NSInteger), as Apple requires.
    unsafe {
        let class = objc_getClass(c"NSProcessInfo".as_ptr());
        if class.is_null() {
            return 0;
        }
        let send_obj: SendObj = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        let send_int: SendInt = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        let info = send_obj(class, sel_registerName(c"processInfo".as_ptr()));
        if info.is_null() {
            return 0;
        }
        send_int(info, sel_registerName(c"thermalState".as_ptr()))
    }
}

#[cfg(not(target_os = "macos"))]
fn thermal_state() -> isize {
    0
}

fn parse_pmset(out: &str) -> bool {
    out.lines()
        .next()
        .is_some_and(|l| l.contains("'Battery Power'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pmset() {
        assert!(parse_pmset(
            "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t81%; discharging; 4:12 remaining present: true"
        ));
        assert!(!parse_pmset(
            "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t100%; charged; 0:00 remaining present: true"
        ));
        assert!(!parse_pmset("Now drawing from 'AC Power'\n"));
        assert!(!parse_pmset(""));
    }
}

/// Holds the Mac awake (no idle sleep) while set, as `caffeinate -i` does: Prepare and Run
/// it all keep going while the person is away (Greg, 2026-11-02). A closed lid still sleeps
/// a MacBook that drives no display; the Work screen says so. Dropping it lets the Mac sleep.
#[derive(Default)]
pub struct Awake {
    child: Option<std::process::Child>,
}

impl Awake {
    pub fn set(&mut self, on: bool) {
        if on == self.child.is_some() {
            return;
        }
        if on {
            if !cfg!(target_os = "macos") || std::env::var_os("ARGUS_NO_CAFFEINATE").is_some() {
                return;
            }
            // `-w` ends it with this process too, so a crash never leaves the Mac awake.
            self.child = std::process::Command::new("caffeinate")
                .args(["-i", "-w", &std::process::id().to_string()])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .ok();
        } else if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    /// Whether it holds the Mac awake now.
    pub fn on(&self) -> bool {
        self.child.is_some()
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        self.set(false);
    }
}

static HELD: std::sync::Mutex<Option<(std::collections::BTreeSet<String>, Awake)>> =
    std::sync::Mutex::new(None);

/// The pieces of work holding the Mac awake now (`run:<id>`), for tests and diagnostics.
pub fn awake_holds() -> Vec<String> {
    // lock-lint: ok, held only to copy the names.
    let held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    held.as_ref()
        .map_or_else(Vec::new, |(names, _)| names.iter().cloned().collect())
}

/// Keep the Mac from idle sleep while any of the named pieces of work runs (an Export or
/// Import run), as Lightroom does during an export. Closing the lid still sleeps it; the
/// run then resumes on wake, or on the next start if Argus quit. Ends with the process.
pub fn hold_awake(what: &str, on: bool) {
    // lock-lint: ok, held only to update the set and start or stop `caffeinate`, never across work.
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    let (names, awake) = held.get_or_insert_with(Default::default);
    if on {
        names.insert(what.to_string());
    } else {
        names.remove(what);
    }
    awake.set(!names.is_empty());
}

/// 1-minute load per core above which the Mac counts as busy with other work. Argus's own
/// CPU work tops out near one per core; 2026-11-28's stalls came at 4 and up (simulator runs
/// and benches beside the app), and an everyday 1.5 still denoised fine. **Proposed**.
pub const BUSY_PER_CORE: f64 = 2.0;

/// Whether a 1-minute load average of `load` is a busy Mac with `cores` cores.
pub fn busy_at(load: f64, cores: usize) -> bool {
    load > BUSY_PER_CORE * cores as f64
}

/// True while the Mac is busy with other work (its 1-minute load average, [`busy_at`]):
/// Denoise made ahead then waits ([`crate::jobs::denoise_waits`]). `ARGUS_BUSY=1|0` fakes it.
pub fn busy() -> bool {
    if let Ok(v) = std::env::var("ARGUS_BUSY") {
        return v == "1";
    }
    let mut load = [0f64; 1];
    // SAFETY: getloadavg writes at most the one sample asked for into `load`.
    let n = unsafe { libc::getloadavg(load.as_mut_ptr(), 1) };
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    n == 1 && busy_at(load[0], cores)
}

#[cfg(test)]
mod busy_tests {
    use super::*;

    #[test]
    fn busy_is_load_well_past_the_cores() {
        assert!(!busy_at(0.0, 16));
        assert!(
            !busy_at(25.0, 16),
            "an everyday load with Spotlight indexing"
        );
        assert!(
            busy_at(61.5, 16),
            "the load when Core ML stalled, 2026-11-28"
        );
        assert!(busy_at(9.0, 4));
    }
}
