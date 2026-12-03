//! Tar's body form: the only thing that ever changes Tar's size.

use serde::{Deserialize, Serialize};

/// Where the body is in the shrink and expand cycle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Form {
    /// Full size.
    #[default]
    Normal,
    /// Getting small while Shrink is held.
    Shrinking,
    /// Fully small.
    Shrunk,
    /// Springing back to full size.
    Expanding,
}
