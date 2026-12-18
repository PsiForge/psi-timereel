//! Runs the real `timereel-agent` binary as a child process: what it does
//! when there is no display (it must exit non-zero so that systemd's
//! `Restart=on-failure` starts it again) and that SIGTERM ends it with code 0
//! (so a logout or `systemctl --user stop` is not treated as a failure).
#![allow(clippy::unwrap_used)]

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// A private session bus, killed when dropped.
struct Bus {
    child: Child,
    address: String,
}

impl Bus {
    fn start() -> Bus {
        let mut child = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon is installed (package dbus)");
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        Bus {
            child,
            address: line.trim().to_string(),
        }
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts the agent with an empty environment (no `DISPLAY`,
/// `WAYLAND_DISPLAY` or `XDG_SESSION_TYPE` unless `extra` sets them) and its
/// own data folders.
fn spawn_agent(dir: &std::path::Path, bus: &Bus, extra: &[(&str, &str)]) -> Child {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_timereel-agent"));
    cmd.env_clear()
        .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
        .env("HOME", dir)
        .env("TIMEREEL_CONFIG_DIR", dir.join("config"))
        .env("TIMEREEL_DATA_DIR", dir.join("data"))
        .env("TIMEREEL_STATE_DIR", dir.join("state"))
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    for (k, v) in extra {
        cmd.env(k, v);
    }
    cmd.spawn().unwrap()
}

fn wait_exit(child: &mut Child, within: Duration) -> Option<ExitStatus> {
    let start = Instant::now();
    while start.elapsed() < within {
        if let Some(status) = child.try_wait().unwrap() {
            return Some(status);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

#[test]
fn no_display_logs_nodisplay_and_exits_non_zero() {
    let dir = tempfile::tempdir().unwrap();
    let bus = Bus::start();
    let mut agent = spawn_agent(dir.path(), &bus, &[]);
    let Some(status) = wait_exit(&mut agent, Duration::from_secs(10)) else {
        let _ = agent.kill();
        let _ = agent.wait();
        panic!("the agent idles without a display instead of exiting");
    };
    let mut stderr = String::new();
    agent
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    assert!(!status.success(), "exit status was {status}");
    assert_eq!(status.code(), Some(1));
    assert!(stderr.contains("NoDisplay"), "stderr: {stderr}");
}

#[test]
fn sigterm_exits_with_code_zero() {
    let dir = tempfile::tempdir().unwrap();
    let bus = Bus::start();
    // A display that does not exist: the agent still starts (it needs the
    // variable only to know the session type) and runs until it is stopped.
    let mut agent = spawn_agent(dir.path(), &bus, &[("DISPLAY", ":99")]);
    // Wait until it is serving; it claims its bus name at start.
    let start = Instant::now();
    loop {
        let out = Command::new("dbus-send")
            .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
            .args([
                "--session",
                "--print-reply",
                "--dest=org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus.NameHasOwner",
                "string:org.timereel.Agent1",
            ])
            .output();
        if out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("boolean true")) {
            break;
        }
        assert!(
            agent.try_wait().unwrap().is_none(),
            "the agent exited early"
        );
        assert!(start.elapsed() < Duration::from_secs(10), "agent not ready");
        std::thread::sleep(Duration::from_millis(100));
    }
    // The workspace forbids unsafe code, so use kill(1) instead of kill(2).
    let sent = Command::new("kill")
        .args(["-TERM", &agent.id().to_string()])
        .status()
        .unwrap();
    assert!(sent.success());
    let status = wait_exit(&mut agent, Duration::from_secs(10));
    if status.is_none() {
        let _ = agent.kill();
        let _ = agent.wait();
    }
    assert_eq!(status.and_then(|s| s.code()), Some(0));
}
