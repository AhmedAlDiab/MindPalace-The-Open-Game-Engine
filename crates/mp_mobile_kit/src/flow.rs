//! Fixed-capacity screen flow stack and LIFO Android Back-button router.

/// Default maximum screen-flow nesting depth.
pub const MAX_FLOW_DEPTH: usize = 16;

/// Built-in mobile screen identifiers plus an escape hatch for custom screens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlowScreen {
    /// Tutorial variant.
    Tutorial,
    /// Play variant.
    Play,
    /// Pause variant.
    Pause,
    /// Settings variant.
    Settings,
    /// Win variant.
    Win,
    /// Game over variant.
    GameOver,
    /// Custom variant.
    Custom(u16),
}

/// Action chosen by [`AppFlow::on_back`] or [`AppFlow::on_back_flow`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowBackAction<S: Copy + PartialEq> {
    /// An open modal consumed the Back press; the flow stack did not change.
    SwallowedByModal,
    /// Popped the top screen and returned to the screen underneath.
    Popped {
        /// From.
        from: S,
        /// To.
        to: S,
    },
    /// Paused from [`FlowScreen::Play`] by pushing [`FlowScreen::Pause`].
    PausedFromPlay,
    /// At the root screen with no modal open; host may exit to home.
    ExitToHome,
}

/// Declarative fixed-capacity LIFO screen stack (zero heap allocations).
#[derive(Clone, Copy, Debug)]
pub struct AppFlow<S: Copy + PartialEq, const N: usize = MAX_FLOW_DEPTH> {
    stack: [Option<S>; N],
    len: usize,
}

impl<S: Copy + PartialEq, const N: usize> AppFlow<S, N> {
    /// Create a flow starting at `root`. If `N == 0`, the stack stays empty.
    pub fn new(root: S) -> Self {
        let mut stack = [None; N];
        let len = if N > 0 {
            stack[0] = Some(root);
            1
        } else {
            0
        };
        Self { stack, len }
    }

    /// Currently active top-of-stack screen.
    pub fn current(&self) -> Option<S> {
        if self.len == 0 {
            None
        } else {
            self.stack[self.len - 1]
        }
    }

    /// Number of screens currently on the stack.
    pub fn depth(&self) -> usize {
        self.len
    }

    /// True when the flow has at most one screen.
    pub fn is_at_root(&self) -> bool {
        self.len <= 1
    }

    /// Push `screen` on top of the stack. Returns `false` when full.
    pub fn push(&mut self, screen: S) -> bool {
        if self.len >= N {
            return false;
        }
        self.stack[self.len] = Some(screen);
        self.len += 1;
        true
    }

    /// Pop the top screen if above the root. Returns the popped screen.
    pub fn pop(&mut self) -> Option<S> {
        if self.len <= 1 {
            return None;
        }
        self.len -= 1;
        self.stack[self.len].take()
    }

    /// Replace the top screen in place (or push if empty).
    pub fn replace(&mut self, screen: S) -> bool {
        if N == 0 {
            return false;
        }
        if self.len == 0 {
            self.stack[0] = Some(screen);
            self.len = 1;
        } else {
            self.stack[self.len - 1] = Some(screen);
        }
        true
    }

    /// Clear the stack and reset to a single `root` screen.
    pub fn reset_to(&mut self, root: S) {
        self.stack = [None; N];
        if N > 0 {
            self.stack[0] = Some(root);
            self.len = 1;
        } else {
            self.len = 0;
        }
    }

    /// Route an Android Back press with modal priority first, then LIFO pop.
    pub fn on_back(&mut self, modal_open: bool) -> FlowBackAction<S> {
        if modal_open {
            return FlowBackAction::SwallowedByModal;
        }
        if let Some(from) = self.pop()
            && let Some(to) = self.current()
        {
            return FlowBackAction::Popped { from, to };
        }
        FlowBackAction::ExitToHome
    }
}

impl<const N: usize> AppFlow<FlowScreen, N> {
    /// Route Android Back with built-in [`FlowScreen`] policy:
    /// modal swallows first, [`FlowScreen::Play`] pushes [`FlowScreen::Pause`],
    /// non-root pops, and root returns [`FlowBackAction::ExitToHome`].
    pub fn on_back_flow(&mut self, modal_open: bool) -> FlowBackAction<FlowScreen> {
        if modal_open {
            return FlowBackAction::SwallowedByModal;
        }
        if self.current() == Some(FlowScreen::Play) && self.push(FlowScreen::Pause) {
            return FlowBackAction::PausedFromPlay;
        }
        self.on_back(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_push_pop_replace_reset_and_overflow() {
        let mut flow: AppFlow<FlowScreen, 3> = AppFlow::new(FlowScreen::Tutorial);
        assert_eq!(flow.current(), Some(FlowScreen::Tutorial));
        assert!(flow.is_at_root());
        assert!(flow.push(FlowScreen::Play));
        assert!(flow.push(FlowScreen::Settings));
        assert!(!flow.push(FlowScreen::Win));
        assert_eq!(flow.depth(), 3);
        assert!(flow.replace(FlowScreen::Pause));
        assert_eq!(flow.current(), Some(FlowScreen::Pause));
        assert_eq!(flow.pop(), Some(FlowScreen::Pause));
        assert_eq!(flow.current(), Some(FlowScreen::Play));
        flow.reset_to(FlowScreen::GameOver);
        assert_eq!(flow.depth(), 1);
        assert_eq!(flow.current(), Some(FlowScreen::GameOver));
        assert_eq!(flow.pop(), None);
    }

    #[test]
    fn lifo_back_priority_respects_modal_play_pause_pop_and_exit() {
        let mut flow: AppFlow<FlowScreen, 4> = AppFlow::new(FlowScreen::Tutorial);
        assert_eq!(flow.on_back_flow(true), FlowBackAction::SwallowedByModal);
        assert_eq!(flow.on_back_flow(false), FlowBackAction::ExitToHome);
        assert!(flow.push(FlowScreen::Play));
        assert_eq!(flow.on_back_flow(true), FlowBackAction::SwallowedByModal);
        assert_eq!(flow.on_back_flow(false), FlowBackAction::PausedFromPlay);
        assert_eq!(flow.current(), Some(FlowScreen::Pause));
        assert_eq!(
            flow.on_back_flow(false),
            FlowBackAction::Popped {
                from: FlowScreen::Pause,
                to: FlowScreen::Play
            }
        );
        assert!(flow.replace(FlowScreen::Custom(7)));
        assert_eq!(
            flow.on_back_flow(false),
            FlowBackAction::Popped {
                from: FlowScreen::Custom(7),
                to: FlowScreen::Tutorial
            }
        );
        assert_eq!(flow.on_back_flow(false), FlowBackAction::ExitToHome);
    }
}
