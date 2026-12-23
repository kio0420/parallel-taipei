use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::rc::Rc;

use crate::Ms;

pub type StationId = usize;
/// Where trains of one line stop at one station, both directions together.
pub type PlatformId = usize;
pub type LineId = usize;
pub type RouteId = usize;
pub type TrainId = usize;
pub type PassengerId = usize;

/// Passengers look at the timetable again this often.
const PERIOD: Ms = 15 * 60 * 1000;
const NEVER: Cost = Cost { felt: Ms::MAX / 4, time: Ms::MAX / 4 };

/// People choose by how long a trip feels: the time it takes plus a fixed cost for each change.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Cost {
    felt: Ms,
    time: Ms,
}

impl Cost {
    fn plus(self, time: Ms) -> Cost {
        Cost { felt: self.felt + time, time: self.time + time }.min(NEVER)
    }

    fn change(self, cost: Ms) -> Cost {
        Cost { felt: self.felt + cost, ..self }.min(NEVER)
    }

    fn possible(self) -> bool {
        self.felt < NEVER.felt
    }
}

/// One direction of a service.
#[derive(Clone, Debug)]
pub struct Route {
    pub line: LineId,
    pub stops: Vec<PlatformId>,
    /// Time between consecutive stops.
    pub run: Vec<Ms>,
    /// Time standing at each stop.
    pub dwell: Vec<Ms>,
    pub capacity: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct Train {
    pub route: RouteId,
    /// Arrival at the first stop.
    pub start: Ms,
}

/// A way to change trains, usable in both directions. `from == to` sets the time to change on
/// one platform, which is otherwise zero.
#[derive(Clone, Copy, Debug)]
pub struct Walk {
    pub from: PlatformId,
    pub to: PlatformId,
    pub time: Ms,
}

#[derive(Clone, Copy, Debug)]
pub struct Passenger {
    pub enter: Ms,
    pub origin: StationId,
    pub dest: StationId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closed {
    /// No train of the line leaves a stop. Trains under way run on to the next stop.
    Line(LineId),
    /// Trains pass without stopping and the station is cleared.
    Station(StationId),
}

/// Closed from `from` until just before `until`. Nobody is told beforehand, nor for how long.
#[derive(Clone, Copy, Debug)]
pub struct RailClosure {
    pub what: Closed,
    pub from: Ms,
    pub until: Ms,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Enter(StationId),
    /// On the platform, waiting for a train.
    Wait(PlatformId),
    /// Walking to another platform.
    Change(PlatformId),
    Board(TrainId),
    /// Wanted this train, but it was full.
    LeftBehind(TrainId),
    Alight(PlatformId),
    Exit(StationId),
    /// No way left to the destination by rail; leaves the system here.
    GiveUp(StationId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RailRecord {
    pub time: Ms,
    pub passenger: PassengerId,
    pub step: Step,
}

pub struct Rail {
    station: Vec<StationId>,
    stations: usize,
    platforms_of: Vec<Vec<PlatformId>>,
    gate: Ms,
    change_cost: Ms,
    walks: Vec<Vec<(PlatformId, Ms)>>,
    routes: Vec<Route>,
    trains: Vec<Train>,
    /// Per route and stop: departure after the start of the train.
    leaves: Vec<Vec<Ms>>,
    /// Per route: train starts in order.
    starts: Vec<Vec<Ms>>,
    /// Per platform: the routes and stop numbers where one can board.
    calls: Vec<Vec<(RouteId, usize)>>,
}

impl Rail {
    /// `station[p]` is the station of platform `p`; `gate` is the walk between a gate and any
    /// platform; `change_cost` is how much extra travel time people accept to avoid a change.
    pub fn new(
        station: Vec<StationId>,
        gate: Ms,
        change_cost: Ms,
        walks: &[Walk],
        routes: Vec<Route>,
        trains: Vec<Train>,
    ) -> Result<Rail, String> {
        let n = station.len();
        let stations = station.iter().max().map_or(0, |s| s + 1);
        let mut platforms_of = vec![Vec::new(); stations];
        for (p, &s) in station.iter().enumerate() {
            platforms_of[s].push(p);
        }
        let mut near: Vec<Vec<(PlatformId, Ms)>> = (0..n).map(|p| vec![(p, 0)]).collect();
        for w in walks {
            if w.from >= n || w.to >= n {
                return Err(format!("walk {}-{}: no such platform", w.from, w.to));
            }
            if w.from == w.to {
                near[w.from][0].1 = w.time;
            } else if w.time == 0 {
                return Err(format!("walk {}-{} takes no time", w.from, w.to));
            } else {
                near[w.from].push((w.to, w.time));
                near[w.to].push((w.from, w.time));
            }
        }
        let mut leaves = Vec::new();
        let mut calls = vec![Vec::new(); n];
        for (r, route) in routes.iter().enumerate() {
            let k = route.stops.len();
            if k < 2 || route.run.len() != k - 1 || route.dwell.len() != k || route.capacity == 0 {
                return Err(format!("route {r}: times do not fit its stops, or no capacity"));
            }
            if route.stops.iter().any(|&p| p >= n) || route.run.contains(&0) {
                return Err(format!("route {r}: unknown platform or a run of no time"));
            }
            let mut at = 0;
            let mut out = Vec::new();
            for i in 0..k {
                at += route.dwell[i];
                out.push(at);
                if i + 1 < k {
                    at += route.run[i];
                    calls[route.stops[i]].push((r, i));
                }
            }
            leaves.push(out);
        }
        let mut starts = vec![Vec::new(); routes.len()];
        for t in &trains {
            starts.get_mut(t.route).ok_or("train on an unknown route")?.push(t.start);
        }
        starts.iter_mut().for_each(|s| s.sort_unstable());
        Ok(Rail { station, stations, platforms_of, gate, change_cost, walks: near, routes, trains, leaves, starts, calls })
    }

    pub fn routes(&self) -> &[Route] {
        &self.routes
    }

    pub fn trains(&self) -> &[Train] {
        &self.trains
    }

    /// When a train leaves its stop number `i`.
    pub fn departure(&self, t: TrainId, i: usize) -> Ms {
        self.trains[t].start + self.leaves[self.trains[t].route][i]
    }

    pub fn station_of(&self, p: PlatformId) -> StationId {
        self.station[p]
    }

    /// Expected time from the gates of every station to those of `dest`, setting out at `at` with
    /// everything open and no train full.
    pub fn expected(&self, dest: StationId, at: Ms) -> Vec<Option<Ms>> {
        let plan = self.plan(dest, at / PERIOD * PERIOD, &[]);
        let from = |s| if s == dest { Some(2 * self.gate) } else { plan.best_entry(self, s).map(|(_, c)| c.time) };
        (0..self.stations).map(from).collect()
    }

    /// Typical time between trains of a route at a stop from `now` on; None after the last one.
    fn headway(&self, r: RouteId, i: usize, now: Ms) -> Option<Ms> {
        let (starts, lag) = (&self.starts[r], self.leaves[r][i]);
        let k = starts.partition_point(|&s| s + lag < now);
        let next = starts.get(k)?;
        let gap = match (starts.get(k + 1), k.checked_sub(1)) {
            (Some(after), _) => after - next,
            (None, Some(before)) => next - starts[before],
            (None, None) => 0,
        };
        // Before the first train the wait is known, so count all of it.
        let wait = next + lag - now;
        Some(if wait > gap { 2 * wait } else { gap }.max(1))
    }

    /// Best way to `dest` from everywhere, by expected cost (Spiess and Florian 1989): on a
    /// platform take whichever comes first of the trains worth taking.
    fn plan(&self, dest: StationId, now: Ms, closed: &[Closed]) -> Plan {
        let shut = |s: StationId| closed.contains(&Closed::Station(s));
        let mut wait = vec![NEVER; self.station.len()];
        let mut ride: Vec<Vec<Cost>> = self.routes.iter().map(|r| vec![NEVER; r.stops.len()]).collect();
        let options: Vec<Vec<(RouteId, usize, Ms)>> = (0..self.station.len())
            .map(|p| {
                let open =
                    |&&(r, _): &&(RouteId, usize)| !shut(self.station[p]) && !closed.contains(&Closed::Line(self.routes[r].line));
                self.calls[p].iter().filter(open).filter_map(|&(r, i)| Some((r, i, self.headway(r, i, now)?))).collect()
            })
            .collect();
        loop {
            let off: Vec<Cost> = (0..wait.len())
                .map(|p| if shut(self.station[p]) || shut(dest) { NEVER } else { self.alight(dest, p, &wait) })
                .collect();
            for (r, route) in self.routes.iter().enumerate() {
                for i in (0..route.run.len()).rev() {
                    let stay = ride[r][i + 1].plus(route.dwell[i + 1]);
                    ride[r][i] = off[route.stops[i + 1]].min(stay).plus(route.run[i]);
                }
            }
            let mut better = false;
            for (p, choices) in options.iter().enumerate() {
                let mut by_cost: Vec<(Cost, Ms)> =
                    choices.iter().map(|&(r, i, h)| (ride[r][i], h)).filter(|c| c.0.possible()).collect();
                by_cost.sort_unstable();
                // Frequencies in trains per 1000 hours keep the sums in whole numbers.
                let (mut often, mut felt, mut time, mut total) = (0u128, 0u128, 0u128, NEVER);
                for (cost, h) in by_cost {
                    if cost.felt >= total.felt {
                        break;
                    }
                    let f = (3_600_000_000 / h as u128).max(1);
                    often += f;
                    felt += f * cost.felt as u128;
                    time += f * cost.time as u128;
                    let mean = |sum: u128| ((1_800_000_000 + sum) / often) as Ms;
                    total = Cost { felt: mean(felt), time: mean(time) };
                }
                if total.felt < wait[p].felt {
                    wait[p] = total;
                    better = true;
                }
            }
            if !better {
                return Plan { off, ride, wait };
            }
        }
    }

    /// Cost still to come after getting off at `p`.
    fn alight(&self, dest: StationId, p: PlatformId, wait: &[Cost]) -> Cost {
        if self.station[p] == dest {
            return Cost { felt: self.gate, time: self.gate };
        }
        self.walks[p].iter().map(|&(q, t)| wait[q].plus(t)).min().unwrap_or(NEVER).change(self.change_cost)
    }
}

struct Plan {
    /// After getting off at a platform.
    off: Vec<Cost>,
    /// From the moment a train of the route leaves the stop.
    ride: Vec<Vec<Cost>>,
    /// Standing on a platform.
    wait: Vec<Cost>,
}

impl Plan {
    fn best_entry(&self, rail: &Rail, s: StationId) -> Option<(PlatformId, Cost)> {
        let best = rail.platforms_of[s].iter().map(|&p| (self.wait[p], p)).min()?;
        best.0.possible().then_some((best.1, best.0.plus(rail.gate)))
    }
}

/// Same time: closures first, then people walking, then trains arriving, then trains leaving.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Event {
    Changed,
    Tick,
    Enter(PassengerId),
    AtPlatform(PassengerId, PlatformId),
    AtGate(PassengerId),
    Arrive(TrainId, usize),
    Leave(TrainId, usize),
}

struct Sim<'a, F: FnMut(RailRecord)> {
    rail: &'a Rail,
    people: &'a [Passenger],
    closures: &'a [RailClosure],
    log: F,
    now: Ms,
    events: BinaryHeap<Reverse<(Ms, Event)>>,
    waiting: Vec<Vec<PassengerId>>,
    aboard: Vec<Vec<PassengerId>>,
    closed: Vec<Closed>,
    plans: HashMap<StationId, Rc<Plan>>,
}

/// Runs the day and reports every step of every passenger to `log`, in order of time.
pub fn simulate_rail(
    rail: &Rail,
    people: &[Passenger],
    closures: &[RailClosure],
    log: impl FnMut(RailRecord),
) -> Result<(), String> {
    if let Some(i) = people.iter().position(|p| p.origin >= rail.stations || p.dest >= rail.stations) {
        return Err(format!("passenger {i}: no such station"));
    }
    let mut sim = Sim {
        rail,
        people,
        closures,
        log,
        now: 0,
        events: BinaryHeap::with_capacity(people.len() + rail.trains.len()),
        waiting: vec![Vec::new(); rail.station.len()],
        aboard: vec![Vec::new(); rail.trains.len()],
        closed: Vec::new(),
        plans: HashMap::new(),
    };
    for (i, p) in people.iter().enumerate() {
        sim.at(p.enter, Event::Enter(i));
    }
    for (t, train) in rail.trains.iter().enumerate() {
        sim.at(train.start, Event::Arrive(t, 0));
    }
    for c in closures {
        sim.at(c.from, Event::Changed);
        sim.at(c.until, Event::Changed);
    }
    sim.at(0, Event::Tick);
    while let Some(Reverse((time, event))) = sim.events.pop() {
        sim.now = time;
        sim.handle(event);
    }
    Ok(())
}

impl<F: FnMut(RailRecord)> Sim<'_, F> {
    fn at(&mut self, time: Ms, event: Event) {
        self.events.push(Reverse((time, event)));
    }

