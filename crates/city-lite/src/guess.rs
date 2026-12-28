//! Who would take the new bus.

use city_trips::{exp, metres, Reach, Rules, Spot, Transit, Workspace};

use crate::{Plan, Town};

/// Fares and what money is worth, as in the full model (A49, A52), in felt minutes per NT$.
const BUS_FARE: f64 = 15.0;
const MINUTES_PER_DOLLAR: f64 = 60.0 / 200.0;
/// Journeys in a tour from home to home. Who leaves the car at home does so for all of them.
const LEGS: i32 = 2;

fn metro_fare(m: u32) -> f64 {
    match m {
        0 => 0.0,
        1..=5_000 => 20.0,
        5_001..=23_000 => 20.0 + 5.0 * f64::from((m - 5_000).div_ceil(3_000)),
        23_001..=31_000 => 50.0 + 5.0 * f64::from((m - 23_000).div_ceil(4_000)),
        _ => 65.0,
    }
}

/// Part of a journey: felt seconds, metres by metro, buses.
#[derive(Clone, Copy)]
struct Part {
    cost: u32,
    metro_m: u32,
    buses: u8,
    metro: bool,
}

const NEVER: Part = Part { cost: u32::MAX / 4, metro_m: 0, buses: 0, metro: false };

impl Part {
    fn of(r: &Reach) -> Part {
        Part { cost: r.cost, metro_m: r.metro_m, buses: r.buses, metro: r.metro.is_some() }
    }
}

/// On the new bus, on reaching each stop: how, and where it was boarded.
type Ride = (Part, usize);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Guess {
    /// Boardings a day, and by time of day.
    pub riders: f64,
    pub by_period: Vec<f64>,
    /// What they would do without the new bus: by car or motorcycle, on foot or by bike, by the metro or other buses.
    pub instead: [f64; 3],
    /// Getting on at each stop, both directions.
    pub boarding: Vec<f64>,
    /// Most people on one bus, on average over a time of day, by time of day.
    pub fullest: Vec<f64>,
}

/// Between a stop and a place on foot.
fn walk(m: u32, rules: &Rules) -> Part {
    let cost = if m <= rules.to_bus_m { m * rules.walk_s_per_km / 1000 * rules.walk / 100 } else { NEVER.cost };
    Part { cost, ..NEVER }
}

/// From each stop of the new line to every place in the zones, or the other way round.
fn beyond(
    town: &Town,
    net: &Transit,
    stops: &[Spot],
    near: &[Vec<(usize, u32)>],
    period: usize,
    w: &mut Workspace,
) -> Vec<Vec<Part>> {
    let rules = &net.rules;
    let on_foot = |m: u32| m * rules.walk_s_per_km / 1000;
    let mut close = Vec::new();
    let mut out = vec![vec![NEVER; stops.len()]; near.len()];
    for (i, &stop) in stops.iter().enumerate() {
        net.grid.near(stop, rules.between_m, &mut close);
        let starts: Vec<_> = close.iter().map(|&(s, m)| (s, Reach::start(on_foot(m), rules))).collect();
        let reach = net.spread(&starts, period, true, None, w);
        for ((place, near), out) in town.zones.iter().flatten().zip(near).zip(&mut out) {
            let walk = walk(metres(*place, stop), rules);
            let ways = near.iter().filter(|n| reach[n.0].possible() && reach[n.0].rides > 0);
            let ways = ways.map(|&(s, m)| Part::of(&reach[s].walked(m, rules)));
            out[i] = ways.chain([walk]).min_by_key(|p| p.cost).unwrap_or(NEVER);
        }
    }
    out
}

/// The cheapest way onto the bus and along, for one place, in one direction. `seconds` between stops.
fn along(access: &[Part], order: &[usize], seconds: &[u32], wait: u32, rules: &Rules) -> Vec<Ride> {
    let mut on: Ride = (NEVER, 0);
    let mut out = Vec::with_capacity(order.len());
    for (k, &stop) in order.iter().enumerate() {
        if k > 0 {
            on.0.cost += seconds[k - 1];
        }
        out.push(on);
        let board = access[stop].cost + wait * rules.wait / 100 + rules.change_s;
        if board < on.0.cost {
            on = (Part { cost: board, buses: access[stop].buses + 1, ..access[stop] }, k);
        }
    }
    out
}

/// A way with the new bus: which direction, and the numbers of its stops there.
#[derive(Clone, Copy)]
struct Way {
    part: Part,
    direction: usize,
    on: usize,
    off: usize,
}

fn best_way(rides: &[Vec<Ride>; 2], last: &[Part], order: &[Vec<usize>; 2]) -> Way {
    let mut best = Way { part: NEVER, direction: 0, on: 0, off: 0 };
    for direction in 0..2 {
        for (off, &stop) in order[direction].iter().enumerate().skip(1) {
            let ((ride, on), last) = (rides[direction][off], last[stop]);
            let cost = ride.cost + last.cost;
            if cost < best.part.cost {
                let part = Part {
                    cost,
                    metro_m: ride.metro_m + last.metro_m,
                    buses: ride.buses + last.buses,
                    metro: ride.metro || last.metro,
                };
                best = Way { part, direction, on, off };
            }
        }
    }
    best
}

