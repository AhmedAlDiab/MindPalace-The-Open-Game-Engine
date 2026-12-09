//! Back-press policy for the generic player host.
//!
//! The JVM reports every Back press as `PlatformEvent::BackPress`; the Rust
//! side decides what it means. Keeping the decision in one pure function makes
//! it testable and keeps the Android layer free of game policy.

/// What a Back press should do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackAction {
    /// A modal is open: close it and stay in the game.
    DismissModal,
    /// Move the task to the background; the process stays alive.
    ExitToHome,
    /// Close the activity. Only when the game opts in.
    Finish,
}

/// Deterministic Back policy.
///
/// An open modal always wins. Otherwise `quit_on_back` selects between closing
/// the activity and moving it to the background. The default is background,
/// because Android users expect Back to leave the game without killing it.
pub fn back_action(has_modal: bool, quit_on_back: bool) -> BackAction {
    if has_modal {
        BackAction::DismissModal
    } else if quit_on_back {
        BackAction::Finish
    } else {
        BackAction::ExitToHome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modal_swallows_back() {
        assert_eq!(back_action(true, false), BackAction::DismissModal);
        assert_eq!(back_action(true, true), BackAction::DismissModal);
    }

    #[test]
    fn default_is_background() {
        assert_eq!(back_action(false, false), BackAction::ExitToHome);
    }

    #[test]
    fn opt_in_finishes() {
        assert_eq!(back_action(false, true), BackAction::Finish);
    }
}