    fn note(&mut self, passenger: PassengerId, step: Step) {
        (self.log)(RailRecord { time: self.now, passenger, step });
    }

    fn plan(&mut self, who: PassengerId) -> Rc<Plan> {
        let dest = self.people[who].dest;
        let (rail, now, closed) = (self.rail, self.now / PERIOD * PERIOD, &self.closed);
        self.plans.entry(dest).or_insert_with(|| Rc::new(rail.plan(dest, now, closed))).clone()
    }

    fn handle(&mut self, event: Event) {
        let rail = self.rail;
        match event {
            Event::Changed => {
                let now = self.now;
                self.closed = self.closures.iter().filter(|c| c.from <= now && now < c.until).map(|c| c.what).collect();
                self.look_again();
            }
            Event::Tick => {
                self.look_again();
                // Nothing left to happen: everybody waiting has just given up or never will be served.
                if !self.events.is_empty() || self.waiting.iter().any(|w| !w.is_empty()) {
                    self.at(self.now + PERIOD, Event::Tick);
                }
            }
            Event::Enter(who) => {
                let p = self.people[who];
                if self.closed.contains(&Closed::Station(p.origin)) {
                    return self.note(who, Step::GiveUp(p.origin));
                }
                if p.origin == p.dest {
                    self.note(who, Step::Enter(p.origin));
                    return self.at(self.now + 2 * rail.gate, Event::AtGate(who));
                }
                match self.plan(who).best_entry(rail, p.origin) {
                    Some((platform, _)) => {
                        self.note(who, Step::Enter(p.origin));
                        self.at(self.now + rail.gate, Event::AtPlatform(who, platform));
                    }
                    None => self.note(who, Step::GiveUp(p.origin)),
                }
            }
            Event::AtPlatform(who, p) => {
                self.note(who, Step::Wait(p));
                if self.settle(who, p) {
                    self.waiting[p].push(who);
                }
            }
            Event::AtGate(who) => self.note(who, Step::Exit(self.people[who].dest)),
            Event::Arrive(t, i) => {
                let route = &rail.routes[rail.trains[t].route];
                let p = route.stops[i];
                let all_off = i + 1 == route.stops.len() || self.closed.contains(&Closed::Line(route.line));
                self.unload(t, i, all_off);
                if i + 1 < route.stops.len() {
                    self.at(self.now + route.dwell[i], Event::Leave(t, i));
                }
                debug_assert!(!all_off || self.aboard[t].is_empty(), "train {t} still carries people at platform {p}");
            }
            Event::Leave(t, i) => {
                let route = &rail.routes[rail.trains[t].route];
                if self.closed.contains(&Closed::Line(route.line)) {
                    self.unload(t, i, true);
                } else {
                    // Nobody is waiting at a closed station.
                    self.load(t, i);
                }
                self.at(self.now + route.run[i], Event::Arrive(t, i + 1));
            }
        }
    }

