//! archive: rebuilt by W10 on the new moves and events. The previous version
//! (sticky-era) is in git at tag `old-sticky`.

/// An archive cell: sockets, screens, complexity bin, band. The library
/// index names chunks by it.
pub type Key = (usize, usize, usize, usize);
