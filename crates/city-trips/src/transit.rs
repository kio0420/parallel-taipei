//! The metro and buses as headways: how long a trip takes on average, without a timetable or crowds.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::{metres, Spot};

/// One line in one direction.
#[derive(Clone, Debug)]
pub struct Pattern {
    /// Platform group for the metro, None for a bus.
    pub platform: Option<usize>,
    pub stops: Vec<usize>,
    /// Per time of day: seconds from each stop to the next, standing included.
    pub seconds: Vec<Vec<u32>>,
    /// Per time of day; 0 when nothing runs.
    pub headway: Vec<u32>,
}

/// How time feels, and what else a way of getting around costs. No local data: A49.
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    /// Percent of time in a vehicle.
    pub wait: u32,
    pub walk: u32,
    /// People look up rare buses, so nobody waits longer than this.
    pub longest_wait_s: u32,
    /// Bother of every ride, in seconds. The first is part of the choice between ways to travel.
    pub change_s: u32,
    /// From the street to a metro platform or back.
    pub entrance_s: u32,
    /// Walking: seconds per 1000 m of straight line.
    pub walk_s_per_km: u32,
    /// How far, in a straight line, people walk to a bus, to the metro, and between stops.
    pub to_bus_m: u32,
    pub to_metro_m: u32,
    pub between_m: u32,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            wait: 200,
            walk: 200,
            longest_wait_s: 600,
            change_s: 300,
            entrance_s: 60,
            walk_s_per_km: 1083, // 1.2 m/s and 1.3 times the straight line (A29)
            to_bus_m: 600,
            to_metro_m: 1200,
            between_m: 200,
        }
    }
}

/// What it takes to get somewhere. Seconds; `cost` counts waiting and walking for more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reach {
    pub cost: u32,
    pub time: u32,
    pub walk: u32,
    /// Standing at a stop or platform, and vehicles boarded.
    pub wait: u32,
    pub rides: u8,
    pub buses: u8,
    pub metro_m: u32,
    /// First metro station entered and last one left.
    pub metro: Option<(u16, u16)>,
}

impl Reach {
    const NEVER: Reach = Reach { cost: u32::MAX, time: 0, walk: 0, wait: 0, rides: 0, buses: 0, metro_m: 0, metro: None };

    pub fn possible(&self) -> bool {
        self.cost != u32::MAX
    }

    pub fn walked(mut self, seconds: u32, rules: &Rules) -> Reach {
        self.cost += seconds * rules.walk / 100;
        self.time += seconds;
        self.walk += seconds;
        self
    }

    /// This and then another part of the same trip.
    pub fn then(self, next: &Reach) -> Reach {
        Reach {
            cost: self.cost + next.cost,
            time: self.time + next.time,
            walk: self.walk + next.walk,
            wait: self.wait + next.wait,
            rides: self.rides + next.rides,
            buses: self.buses + next.buses,
            metro_m: self.metro_m + next.metro_m,
            metro: self.metro.or(next.metro),
        }
    }

    /// Time spent some other way, such as on a bike.
    pub fn later(mut self, seconds: u32) -> Reach {
        self.cost += seconds;
        self.time += seconds;
        self
    }
}

/// Finds what is near a spot.
pub struct Grid {
    size: i32,
    cells: std::collections::HashMap<(i32, i32), Vec<u32>>,
    spots: Vec<Spot>,
}

impl Grid {
    pub fn new(spots: Vec<Spot>, size: i32) -> Grid {
        let mut cells = std::collections::HashMap::<_, Vec<u32>>::new();
        for (i, s) in spots.iter().enumerate() {
            cells.entry((s.0.div_euclid(size), s.1.div_euclid(size))).or_default().push(i as u32);
        }
        Grid { size, cells, spots }
    }

    /// Everything at most `reach` metres away, as (number, metres).
    pub fn near(&self, at: Spot, reach: u32, out: &mut Vec<(usize, u32)>) {
        out.clear();
        let cell = |v: i32| v.div_euclid(self.size);
        let r = reach as i32;
        for x in cell(at.0 - r)..=cell(at.0 + r) {
            for y in cell(at.1 - r)..=cell(at.1 + r) {
                for &i in self.cells.get(&(x, y)).into_iter().flatten() {
                    let d = metres(at, self.spots[i as usize]);
                    if d <= reach {
                        out.push((i as usize, d));
                    }
                }
            }
        }
    }
}

