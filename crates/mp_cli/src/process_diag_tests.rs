use super::*;

#[test]
fn formats_exit_code_and_signals() {
    assert_eq!(format_status_parts(Some(101), None), "exit code 101");
    assert_eq!(
        format_status_parts(None, Some(9)),
        format!("signal 9 ({SIGKILL_OOM_HINT})")
    );
    assert_eq!(format_status_parts(None, Some(15)), "signal 15");
    assert_eq!(
        format_status_parts(None, None),
        "terminated without exit code"
    );
}

#[test]
fn rustc_version_string_is_non_empty() {
    assert!(!rustc_version_string().is_empty());
}
