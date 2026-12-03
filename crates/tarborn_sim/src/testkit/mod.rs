//! One kit for every simulation test: rooms, scripted input and readers.
//!
//! ```ignore
//! let mut s = Scenario::new(Room::floor()).tar_at(v(0.0, 5.0)).settle();
//! s.press(Verb::Expand).run(1);
//! assert_eq!(s.moves().len(), 1);
//! ```
//!
//! Timing is stated as ticks before or after contact, so ladder tests are
//! exact. Rooms are plain geometry; nothing here knows a gameplay rule.

mod room;
mod scenario;

pub use room::Room;
pub use scenario::{Anchor, Scenario, Verb};
