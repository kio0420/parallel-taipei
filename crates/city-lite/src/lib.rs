//! A quick guess of who would take a new bus. Runs in the browser and in `city-cli lite`.
//!
//! Citizens are gone: what is left of the full model are about 500 zones with a few places each, how
//! many journeys go between these, and what share goes which way. A new bus adds one more way, and the
//! shares shift as in the logit model they come from. Roads do not get emptier, and nobody finds the
//! bus full.
//! See docs/MODEL.md.

mod guess;
mod pack;
mod plan;
mod web;

use city_trips::{Pattern, Rules, Spot, Transit};

pub use guess::{guess, Guess};
pub use pack::{pack, unpack};
pub use plan::{plan, Leg, Plan};
pub use web::describe;

/// Journeys from one place to another at one time of day. Places are those of all zones, one zone after the other.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cell {
    pub from: u32,
    pub to: u32,
    pub period: u32,
    pub journeys: f64,
    /// Share by car or motorcycle, themselves or taken along.
    pub bound: f64,
    /// Mean of share × (1 − share) of the single travellers: tells apart many who may change their
    /// mind from some who always drive and others who never do.
    pub swing: f64,
    /// Of those without a vehicle: by the metro, with or without buses, and by buses only.
    pub metro: f64,
    pub bus: f64,
    /// Felt minutes of the fastest way with the metro or buses, `NO_WAY` when there is none.
    pub felt: f64,
    /// A new way with buses only, or with the metro too, that feels like this many minutes would be
    /// as good as all present ways without a vehicle together.
    pub level_bus: f64,
    pub level_metro: f64,
    /// Share that pays for each ride.
    pub pays: f64,
}

pub const NO_WAY: f64 = 10_000.0;

/// Everything the quick guess knows of the city.
pub struct Town {
    /// How many citizens one of the full model stood for.
    pub each: u32,
    /// First and last minute of each time of day.
    pub periods: Vec<(u32, u32)>,
    pub transit: Transit,
    /// The same with all lines backwards: from a stop to where one can come from.
    pub reverse: Transit,
    /// Number of the bus route of each pattern, None for the metro.
    pub routes: Vec<Option<u32>>,
    pub nodes: Vec<Spot>,
    /// For each node where its roads begin in `roads`.
    pub first: Vec<u32>,
    /// To which node, metres, and tenths of a second when empty.
    pub roads: Vec<(u32, u32, u32)>,
    /// By time of day: seconds a bus loses at each stop.
    pub halt_s: Vec<u32>,
    /// Seconds per km between stops around some places, by time of day.
    pub pace: Vec<(Spot, Vec<u32>)>,
    /// A few places in each zone, as likely as each other.
    pub zones: Vec<Vec<Spot>>,
    pub cells: Vec<Cell>,
    /// How strongly a felt minute counts.
    pub scale: f64,
}

/// What a town is made of, before the lines are linked up.
pub struct Parts {
    pub each: u32,
    pub periods: Vec<(u32, u32)>,
    pub stops: Vec<Spot>,
    pub stations: usize,
    pub patterns: Vec<Pattern>,
    pub transfers: Vec<(usize, usize, u32)>,
    pub routes: Vec<Option<u32>>,
    pub nodes: Vec<Spot>,
    /// From, to, metres, tenths of a second.
    pub roads: Vec<(u32, u32, u32, u32)>,
    pub halt_s: Vec<u32>,
    pub pace: Vec<(Spot, Vec<u32>)>,
    pub zones: Vec<Vec<Spot>>,
    pub cells: Vec<Cell>,
    pub scale: f64,
}

fn backwards(p: &Pattern) -> Pattern {
    let turned = |s: &Vec<u32>| s.iter().rev().copied().collect();
    Pattern { stops: p.stops.iter().rev().copied().collect(), seconds: p.seconds.iter().map(turned).collect(), ..p.clone() }
}

impl Town {
    pub fn new(p: Parts) -> Result<Town, String> {
        let times = p.periods.len();
        let places = p.zones.iter().map(Vec::len).sum::<usize>();
        let fits = p.patterns.len() == p.routes.len()
            && p.patterns.iter().all(|x| x.headway.len() == times)
            && p.halt_s.len() == times
            && !p.pace.is_empty()
            && p.pace.iter().all(|x| x.1.len() == times)
            && p.zones.iter().all(|z| !z.is_empty())
            && p.cells.iter().all(|c| (c.from.max(c.to) as usize) < places && (c.period as usize) < times && c.journeys >= 0.0)
            && !p.nodes.is_empty()
            && p.roads.iter().all(|r| (r.0.max(r.1) as usize) < p.nodes.len());
        if !fits {
            return Err("the parts of the town do not fit together".into());
        }
        let rules = Rules::default();
        let turned = p.patterns.iter().map(backwards).collect();
        let reverse = Transit::new(p.stops.clone(), p.stations, turned, &p.transfers, rules)?;
        let transit = Transit::new(p.stops, p.stations, p.patterns, &p.transfers, rules)?;
        let mut roads = p.roads;
        roads.sort_unstable();
        let mut first = vec![0; p.nodes.len() + 1];
        for r in &roads {
            first[r.0 as usize + 1] += 1;
        }
        for i in 0..p.nodes.len() {
            first[i + 1] += first[i];
        }
        Ok(Town {
            each: p.each,
            periods: p.periods,
            transit,
            reverse,
            routes: p.routes,
            nodes: p.nodes,
            first,
            roads: roads.into_iter().map(|r| (r.1, r.2, r.3)).collect(),
            halt_s: p.halt_s,
            pace: p.pace,
            zones: p.zones,
            cells: p.cells,
            scale: p.scale,
        })
    }
}

#[cfg(test)]
mod tests;
