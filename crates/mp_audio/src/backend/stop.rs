const FLUSHING: i32 = 7;
const FLUSHED: i32 = FLUSHING + 1;
const STOPPING: i32 = FLUSHED + 1;
const STOPPED: i32 = STOPPING + 1;
pub(super) fn wait(
    mut state: i32,
    mut elapsed: impl FnMut() -> i64,
    mut change: impl FnMut(i32, i64) -> Option<i32>,
) -> bool {
    while state != STOPPED {
        let left = 200_000_000 - elapsed();
        if left <= 0 {
            break;
        }
        let Some(next) = change(state, left) else {
            break;
        };
        state = next;
    }
    state == STOPPED
}
#[test]
fn aaudio_stop_constants_match_ndk() {
    assert_eq!([FLUSHING, FLUSHED, STOPPING, STOPPED], [7, 8, 9, 10]);
}
#[test]
fn stop_wait_handles_repeated_stopping_with_one_deadline() {
    let mut ticks = 0;
    let mut waits = vec![];
    wait(
        4,
        || {
            ticks += 50_000_000;
            ticks
        },
        |_, left| {
            waits.push(left);
            Some(STOPPING)
        },
    );
    assert_eq!(waits, [150_000_000, 100_000_000, 50_000_000]);
}
#[test]
fn stop_wait_exits_on_timeout_error_and_stopped() {
    assert!(wait(STOPPED, || 0, |_, _| panic!()));
    assert!(!wait(9, || 200_000_000, |_, _| panic!()));
    let mut n = 0;
    wait(
        9,
        || 0,
        |_, _| {
            n += 1;
            None
        },
    );
    assert_eq!(n, 1);
}
