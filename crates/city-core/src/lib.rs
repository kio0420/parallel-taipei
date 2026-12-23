//! Road queues and metro trains. The rules are described in docs/MODEL.md.

mod network;
mod rail;
mod sim;

pub use network::{Link, LinkId, Mode, Network, NodeId, CAR_SPACE_MM};
pub use rail::{
    simulate_rail, Closed, LineId, Passenger, PassengerId, PlatformId, Rail, RailClosure, RailRecord, Route, RouteId, Spot,
    StationId, Step, Streets, Train, TrainId, Walk,
};
pub use sim::{simulate, Closure, Kind, Outcome, Record, Trip, VehicleId};

/// Milliseconds since the start of the simulated day. Integers keep every run identical.
pub type Ms = u64;
