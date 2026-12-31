//! What a full-size render may take at its peak. A 61 MP frame is 700 MB as linear colour,
//! so one more copy of it held at the wrong moment is what a smaller Mac runs out of. The
//! rendering of 0.1.43 kept two to four, and nothing noticed: every picture was right.

use crate::rawcheck::raws;
use argus_engine::{decode, develop, recipe::Recipe, DevelopOptions};
use serde_json::json;

const RECIPE: &str = "ARGUS_TEST_PEAK_RECIPE";

/// The most memory this process has held, in bytes: its peak footprint, as Activity Monitor
/// counts it.
#[cfg(target_os = "macos")]
fn peak() -> f64 {
    // SAFETY: proc_pid_rusage fills the struct its flavor names.
    unsafe {
        let mut used: libc::rusage_info_v4 = std::mem::zeroed();
        let out = std::ptr::from_mut(&mut used).cast();
        let pid = std::process::id() as libc::c_int;
        assert_eq!(libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, out), 0);
        used.ri_lifetime_max_phys_footprint as f64
    }
}

/// The most memory this process has held, in bytes. Not getrusage: Linux starts a child's
/// `ru_maxrss` at its parent's, here the whole test run's.
#[cfg(not(target_os = "macos"))]
fn peak() -> f64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let (_, kb) = status.split_once("VmHWM:").unwrap();
    1024.0
        * kb.split_whitespace()
            .next()
            .unwrap()
            .parse::<f64>()
            .unwrap()
}

/// Not a check of its own: [`full_size_renders_work_in_place`] runs it in a process of its own,
/// where nothing else moves the peak.
#[test]
#[ignore = "run by full_size_renders_work_in_place"]
fn one_render() {
    let recipe = std::env::var(RECIPE).expect("run by full_size_renders_work_in_place");
    let raw = decode(&raws()[0]).unwrap();
    let recipe = Recipe::from_value(&serde_json::from_str(&recipe).unwrap()).unwrap();
    let options = DevelopOptions {
        recipe,
        ..Default::default()
    };
    let img = develop(&raw, &options);
    let frame = (img.width * img.height * 3 * std::mem::size_of::<f32>()) as f64;
    println!("peak={:.2}", peak() / frame);
}

#[test]
fn full_size_renders_work_in_place() {
    let Some(raw) = raws().into_iter().next() else {
        eprintln!("no sample RAWs, skipping");
        return;
    };
    eprintln!("{}", raw.display());
    // In frames of linear colour, the RAW itself (0.4) included. Measured 2026-12-31: 1.8 and
    // 2.3 on Linux, 2.2 and 3.0 for the same pictures on macOS, however many threads draw.
    // One more copy adds 0.8 to 1, so each limit is about halfway there.
    let (plain, busy) = if cfg!(target_os = "macos") {
        (2.7, 3.4)
    } else {
        (2.3, 2.9)
    };
    let effects = json!({ "clarity": 20, "texture": 15, "sharpen": 40 });
    for (what, global, most) in [("plain", json!({}), plain), ("effects", effects, busy)] {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["memory::one_render", "--exact", "--ignored", "--nocapture"])
            .env(RECIPE, json!({ "global": global }).to_string())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        let peak: f64 = said
            .split_once("peak=")
            .and_then(|(_, v)| v.split_whitespace().next()?.parse().ok())
            .unwrap_or_else(|| panic!("{said}{}", String::from_utf8_lossy(&out.stderr)));
        eprintln!("{what}: {peak} frames");
        assert!(peak < most, "{what}: {peak} frames of memory, not {most}");
    }
}
