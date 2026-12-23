//! Request only: scene commits retain the VM and state, not entity identities.
//! Scripts must reacquire IDs after a scene change.

use super::stack::Stack;

pub(super) use super::stack::bind_scenes;

pub(super) fn path(stack: &Stack) -> Option<&str> {
    if stack.arity() != 1 {
        return None;
    }
    stack.string(1)
}
