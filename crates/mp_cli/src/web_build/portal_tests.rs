use super::{MAX_YOUTUBE_BYTES, PortalTarget};

#[test]
fn youtube_portal_enforces_15_mib_limit() {
    assert_eq!(MAX_YOUTUBE_BYTES, 15_728_640);
    assert!(
        PortalTarget::YouTube
            .verify_submission_limits(1, MAX_YOUTUBE_BYTES)
            .is_ok()
    );
    let err = PortalTarget::YouTube
        .verify_submission_limits(1, MAX_YOUTUBE_BYTES + 1)
        .expect_err("expected > 15 MiB YouTube bundle to fail closed");
    let msg = err.message;
    assert!(msg.contains("15728641"), "missing measured bytes in: {msg}");
    assert!(msg.contains("15728640"), "missing limit in: {msg}");
}
