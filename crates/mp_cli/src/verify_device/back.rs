//! Back-button lifecycle check (`--test-back`) for `mp verify-device`.

use std::path::PathBuf;
use std::time::Duration;

use super::{DeviceCheck, adb_cmd};

/// Return whether `package` is currently resumed/focused in `dumpsys` output.
pub(super) fn is_in_foreground(activities: &str, window: &str, package: &str) -> bool {
    let activity_hit = activities.lines().any(|line| {
        (line.contains("topResumedActivity=")
            || line.contains("mResumedActivity:")
            || line.contains("ResumedActivity:")
            || line.contains("ResumedActivity"))
            && line.contains(package)
    });
    if activity_hit {
        return true;
    }
    window
        .lines()
        .any(|line| line.contains("mCurrentFocus=") && line.contains(package))
}

const LIFECYCLE_MARKERS: &[&str] = &[
    "surface initialised",
    "Resumed",
    "WindowCreated",
    "first frame",
    "frame rendered",
];

#[allow(clippy::too_many_arguments)]
pub(super) fn run_back_check(
    adb: &PathBuf,
    serial: &str,
    package: &str,
    activity: &str,
    pid_before: &str,
    wait_seconds: u64,
    checks: &mut Vec<DeviceCheck>,
    gate_failed: &mut bool,
) {
    if pid_before.is_empty() {
        *gate_failed = true;
        checks.push(DeviceCheck {
            name: "back_test".into(),
            status: "fail",
            detail: "process not running before Back press".into(),
        });
        return;
    }

    let _ = adb_cmd(adb, serial, &["shell", "input", "keyevent", "4"]);
    if wait_seconds > 0 {
        std::thread::sleep(Duration::from_secs(1));
    }

    let back_pid = adb_cmd(adb, serial, &["shell", "pidof", package])
        .unwrap_or_default()
        .trim()
        .to_owned();
    let survived = back_pid == pid_before;
    if !survived {
        *gate_failed = true;
    }
    checks.push(DeviceCheck {
        name: "back_process_survived".into(),
        status: if survived { "pass" } else { "fail" },
        detail: if survived {
            format!("pid={back_pid}")
        } else {
            format!("pid changed {pid_before} -> {back_pid}")
        },
    });

    let pid_flag = format!("--pid={pid_before}");
    let back_log =
        adb_cmd(adb, serial, &["logcat", "-d", "-v", "brief", &pid_flag]).unwrap_or_default();
    let back_logged = back_log.contains("back press");
    if !back_logged {
        *gate_failed = true;
    }
    checks.push(DeviceCheck {
        name: "back_press_logged".into(),
        status: if back_logged { "pass" } else { "fail" },
        detail: if back_logged {
            "observed".into()
        } else {
            "missing 'back press' in logcat".into()
        },
    });

    let back_activities =
        adb_cmd(adb, serial, &["shell", "dumpsys", "activity", "activities"]).unwrap_or_default();
    let back_window = adb_cmd(adb, serial, &["shell", "dumpsys", "window"]).unwrap_or_default();
    let left_fg = !is_in_foreground(&back_activities, &back_window, package);
    if !left_fg {
        *gate_failed = true;
    }
    checks.push(DeviceCheck {
        name: "back_left_foreground".into(),
        status: if left_fg { "pass" } else { "fail" },
        detail: if left_fg {
            format!("{package} left foreground")
        } else {
            format!("{package} remained in foreground after Back")
        },
    });

    let target = format!("{package}/{activity}");
    let _ = adb_cmd(adb, serial, &["shell", "am", "start", "-W", "-n", &target]);
    if wait_seconds > 0 {
        std::thread::sleep(Duration::from_secs(2));
    }

    let relaunch_activities =
        adb_cmd(adb, serial, &["shell", "dumpsys", "activity", "activities"]).unwrap_or_default();
    let relaunch_window = adb_cmd(adb, serial, &["shell", "dumpsys", "window"]).unwrap_or_default();
    let returned_fg = is_in_foreground(&relaunch_activities, &relaunch_window, package);
    if !returned_fg {
        *gate_failed = true;
    }
    checks.push(DeviceCheck {
        name: "back_relaunched_foreground".into(),
        status: if returned_fg { "pass" } else { "fail" },
        detail: if returned_fg {
            format!("{package} returned to foreground")
        } else {
            format!("{package} did not return to foreground after relaunch")
        },
    });

    let relaunch_log =
        adb_cmd(adb, serial, &["logcat", "-d", "-v", "brief", &pid_flag]).unwrap_or_default();
    let marker = LIFECYCLE_MARKERS
        .iter()
        .copied()
        .find(|m| relaunch_log.contains(m));
    if marker.is_none() {
        *gate_failed = true;
    }
    checks.push(DeviceCheck {
        name: "back_lifecycle_markers".into(),
        status: if marker.is_some() { "pass" } else { "fail" },
        detail: marker
            .map(|m| format!("observed '{m}'"))
            .unwrap_or_else(|| "missing lifecycle/surface/frame marker after relaunch".into()),
    });
}