    fn unload(&mut self, t: TrainId, i: usize, all_off: bool) {
        let r = self.rail.trains[t].route;
        let p = self.rail.routes[r].stops[i];
        let shut = self.closed.contains(&Closed::Station(self.rail.station[p]));
        for who in std::mem::take(&mut self.aboard[t]) {
            let leave = all_off
                || !shut && {
                    let plan = self.plan(who);
                    let stay = plan.ride[r][i].plus(self.rail.routes[r].dwell[i]);
                    // With no way left at all, get off here rather than ride to the end of the line.
                    plan.off[p].felt < stay.felt || !stay.possible()
                };
            if leave {
                self.note(who, Step::Alight(p));
                self.go_on(who, p);
            } else {
                self.aboard[t].push(who);
            }
        }
    }

    /// Just off a train: to the gate, to another train, or out of the system.
    fn go_on(&mut self, who: PassengerId, p: PlatformId) {
        let rail = self.rail;
        if rail.station[p] == self.people[who].dest {
            return self.at(self.now + rail.gate, Event::AtGate(who));
        }
        let plan = self.plan(who);
        match rail.walks[p].iter().map(|&(q, t)| (plan.wait[q].plus(t), q, t)).min() {
            Some((total, q, t)) if total.possible() => {
                self.note(who, Step::Change(q));
                self.at(self.now + t, Event::AtPlatform(who, q));
            }
            _ => self.note(who, Step::GiveUp(rail.station[p])),
        }
    }

