//! Shared bikes at their stations. A bike is at one dock or with one rider, never made or lost.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

#[derive(Clone, Debug)]
pub struct Station {
    pub docks: u32,
    pub bikes: u32,
    /// Where to try next, nearest first, with the extra seconds on foot. Nobody walks farther than
    /// `FARTHEST` for a bike, but one has to be brought back somewhere.
    pub others: Vec<(usize, u32)>,
}

/// Seconds on foot to another station with a bike.
const FARTHEST: u32 = 300;
/// Minutes after which a rider with nowhere to leave the bike rides off to any free dock.
const PATIENCE: u32 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BikeRide {
    /// Seconds: when at the first station, and how long the ride is.
    pub start: u32,
    pub ride: u32,
    pub from: usize,
    pub to: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub done: usize,
    /// No bike there or nearby.
    pub no_bike: usize,
    /// Took one, but from another station; brought it to another one.
    pub elsewhere: usize,
    pub returned_elsewhere: usize,
    /// Times a rider found every dock nearby taken and waited.
    pub waits: usize,
    /// Gave up waiting and left the bike far away.
    pub far_away: usize,
    /// Rides begun in each hour.
    pub by_hour: Vec<usize>,
    pub bikes_at_end: Vec<u32>,
}

/// Runs all rides in order of time. Riders wait 60 s and look again when no dock is free.
pub fn borrow(stations: &[Station], rides: &[BikeRide]) -> Outcome {
    let mut bikes: Vec<u32> = stations.iter().map(|s| s.bikes).collect();
    let mut out = Outcome { by_hour: vec![0; 30], ..Outcome::default() };
    // Time, returns before rentals, ride.
    let mut waited = vec![0; rides.len()];
    let mut events: BinaryHeap<_> = rides.iter().enumerate().map(|(i, r)| Reverse((r.start, 1, i, r.from))).collect();
    while let Some(Reverse((time, kind, i, station))) = events.pop() {
        let near = std::iter::once((station, 0)).chain(stations[station].others.iter().copied());
        if kind == 1 {
            let Some((at, extra)) = near.into_iter().find(|&(s, extra)| bikes[s] > 0 && extra <= FARTHEST) else {
                out.no_bike += 1;
                continue;
            };
            bikes[at] -= 1;
            out.elsewhere += usize::from(at != station);
            out.by_hour[(time as usize / 3600).min(29)] += 1;
            events.push(Reverse((time + extra + rides[i].ride, 0, i, rides[i].to)));
        } else if let Some((at, _)) = near.into_iter().find(|&(s, _)| bikes[s] < stations[s].docks) {
            bikes[at] += 1;
            out.returned_elsewhere += usize::from(at != station);
            out.done += 1;
        } else if waited[i] >= PATIENCE && bikes.iter().zip(stations).any(|(b, s)| *b < s.docks) {
            let at = (0..bikes.len()).find(|&s| bikes[s] < stations[s].docks).expect("just seen");
            bikes[at] += 1;
            out.far_away += 1;
        } else {
            waited[i] += 1;
            out.waits += 1;
            events.push(Reverse((time + 60, 0, i, station)));
        }
    }
    out.bikes_at_end = bikes;
    out
}
