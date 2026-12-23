//! Road queues for a toy city. The rules are described in docs/MODEL.md.

mod network;
mod sim;

pub use network::{Link, LinkId, Mode, Network, NodeId, CAR_SPACE_MM};
pub use sim::{simulate, Closure, Kind, Outcome, Record, Trip, VehicleId};

/// Milliseconds since the start of the simulated day. Integers keep every run identical.
pub type Ms = u64;
