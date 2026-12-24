//! Road queues and metro trains. The rules are described in docs/MODEL.md.

mod network;
mod profile;
mod rail;
mod search;
mod sim;

pub use network::{Link, LinkId, Mode, Network, NodeId, CAR_SPACE_MM};
pub use profile::{Profile, Watch};
pub use rail::{
    simulate_rail, Closed, LineId, Passenger, PassengerId, PlatformId, Rail, RailClosure, RailRecord, Route, RouteId, Spot,
    StationId, Step, Streets, Train, TrainId, Walk,
};
pub use search::{Guide, Search};
pub use sim::{simulate, simulate_routes, Closure, Kind, Outcome, Record, Traffic, Trip, VehicleId};

/// Milliseconds since the start of the simulated day. Integers keep every run identical.
pub type Ms = u64;