/// Guesses the riders of a line. `headway_s` holds all day.
pub fn guess(town: &Town, plan: &Plan, headway_s: u32) -> Guess {
    let rules = &town.transit.rules;
    let n = plan.stops.len();
    let order: [Vec<usize>; 2] = [(0..n).collect(), (0..n).rev().collect()];
    let wait = (headway_s / 2).min(rules.longest_wait_s);
    let mut near = Vec::new();
    let mut stops_near = |net: &Transit| {
        let one = |p: &Spot| {
            net.walk_to_stops(*p, &mut near);
            near.clone()
        };
        town.zones.iter().flatten().map(one).collect::<Vec<_>>()
    };
    let near = stops_near(&town.transit);
    let places: Vec<Spot> = town.zones.iter().flatten().copied().collect();
    let on_foot = |p: &Spot| plan.stops.iter().map(|s| walk(metres(*p, *s), rules)).collect::<Vec<_>>();
    let walks: Vec<Vec<Part>> = places.iter().map(on_foot).collect();
    let mut space = town.transit.workspace();
    let mut out = Guess { boarding: vec![0.0; n], ..Guess::default() };
    for (period, &(from, until)) in town.periods.iter().enumerate() {
        let to_line = beyond(town, &town.reverse, &plan.stops, &near, period, &mut space);
        let from_line = beyond(town, &town.transit, &plan.stops, &near, period, &mut space);
        let seconds = [&plan.out, &plan.back].map(|legs| legs.iter().map(|l| l.seconds[period]).collect::<Vec<_>>());
        let ride = |to_line: &Vec<Part>| [0, 1].map(|d| along(to_line, &order[d], &seconds[d], wait, rules));
        let rides: Vec<_> = to_line.iter().map(ride).collect();
        let direct: Vec<_> = walks.iter().map(ride).collect();
        // Boardings by direction, stop on and stop off.
        let mut trips = [vec![0.0; n * n], vec![0.0; n * n]];
        let mut riders = 0.0;
        for c in town.cells.iter().filter(|c| c.period as usize == period) {
            let (p, q) = (c.from as usize, c.to as usize);
            // As in the full model, no bus where one would sooner walk all the way.
            let on_foot = metres(places[p], places[q]) * rules.walk_s_per_km / 1000 * rules.walk / 100;
            // How much a way counts, where all present ways without a vehicle together count 1.
            let counts = |w: &Way| {
                let money = f64::from(w.part.buses) * BUS_FARE + metro_fare(w.part.metro_m);
                let minutes = f64::from(w.part.cost - rules.change_s) / 60.0 + money * MINUTES_PER_DOLLAR * c.pays;
                let level = if w.part.metro { c.level_metro } else { c.level_bus };
                (minutes, exp(town.scale * (level - minutes)))
            };
            let best = best_way(&rides[p], &from_line[q], &order);
            let mut all = 1.0;
            let mut taken = Vec::with_capacity(2);
            if best.part.cost < on_foot {
                let (minutes, new) = counts(&best);
                let old = if best.part.metro { c.metro } else { c.bus };
                if new > old && (minutes < c.felt || !best.part.metro) {
                    all += new - old;
                    taken.push((best, new));
                }
            }
            // The full model also looks for the fastest way without the metro. Here only that new one is
            // seen that needs no other bus.
            if best.part.metro {
                let bus = best_way(&direct[p], &walks[q], &order);
                if bus.part.cost < on_foot {
                    let (_, new) = counts(&bus);
                    if new > c.bus {
                        all += new - c.bus;
                        taken.push((bus, new));
                    }
                }
            }
            if taken.is_empty() {
                continue;
            }
            let new: f64 = taken.iter().map(|t| t.1).sum();
            // Those with a vehicle at hand drive with chance `drives`, the others never.
            let drives = if c.bound > 0.0 { 1.0 - (c.swing / c.bound).min(1.0) } else { 0.0 };
            let still = drives / (drives + (1.0 - drives) * all.powi(LEGS)).max(1e-9);
            let left = if drives > 0.0 { c.bound / drives * (drives - still) } else { 0.0 };
            let loose = 1.0 - c.bound;
            let (before, after) = (loose * c.journeys, (loose + left) * c.journeys);
            let board = after * new / all;
            let slow = (1.0 - c.metro - c.bus).max(0.0);
            let slower = (before * slow - after * slow / all).max(0.0);
            out.instead[0] += left * c.journeys;
            out.instead[1] += slower.min(board - left * c.journeys).max(0.0);
            riders += board;
            for (w, one) in &taken {
                trips[w.direction][w.on * n + w.off] += board * one / new;
            }
        }
        out.by_period.push(riders);
        out.riders += riders;
        let runs = f64::from((until - from) * 60) / f64::from(headway_s.max(1));
        let mut most = 0.0f64;
        for (d, trips) in trips.iter().enumerate() {
            let mut on_board = 0.0;
            for k in 0..n {
                let on: f64 = trips[k * n..(k + 1) * n].iter().sum();
                on_board += on - (0..k).map(|i| trips[i * n + k]).sum::<f64>();
                out.boarding[order[d][k]] += on;
                most = most.max(on_board);
            }
        }
        out.fullest.push(most / runs);
    }
    out.instead[2] = (out.riders - out.instead[0] - out.instead[1]).max(0.0);
    out
}
