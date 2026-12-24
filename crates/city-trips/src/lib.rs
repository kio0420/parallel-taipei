//! How people travel: the metro and buses by their headways, who owns what vehicle, the choice
//! between ways to travel, and bikes at their stations. See docs/MODEL.md.
//!
//! The same input and seed always give the same result, on any machine.

mod bikes;
mod choice;
mod owners;
mod transit;

pub use bikes::{borrow, BikeRide, Outcome as BikeOutcome, Station};
pub use choice::{choose, exp, tune, Leg, Option_, Taste, Tour, Way, NONE, WAYS};
pub use owners::{equip, Belongings, Owned};
pub use transit::{Grid, Pattern, Reach, Rules, Transit, Workspace};

/// Metres east and north.
pub type Spot = (i32, i32);

pub fn metres(a: Spot, b: Spot) -> u32 {
    let (x, y) = (i64::from(a.0 - b.0), i64::from(a.1 - b.1));
    ((x * x + y * y) as u64).isqrt() as u32
}

/// SplitMix64, as in city-people.
pub struct Random(pub u64);

impl Random {
    pub fn number(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.number() % n
    }

    /// From 0 up to but not including 1.
    pub fn part(&mut self) -> f64 {
        (self.number() >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[cfg(test)]
mod tests;
