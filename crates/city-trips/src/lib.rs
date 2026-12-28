//! How people travel: the metro and buses by their headways, who owns what vehicle, the choice
//! between ways to travel, and bikes at their stations. See docs/MODEL.md.
//!
//! The same input and seed always give the same result, on any machine.

mod bikes;
mod choice;
mod learn;
mod owners;
mod transit;

pub use bikes::{borrow, BikeRide, Outcome as BikeOutcome, Station};
pub use choice::{chances, choose, exp, tune, weight, Chances, Leg, Option_, Taste, Tour, Way, Weights, NONE, WAYS};
pub use learn::{learn, Drive, Learning, Past, Place, Plans, Round, Stage};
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

/// Does `work` for every item on a few threads and returns the results in order.
pub fn shared<T: Send, S>(items: usize, tools: impl Fn() -> S + Sync, work: impl Fn(usize, &mut S) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut parts: Vec<(usize, T)> = std::thread::scope(|s| {
        let run = || {
            let mut t = tools();
            let mut out = Vec::new();
            loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= items {
                    return out;
                }
                out.push((i, work(i, &mut t)));
            }
        };
        let all: Vec<_> = (0..threads).map(|_| s.spawn(run)).collect();
        all.into_iter().flat_map(|h| h.join().expect("a worker failed")).collect()
    });
    parts.sort_by_key(|p| p.0);
    parts.into_iter().map(|p| p.1).collect()
}

#[cfg(test)]
mod tests;
