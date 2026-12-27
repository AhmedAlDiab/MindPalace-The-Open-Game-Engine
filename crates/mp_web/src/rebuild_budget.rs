//! Consecutive device/surface rebuild budget for browser render hosts.

use crate::WebError;

/// Maximum consecutive surface/device rebuilds permitted before surfacing a fatal error.
pub(crate) const MAX_REBUILDS: u32 = 5;

/// Tracks consecutive rebuild attempts and resets whenever a frame presents cleanly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RebuildBudget {
    rebuilds: u32,
}

impl RebuildBudget {
    /// Record one rebuild attempt, returning `Err` after [`MAX_REBUILDS`] consecutive attempts.
    pub(crate) fn record_rebuild(&mut self) -> Result<(), WebError> {
        self.rebuilds = self.rebuilds.saturating_add(1);
        if self.rebuilds > MAX_REBUILDS {
            return Err(WebError::new(format!(
                "render host exceeded maximum consecutive rebuilds ({MAX_REBUILDS})"
            )));
        }
        Ok(())
    }

    /// Reset the counter after a frame presents cleanly.
    pub(crate) fn reset(&mut self) {
        self.rebuilds = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cap_allows_five_rebuilds_fails_sixth_and_resets_on_present() {
        let mut budget = RebuildBudget::default();
        for _ in 0..MAX_REBUILDS {
            assert!(budget.record_rebuild().is_ok());
        }
        let err = budget.record_rebuild().expect_err("6th rebuild must fail");
        assert!(err.message().contains("5"), "{err:?}");

        budget.reset();
        for _ in 0..MAX_REBUILDS {
            assert!(budget.record_rebuild().is_ok());
        }
        assert!(budget.record_rebuild().is_err());
    }
}
