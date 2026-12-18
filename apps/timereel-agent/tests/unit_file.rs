//! Checks `packaging/timereel-agent.service` (the same rules as
//! `packaging/check-deb.sh`, without needing a built package).
#![allow(clippy::unwrap_used)]

const UNIT: &str = include_str!("../../../packaging/timereel-agent.service");

/// All values of `key` in `section`, each split on whitespace.
fn values(section: &str, key: &str) -> Vec<String> {
    let mut current = "";
    let mut out = Vec::new();
    for line in UNIT.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = name;
        } else if current == section {
            if let Some(v) = line.strip_prefix(key).and_then(|l| l.strip_prefix('=')) {
                out.extend(v.split_whitespace().map(str::to_string));
            }
        }
    }
    out
}

fn number(section: &str, key: &str) -> u64 {
    values(section, key)
        .first()
        .and_then(|v| v.trim_end_matches('s').parse().ok())
        .unwrap_or_else(|| panic!("{key} is missing or not a number"))
}

#[test]
fn the_unit_is_wanted_by_default_target() {
    // i3 and other plain window managers never start graphical-session.target.
    let wanted = values("Install", "WantedBy");
    assert!(wanted.iter().any(|w| w == "default.target"), "{wanted:?}");
}

#[test]
fn graphical_session_target_cannot_stop_the_unit() {
    // PartOf= would stop the agent with the target, and a clean stop is not
    // restarted by Restart=on-failure.
    assert!(values("Unit", "PartOf").is_empty());
}

#[test]
fn retries_continue_for_at_least_two_minutes_after_login() {
    assert_eq!(values("Service", "Restart"), ["on-failure"]);
    let restart_sec = number("Service", "RestartSec");
    let burst = number("Unit", "StartLimitBurst");
    let interval = number("Unit", "StartLimitIntervalSec");
    assert!(restart_sec > 0 && burst > 0);
    assert!(
        burst * restart_sec >= 120,
        "{burst} starts, {restart_sec}s apart"
    );
    assert!(
        interval > burst * restart_sec,
        "the limit would hit too early"
    );
}