    /// True if waiting here is still the best choice. Otherwise sends the passenger elsewhere.
    fn settle(&mut self, who: PassengerId, p: PlatformId) -> bool {
        let plan = self.plan(who);
        let elsewhere = self.rail.walks[p][1..].iter().map(|&(q, t)| plan.wait[q].plus(t)).min().unwrap_or(NEVER);
        let stay = plan.wait[p].possible() && plan.wait[p].felt <= elsewhere.felt;
        if !stay {
            self.go_on(who, p);
        }
        stay
    }

    fn look_again(&mut self) {
        self.plans.clear();
        for p in 0..self.waiting.len() {
            for who in std::mem::take(&mut self.waiting[p]) {
                if self.settle(who, p) {
                    self.waiting[p].push(who);
                }
            }
        }
    }

    /// First come, first served, among those for whom this train is worth taking.
    fn load(&mut self, t: TrainId, i: usize) {
        let r = self.rail.trains[t].route;
        let route = &self.rail.routes[r];
        let p = route.stops[i];
        for who in std::mem::take(&mut self.waiting[p]) {
            let plan = self.plan(who);
            if plan.ride[r][i].felt > plan.wait[p].felt {
                self.waiting[p].push(who);
            } else if self.aboard[t].len() < route.capacity {
                self.aboard[t].push(who);
                self.note(who, Step::Board(t));
            } else {
                self.waiting[p].push(who);
                self.note(who, Step::LeftBehind(t));
            }
        }
    }
}