pub struct Transit {
    pub rules: Rules,
    pub patterns: Vec<Pattern>,
    pub spots: Vec<Spot>,
    /// The first `stations` stops are metro stations.
    pub stations: usize,
    pub grid: Grid,
    /// Patterns at each stop, and where in the pattern.
    calls: Vec<Vec<(u32, u32)>>,
    platforms: Vec<(usize, usize)>,
    /// Platforms of each station; for each platform, others reached without leaving: (platform, seconds).
    of_station: Vec<Vec<usize>>,
    changes: Vec<Vec<(usize, u32)>>,
    walks: Vec<Vec<(usize, u32)>>,
    first_leg: Vec<usize>,
}

pub struct Workspace {
    /// Stops first, then platforms.
    best: Vec<Reach>,
    riding: Vec<u32>,
    wanted: Vec<bool>,
    heap: BinaryHeap<Reverse<(u32, usize)>>,
}

impl Transit {
    /// `transfers`: from station, to station, minutes, between different platforms.
    pub fn new(
        spots: Vec<Spot>,
        stations: usize,
        patterns: Vec<Pattern>,
        transfers: &[(usize, usize, u32)],
        rules: Rules,
    ) -> Result<Transit, String> {
        let mut platforms: Vec<(usize, usize)> = Vec::new();
        let mut calls = vec![Vec::new(); spots.len()];
        let mut first_leg = Vec::new();
        let mut legs = 0;
        for (p, pattern) in patterns.iter().enumerate() {
            let n = pattern.stops.len();
            if n < 2 || pattern.seconds.iter().any(|s| s.len() + 1 != n) || pattern.seconds.len() != pattern.headway.len() {
                return Err(format!("pattern {p} does not fit its stops"));
            }
            first_leg.push(legs);
            legs += n;
            for (i, &s) in pattern.stops.iter().enumerate() {
                if s >= spots.len() || (pattern.platform.is_some() && s >= stations) {
                    return Err(format!("pattern {p} has no such stop"));
                }
                calls[s].push((p as u32, i as u32));
                if let Some(line) = pattern.platform {
                    platforms.push((s, line));
                }
            }
        }
        platforms.sort_unstable();
        platforms.dedup();
        let mut of_station = vec![Vec::new(); stations];
        for (i, &(s, _)) in platforms.iter().enumerate() {
            of_station[s].push(i);
        }
        let mut changes = vec![Vec::new(); platforms.len()];
        for &(a, b, minutes) in transfers {
            for (a, b) in [(a, b), (b, a)] {
                for &p in &of_station[a] {
                    for &q in &of_station[b] {
                        if p != q && !changes[p].contains(&(q, minutes * 60)) {
                            changes[p].push((q, minutes * 60));
                        }
                    }
                }
            }
        }
        let grid = Grid::new(spots.clone(), 300);
        let mut near = Vec::new();
        let walks = spots
            .iter()
            .enumerate()
            .map(|(i, &s)| {
                grid.near(s, rules.between_m, &mut near);
                near.iter().filter(|n| n.0 != i).map(|&(j, d)| (j, d * rules.walk_s_per_km / 1000)).collect()
            })
            .collect();
        Ok(Transit { rules, patterns, spots, stations, grid, calls, platforms, of_station, changes, walks, first_leg })
    }

    pub fn workspace(&self) -> Workspace {
        let legs = self.patterns.iter().map(|p| p.stops.len()).sum();
        Workspace {
            best: vec![Reach::NEVER; self.spots.len() + self.platforms.len()],
            riding: vec![0; legs],
            wanted: vec![false; self.spots.len()],
            heap: BinaryHeap::new(),
        }
    }

    /// Where one can walk to from here to begin: (stop, seconds).
    pub fn walk_to_stops(&self, from: Spot, near: &mut Vec<(usize, u32)>) {
        self.grid.near(from, self.rules.to_metro_m.max(self.rules.to_bus_m), near);
        near.retain(|&(s, d)| d <= if s < self.stations { self.rules.to_metro_m } else { self.rules.to_bus_m });
        for n in near.iter_mut() {
            n.1 = n.1 * self.rules.walk_s_per_km / 1000;
        }
    }

