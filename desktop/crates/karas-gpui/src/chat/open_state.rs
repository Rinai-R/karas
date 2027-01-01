//! Which blocks are unfolded.

use std::collections::HashMap;
use std::time::Instant;

use crate::ui::motion::REVEAL_CLOSE;

/// What the reader folded or unfolded by hand, and when, by block key. Anything not in here
/// follows the settings.
pub type OpenState = HashMap<String, (bool, Instant)>;

/// Whether a block is open, and whether it needs its content: also while it is still closing.
pub(crate) fn resolve_open(state: &OpenState, key: &str, default_open: bool) -> (bool, bool) {
    match state.get(key) {
        Some(&(open, at)) => (open, open || at.elapsed() < REVEAL_CLOSE),
        None => (default_open, default_open),
    }
}
