//! Helpers shared by the engine's integration tests. Each uses some of them.
#![allow(dead_code)]

use std::time::{Duration, Instant};

/// Waits up to 15 s for `done`, failing with `what` if it never holds.
pub async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Whether this Mac is locked: macOS then hides every window, so no frame
/// reaches one and a test that waits for it says so and stops. Never with
/// `KAIRO_REQUIRE_ENGINE`.
pub fn screen_locked() -> bool {
    let locked = cfg!(target_os = "macos")
        && std::env::var_os("KAIRO_REQUIRE_ENGINE").is_none()
        && std::process::Command::new("ioreg")
            .args(["-n", "Root", "-d1"])
            .output()
            .is_ok_and(|o| {
                String::from_utf8_lossy(&o.stdout).contains("\"CGSSessionScreenIsLocked\"=Yes")
            });
    if locked {
        eprintln!("skipped: the screen is locked, so no window shows a frame");
    }
    locked
}