    /// Cheapest way to the street at every stop. `starts` are stops with what it took to get there.
    /// `wanted`: stops that matter, None for all; the rest may come out as impossible or too dear.
    pub fn spread<'a>(
        &self,
        starts: &[(usize, Reach)],
        period: usize,
        metro: bool,
        wanted: Option<&[usize]>,
        w: &'a mut Workspace,
    ) -> &'a [Reach] {
        let rules = &self.rules;
        w.best.fill(Reach::NEVER);
        w.riding.fill(u32::MAX);
        w.heap.clear();
        w.wanted.fill(false);
        let mut left = 0;
        for &s in wanted.unwrap_or(&[]) {
            left += usize::from(!std::mem::replace(&mut w.wanted[s], true));
        }
        for &(s, r) in starts {
            if r.cost < w.best[s].cost {
                w.best[s] = r;
                w.heap.push(Reverse((r.cost, s)));
            }
        }
        let streets = self.spots.len();
        while let Some(Reverse((cost, node))) = w.heap.pop() {
            let here = w.best[node];
            if cost > here.cost {
                continue;
            }
            if node < streets && std::mem::take(&mut w.wanted[node]) {
                left -= 1;
                if left == 0 {
                    break;
                }
            }
            let mut offer = |best: &mut [Reach], to: usize, r: Reach| {
                if r.cost < best[to].cost {
                    best[to] = r;
                    w.heap.push(Reverse((r.cost, to)));
                }
            };
            let (stop, platform) = if node < streets {
                (node, None)
            } else {
                (self.platforms[node - streets].0, Some(self.platforms[node - streets]))
            };
            for &(p, i) in &self.calls[stop] {
                let (p, i) = (p as usize, i as usize);
                let pattern = &self.patterns[p];
                if pattern.platform != platform.map(|x| x.1) || pattern.headway[period] == 0 {
                    continue;
                }
                let wait = (pattern.headway[period] / 2).min(rules.longest_wait_s);
                let mut on = here;
                on.cost += wait * rules.wait / 100 + rules.change_s;
                on.time += wait;
                on.wait += wait;
                on.rides += 1;
                if platform.is_none() {
                    on.buses += 1;
                } else if on.metro.is_none() {
                    on.metro = Some((stop as u16, stop as u16));
                }
                for k in i + 1..pattern.stops.len() {
                    let seconds = pattern.seconds[period][k - 1];
                    on.cost += seconds;
                    on.time += seconds;
                    let riding = &mut w.riding[self.first_leg[p] + k];
                    if on.cost >= *riding {
                        break; // Somebody on the same line got here for less.
                    }
                    *riding = on.cost;
                    let to = pattern.stops[k];
                    if let (Some(line), Some((_, last))) = (pattern.platform, on.metro.as_mut()) {
                        on.metro_m += metres(self.spots[pattern.stops[k - 1]], self.spots[to]);
                        *last = to as u16;
                        let at = self.platforms.binary_search(&(to, line)).expect("listed when built");
                        offer(&mut w.best, streets + at, on);
                    } else {
                        offer(&mut w.best, to, on);
                    }
                }
            }
            match platform {
                Some(_) => {
                    for &(q, s) in &self.changes[node - streets] {
                        offer(&mut w.best, streets + q, here.walked(s, rules));
                    }
                    offer(&mut w.best, stop, here.walked(rules.entrance_s, rules));
                }
                None => {
                    for &(q, s) in &self.walks[node] {
                        offer(&mut w.best, q, here.walked(s, rules));
                    }
                    if metro && stop < self.stations {
                        for &q in &self.of_station[stop] {
                            offer(&mut w.best, streets + q, here.walked(rules.entrance_s, rules));
                        }
                    }
                }
            }
        }
        &w.best[..streets]
    }
}

impl Reach {
    pub fn start(walk_s: u32, rules: &Rules) -> Reach {
        Reach { cost: 0, time: 0, walk: 0, wait: 0, rides: 0, buses: 0, metro_m: 0, metro: None }.walked(walk_s, rules)
    }
}
