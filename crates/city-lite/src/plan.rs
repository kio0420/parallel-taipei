//! The road a new bus takes, how long it needs, and which routes already go there.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use city_trips::{metres, Spot};

use crate::Town;

/// At the end of the line a bus stands for a tenth of the way, but at least this long.
const REST_S: u32 = 300;
/// A stop this near counts as the same place.
const SAME_M: u32 = 200;
/// Another route covers a leg when it gets there within this many stops.
const SOON: usize = 4;

/// The other side of a wide road is this near.
const ACROSS_M: u32 = 60;
/// Tenths of a second per metre between a stop and the road.
const BESIDE: u32 = 8;
const NONE: u32 = u32::MAX;

#[derive(Clone, Debug, PartialEq)]
pub struct Leg {
    pub metres: u32,
    /// By time of day, with the halt at the next stop.
    pub seconds: Vec<u32>,
    pub road: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub stops: Vec<Spot>,
    /// Between each stop and the next, and the way back from the last to the first.
    pub out: Vec<Leg>,
    pub back: Vec<Leg>,
    /// Percent of the metres out that some route covers already, and the routes that cover most.
    pub covered: u32,
    pub routes: Vec<(u32, u32)>,
}

impl Town {
    /// Points of the road at a stop with the seconds to get there: the nearest, and others close by,
    /// because wide roads have a line for each direction.
    fn at(&self, stop: Spot) -> Vec<(usize, u32)> {
        let away = |n: usize| metres(self.nodes[n], stop);
        let nearest = (0..self.nodes.len()).min_by_key(|&n| (away(n), n)).unwrap_or(0);
        let reach = ACROSS_M.max(away(nearest));
        (0..self.nodes.len()).filter(|&n| away(n) <= reach).map(|n| (n, away(n))).collect()
    }

    /// Quickest road, as nodes, and its metres.
    fn road(&self, from: Spot, to: Spot) -> Option<(Vec<u32>, u32)> {
        let mut best = vec![(u32::MAX, 0, NONE); self.nodes.len()];
        let mut heap = BinaryHeap::new();
        // Metres beside the road count as tenths of a second at walking pace, so that the point next to the stop wins.
        for (n, m) in self.at(from) {
            best[n] = (m * BESIDE, 0, NONE);
            heap.push(Reverse((m * BESIDE, n as u32)));
        }
        let ends: std::collections::HashMap<usize, u32> = self.at(to).into_iter().collect();
        let mut end: Option<(u32, u32)> = None;
        while let Some(Reverse((t, node))) = heap.pop() {
            if end.is_some_and(|e| e.0 <= t) {
                break;
            }
            if t > best[node as usize].0 {
                continue;
            }
            if let Some(m) = ends.get(&(node as usize)) {
                let all = (t + m * BESIDE, node);
                end = Some(end.map_or(all, |e| e.min(all)));
            }
            for &(next, long, time) in &self.roads[self.first[node as usize] as usize..self.first[node as usize + 1] as usize] {
                let then = t + time;
                if then < best[next as usize].0 {
                    best[next as usize] = (then, best[node as usize].1 + long, node);
                    heap.push(Reverse((then, next)));
                }
            }
        }
        let mut way = vec![end?.1];
        let long = best[way[0] as usize].1;
        loop {
            match best[way[way.len() - 1] as usize].2 {
                NONE => break,
                before => way.push(before),
            }
        }
        way.reverse();
        Some((way, long))
    }

    fn leg(&self, a: Spot, b: Spot) -> Result<Leg, String> {
        let (road, long) = self.road(a, b).ok_or("no road between two stops")?;
        // Two stops at the same crossing still lie apart.
        let long = long.max(metres(a, b));
        let middle = ((a.0 + b.0) / 2, (a.1 + b.1) / 2);
        let near = self.pace.iter().min_by_key(|p| metres(p.0, middle)).ok_or("no speeds")?;
        let seconds = near.1.iter().zip(&self.halt_s).map(|(pace, halt)| (long * pace).div_ceil(1000) + halt).collect();
        Ok(Leg { metres: long, seconds, road })
    }

    /// Metres of the legs by route, and those covered by any.
    fn overlap(&self, stops: &[Spot], out: &[Leg]) -> (u32, Vec<(u32, u32)>) {
        let mut near = Vec::new();
        let close: Vec<Vec<usize>> = stops
            .iter()
            .map(|&s| {
                self.transit.grid.near(s, SAME_M, &mut near);
                near.iter().map(|n| n.0).filter(|&n| n >= self.transit.stations).collect()
            })
            .collect();
        let mut by_route = std::collections::BTreeMap::new();
        let mut covered = 0;
        for (k, leg) in out.iter().enumerate() {
            let mut found: Vec<u32> = Vec::new();
            for (p, route) in self.transit.patterns.iter().zip(&self.routes) {
                let Some(route) = route.filter(|r| !found.contains(r)) else { continue };
                let goes = p.stops.iter().enumerate().any(|(i, s)| {
                    let next = &p.stops[i + 1..(i + 1 + SOON).min(p.stops.len())];
                    close[k].contains(s) && next.iter().any(|n| close[k + 1].contains(n))
                });
                if goes {
                    found.push(route);
                }
            }
            covered += if found.is_empty() { 0 } else { leg.metres };
            for r in found {
                *by_route.entry(r).or_insert(0) += leg.metres;
            }
        }
        let mut routes: Vec<(u32, u32)> = by_route.into_iter().collect();
        routes.sort_unstable_by_key(|r| (Reverse(r.1), r.0));
        (covered, routes)
    }
}

/// Finds the way through these stops and back.
pub fn plan(town: &Town, stops: &[Spot]) -> Result<Plan, String> {
    if !(2..=60).contains(&stops.len()) {
        return Err("a line needs 2 to 60 stops".into());
    }
    if stops.windows(2).any(|w| w[0] == w[1]) {
        return Err("two stops in the same place".into());
    }
    let legs = |s: &mut dyn Iterator<Item = (Spot, Spot)>| s.map(|(a, b)| town.leg(a, b)).collect::<Result<Vec<_>, _>>();
    let out = legs(&mut stops.windows(2).map(|w| (w[0], w[1])))?;
    let back = legs(&mut stops.windows(2).rev().map(|w| (w[1], w[0])))?;
    let (covered, mut routes) = town.overlap(stops, &out);
    let long: u32 = out.iter().map(|l| l.metres).sum::<u32>().max(1);
    let percent = |m: u32| (u64::from(m) * 100 / u64::from(long)) as u32;
    routes.truncate(5);
    Ok(Plan {
        stops: stops.to_vec(),
        covered: percent(covered),
        routes: routes.into_iter().map(|(r, m)| (r, percent(m))).collect(),
        out,
        back,
    })
}

impl Plan {
    /// Seconds from end to end, out and back.
    pub fn times(&self, period: usize) -> [u32; 2] {
        [&self.out, &self.back].map(|legs| legs.iter().map(|l| l.seconds[period]).sum())
    }

    /// Buses needed at the busiest time of day.
    pub fn buses(&self, headway_s: u32) -> u32 {
        let around = |p| self.times(p).iter().map(|t| t + (t / 10).max(REST_S)).sum::<u32>();
        (0..self.out[0].seconds.len()).map(|p| around(p).div_ceil(headway_s.max(1))).max().unwrap_or(0)
    }
}
