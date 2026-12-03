//! Flammable props and the world's events. W4 fills this in.

use serde::{Deserialize, Serialize};

/// What happened in the world.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorldEvent {
    /// A prop caught fire.
    Ignited {
        /// Index of the prop in the level.
        prop: usize,
        /// Its material, by name in `materials.ron`.
        material: String,
    },
}
