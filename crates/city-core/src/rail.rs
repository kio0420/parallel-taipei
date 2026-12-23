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
/// Nobody plans on a bus that leaves later than this, or that set out longer ago than this.
const AHEAD: Ms = 2 * 3_600_000;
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
/// People count on a closed line until `told`; a closed station speaks for itself.
#[derive(Clone, Copy, Debug)]
pub struct RailClosure {
    pub what: Closed,
    pub from: Ms,
    pub until: Ms,
    pub told: Ms,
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
    /// A closure makes the trip longer than this passenger puts up with. From here on they also
    /// look at buses and walking.
    Disturbed(StationId),
    /// Nothing gets them there in reasonable time: stays here in case that changes.
    Hold(StationId),
    /// No way left to the destination, or out of patience; leaves the system here.
    GiveUp(StationId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RailRecord {
    pub time: Ms,
    pub passenger: PassengerId,
    pub step: Step,
}

/// One end of a walk along the street.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// Outside the gates of a station.
    Station(StationId),
    /// A bus stop.
    Place(usize),
}

/// What there is besides the metro. Only passengers disturbed by a closure use it: everybody
/// else was counted on the metro on a normal day, so they are known to prefer it.
#[derive(Clone, Debug, Default)]
pub struct Streets {
    /// Bus stops are numbered from 0 and become stations after those of the metro.
    pub places: usize,
    /// Usable in both directions.
    pub walks: Vec<(Spot, Spot, Ms)>,
    /// Buses. `stops` are places; `line` must differ from the lines of the metro.
    pub routes: Vec<Route>,
    /// `route` counts from the first bus route.
    pub buses: Vec<Train>,
    /// A bus, the one it goes on as, and the rest in between: a late bus sets out late again.
    pub turns: Vec<(TrainId, TrainId, Ms)>,
    /// Added to the stop of a bus for each passenger getting on or off.
    pub per_person: Ms,
    /// A trip has to become this much longer before people look for something else.
    pub bother: Ms,
    /// People do not set out on a way that brings them there later than this after normal. Once
    /// under way they go on as long as the rest takes no longer than this.
    pub extra: Ms,
    /// How long people hold on, or stand at a stop where full buses pass, before they
    /// walk or give up.
    pub patience: Ms,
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
    /// Per platform: the rides that end there, as numbers in `rides`.
    visits: Vec<Vec<u32>>,
    /// Every ride from one stop to the next, numbered by the stop it leaves; see `offset`.
    rides: Vec<Ride>,
    /// Where the stops of each route begin in a list of all stops of all routes.
    offset: Vec<usize>,
    /// Platforms and routes from these numbers on belong to the streets.
    metro_platforms: usize,
    metro_routes: usize,
    /// Per metro station: the place outside its gates. Empty without streets.
    street: Vec<PlatformId>,
    /// As `walks`, with those along the street.
    far: Vec<Vec<(PlatformId, Ms)>>,
    bother: Ms,
    extra: Ms,
    patience: Ms,
    per_person: Ms,
    /// Per train: the one it goes on as.
    next: Vec<Option<(TrainId, Ms)>>,
    /// Per train: whether another one goes on as this one.
    follows: Vec<bool>,
}

#[derive(Clone, Copy)]
struct Ride {
    from: u32,
    run: u32,
    /// Standing before it, plus the ride before; 0 at the first stop.
    before: u32,
}

/// What runs at some moment.
struct Options {
    /// Per route and stop, see `Rail::offset`: trains per 1000 hours, 0 if one cannot board.
    often: Vec<u64>,
    /// Per route and stop: whether anybody might be aboard or board.
    active: Vec<bool>,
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
        let mut rail = Rail {
            station,
            stations,
            platforms_of,
            gate,
            change_cost,
            walks: near,
            routes: Vec::new(),
            trains: Vec::new(),
            leaves: Vec::new(),
            starts: Vec::new(),
            visits: vec![Vec::new(); n],
            rides: Vec::new(),
            offset: vec![0],
            metro_platforms: n,
            metro_routes: routes.len(),
            street: Vec::new(),
            far: Vec::new(),
            bother: 0,
            extra: 0,
            patience: 0,
            per_person: 0,
            next: Vec::new(),
            follows: Vec::new(),
        };
        rail.add(routes, trains)?;
        Ok(rail)
    }

    fn add(&mut self, routes: Vec<Route>, trains: Vec<Train>) -> Result<(), String> {
        let n = self.station.len();
        for route in routes {
            let (r, k) = (self.routes.len(), route.stops.len());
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
                    self.visits[route.stops[i + 1]].push((self.offset[r] + i) as u32);
                }
            }
            for i in 0..k {
                let small = |t: Ms| u32::try_from(t).map_err(|_| format!("route {r}: a time is too long"));
                let before = if i > 0 { small(route.dwell[i] + route.run[i - 1])? } else { 0 };
                let run = route.run.get(i).map_or(Ok(0), |&t| small(t))?;
                self.rides.push(Ride { from: route.stops[i] as u32, run, before });
            }
            self.leaves.push(out);
            self.starts.push(Vec::new());
            self.offset.push(self.offset[r] + k);
            self.routes.push(route);
        }
        for t in &trains {
            self.starts.get_mut(t.route).ok_or("train on an unknown route")?.push(t.start);
        }
        self.starts.iter_mut().for_each(|s| s.sort_unstable());
        self.trains.extend(trains);
        self.next.resize(self.trains.len(), None);
        self.follows.resize(self.trains.len(), false);
        Ok(())
    }

    /// Adds buses and walking for passengers whose trip a closure spoils.
    pub fn with_streets(mut self, streets: Streets) -> Result<Rail, String> {
        let (n, stations) = (self.station.len(), self.stations);
        self.street = (n..n + stations).collect();
        self.station.extend(0..stations);
        self.station.extend(stations..stations + streets.places);
        let total = self.station.len();
        self.far = std::mem::take(&mut self.walks);
        self.walks = self.far.clone();
        self.far.extend((n..total).map(|p| vec![(p, 0)]));
        self.visits.resize(total, Vec::new());
        for s in 0..stations {
            let ways: Vec<_> = self.platforms_of[s].iter().map(|&p| (p, self.gate)).collect();
            self.far[n + s].extend(ways);
        }
        for (from, to, time) in streets.walks {
            // Each end of a walk: out on the street, and on the platforms behind the gates.
            let ends = |spot: Spot| -> Result<Vec<(PlatformId, Ms)>, String> {
                match spot {
                    Spot::Station(s) if s < stations => {
                        let inside = self.platforms_of[s].iter().map(|&p| (p, self.gate));
                        Ok(inside.chain([(n + s, 0)]).collect())
                    }
                    Spot::Place(b) if b < streets.places => Ok(vec![(n + stations + b, 0)]),
                    _ => Err(format!("walk from or to {spot:?}: no such place")),
                }
            };
            if time == 0 || from == to {
                return Err(format!("walk {from:?}-{to:?} takes no time"));
            }
            for (a, t) in ends(from)? {
                for (b, u) in ends(to)? {
                    self.far[a].push((b, t + time + u));
                    self.far[b].push((a, t + time + u));
                }
            }
        }
        let first = n + stations;
        let mut routes = streets.routes;
        for r in &mut routes {
            r.stops.iter_mut().for_each(|p| *p += first);
        }
        let buses = streets.buses.into_iter().map(|t| Train { route: t.route + self.metro_routes, ..t }).collect();
        let trains = self.trains.len();
        self.add(routes, buses)?;
        for (a, b, rest) in streets.turns {
            let (a, b) = (a + trains, b + trains);
            // In order of number, so that no bus waits for itself.
            if a >= b || b >= self.trains.len() || self.next[a].is_some() || self.follows[b] {
                return Err(format!("bus {} cannot go on as bus {}", a - trains, b - trains));
            }
            self.next[a] = Some((b, rest));
            self.follows[b] = true;
        }
        self.per_person = streets.per_person;
        (self.bother, self.extra, self.patience) = (streets.bother, streets.extra, streets.patience);
        Ok(self)
    }

    /// Whether a route is a bus.
    pub fn is_bus(&self, r: RouteId) -> bool {
        r >= self.metro_routes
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
        let plan = self.plan(dest, &self.options(at / PERIOD * PERIOD, &[], false, false), &[], false);
        let from = |s| if s == dest { Some(2 * self.gate) } else { plan.best_entry(self, s).map(|(_, c)| c.time) };
        (0..self.platforms_of.len()).map(from).collect()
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

    fn options(&self, now: Ms, closed: &[Closed], full: bool, no_bus: bool) -> Options {
        let routes = if full { self.routes.len() } else { self.metro_routes };
        let mut often = vec![0; self.offset[routes]];
        let mut active = vec![true; often.len()];
        for (r, route) in self.routes[..routes].iter().enumerate() {
            if self.is_bus(r) {
                let k = self.starts[r].partition_point(|&s| s + 2 * AHEAD < now);
                if self.starts[r].get(k).is_none_or(|&s| s >= now + AHEAD) || no_bus {
                    active[self.offset[r]..self.offset[r + 1]].fill(false);
                    continue;
                }
            }
            if closed.contains(&Closed::Line(route.line)) {
                continue;
            }
            for i in 0..route.run.len() {
                let p = route.stops[i];
                if p < self.metro_platforms && closed.contains(&Closed::Station(self.station[p])) {
                    continue;
                }
                let gap = self.headway(r, i, now).filter(|&h| !self.is_bus(r) || h < 2 * AHEAD);
                often[self.offset[r] + i] = gap.map_or(0, |h| (3_600_000_000 / h).max(1));
            }
        }
        Options { often, active }
    }

    /// Best way to `dest` from everywhere, by expected cost (Spiess and Florian 1989). `full`
    /// counts buses and walking. Works backwards from the cheapest cost up, so that nearly everything
    /// is worked out once.
    fn plan(&self, dest: StationId, options: &Options, closed: &[Closed], full: bool) -> Plan {
        let shut: Vec<StationId> =
            closed.iter().filter_map(|c| if let Closed::Station(s) = c { Some(*s) } else { None }).collect();
        let is_shut = |p: PlatformId| p < self.metro_platforms && shut.contains(&self.station[p]);
        let walks = if full { &self.far } else { &self.walks };
        let platforms = if full { self.station.len() } else { self.metro_platforms };
        let mut wait = vec![NEVER; platforms];
        let mut ride = vec![NEVER; options.often.len()];
        let mut off = vec![NEVER; platforms];
        // Costs still to be passed on. An entry that has been bettered since is skipped.
        let mut todo = Queue::new();
        for &p in &self.platforms_of[dest] {
            if !is_shut(p) {
                off[p] = Cost { felt: self.gate, time: self.gate };
                todo.push(off[p], Label::Off(p));
            }
        }
        if full {
            for &(p, t) in &self.far[self.street[dest]][1..] {
                let on_foot = Cost { felt: t, time: t };
                if !is_shut(p) && on_foot < off[p] {
                    off[p] = on_foot;
                    todo.push(on_foot, Label::Off(p));
                }
            }
        }
        // Per platform, over the rides worth waiting for: how often, and that times their cost.
        let mut sums = vec![(0u128, 0u128, 0u128); platforms];
        while let Some((cost, label)) = todo.pop() {
            match label {
                Label::Off(p) if cost == off[p] => {
                    for &k in &self.visits[p] {
                        let k = k as usize;
                        if k < ride.len() && options.active[k] {
                            let better = cost.plus(self.rides[k].run as Ms);
                            if better < ride[k] {
                                ride[k] = better;
                                todo.push(better, Label::Ride(k));
                            }
                        }
                    }
                }
                Label::Ride(k) if cost == ride[k] => {
                    let Ride { from, before, .. } = self.rides[k];
                    if before > 0 {
                        let longer = cost.plus(before as Ms);
                        if longer < ride[k - 1] {
                            ride[k - 1] = longer;
                            todo.push(longer, Label::Ride(k - 1));
                        }
                    }
                    // Spiess and Florian: cheapest first, as long as a ride shortens the wait.
                    let (p, f) = (from as usize, options.often[k] as u128);
                    if f > 0 && cost.felt < wait[p].felt {
                        let (often, felt, time) = &mut sums[p];
                        *often += f;
                        *felt += f * cost.felt as u128;
                        *time += f * cost.time as u128;
                        let mean = |sum: u128| ((1_800_000_000 + sum) / *often) as Ms;
                        wait[p] = Cost { felt: mean(*felt), time: mean(*time) };
                        todo.push(wait[p], Label::Wait(p));
                    }
                }
                Label::Wait(q) if cost == wait[q] => {
                    for &(p, t) in &walks[q] {
                        let cost = cost.plus(t).change(self.change_cost);
                        if !is_shut(p) && cost < off[p] {
                            off[p] = cost;
                            todo.push(cost, Label::Off(p));
                        }
                    }
                }
                _ => {}
            }
        }
        Plan { off, ride, wait, full }
    }
}

/// What a cost in `Rail::plan` is for: a platform after getting off, a ride, waiting at a platform.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Label {
    Off(PlatformId),
    /// Number in `Rail::rides`.
    Ride(usize),
    Wait(PlatformId),
}

/// Gives back costs in order. Nothing pushed is cheaper than what was last popped, so costs can
/// wait unsorted in buckets of one second until it is their turn: much faster than one big heap.
struct Queue {
    /// Per bucket: the last entry put in it, plus one.
    last: Vec<u32>,
    /// And the entry of the same bucket put in before.
    entries: Vec<(Cost, Label, u32)>,
    bucket: usize,
    current: BinaryHeap<Reverse<(Cost, Label)>>,
}

impl Queue {
    /// Dearer costs than this many seconds share the last bucket.
    const BUCKETS: usize = 6 * 3600;

    fn new() -> Queue {
        Queue { last: vec![0; Queue::BUCKETS], entries: Vec::new(), bucket: 0, current: BinaryHeap::new() }
    }

    fn push(&mut self, cost: Cost, label: Label) {
        let bucket = (cost.felt as usize / 1000).min(Queue::BUCKETS - 1);
        if bucket <= self.bucket {
            return self.current.push(Reverse((cost, label)));
        }
        self.entries.push((cost, label, self.last[bucket]));
        self.last[bucket] = self.entries.len() as u32;
    }

    fn pop(&mut self) -> Option<(Cost, Label)> {
        while self.current.is_empty() && self.bucket + 1 < Queue::BUCKETS {
            self.bucket += 1;
            let mut next = self.last[self.bucket];
            while next > 0 {
                let (cost, label, before) = self.entries[next as usize - 1];
                self.current.push(Reverse((cost, label)));
                next = before;
            }
        }
        self.current.pop().map(|Reverse(x)| x)
    }
}

struct Plan {
    /// After getting off at a platform.
    off: Vec<Cost>,
    /// From the moment a train leaves a stop; see `Rail::offset`.
    ride: Vec<Cost>,
    /// Standing on a platform.
    wait: Vec<Cost>,
    full: bool,
}

impl Plan {
    fn best_entry(&self, rail: &Rail, s: StationId) -> Option<(PlatformId, Cost)> {
        let best = rail.platforms_of[s].iter().map(|&p| (self.wait[p], p)).min()?;
        best.0.possible().then_some((best.1, best.0.plus(rail.gate)))
    }

    /// Best next platform on foot from `p`, `p` itself included, and the time to get there.
    fn next(&self, rail: &Rail, dest: StationId, p: PlatformId, skip: usize) -> (Cost, PlatformId, Ms) {
        let walks = if self.full { &rail.far } else { &rail.walks };
        let there = |q| if self.full && q == rail.street[dest] { Cost { felt: 0, time: 0 } } else { self.wait[q] };
        walks[p][skip..].iter().map(|&(q, t)| (there(q).plus(t), q, t)).min().unwrap_or((NEVER, p, 0))
    }

    /// Aboard a train standing at its stop `i`: getting off, and staying on.
    fn aboard(&self, rail: &Rail, r: RouteId, i: usize) -> (Cost, Cost) {
        let route = &rail.routes[r];
        (self.off[route.stops[i]], self.ride[rail.offset[r] + i].plus(route.dwell[i]))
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
    OutOfPatience(PassengerId),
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
    /// Those of `closed` that people know about.
    known: Vec<Closed>,
    plans: HashMap<(StationId, View), Rc<Plan>>,
    options: HashMap<View, Rc<Options>>,
    disturbed: Vec<Option<Detour>>,
    held: Vec<Option<PlatformId>>,
    holding: Vec<PassengerId>,
    /// Since when each passenger has stood where they are.
    since: Vec<Ms>,
}

/// What a disturbed passenger has in mind.
#[derive(Clone, Copy)]
struct Detour {
    /// Latest arrival worth setting out for.
    due: Ms,
    /// Until when they hold on, once they have started to.
    until: Option<Ms>,
    under_way: bool,
    /// Has seen enough full buses: only the metro and walking are left.
    no_bus: bool,
}

/// What a plan counts on.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum View {
    /// The metro as it runs now.
    Metro,
    /// The metro with nothing closed, to tell how much a closure matters.
    Normal,
    /// Metro, buses and walking.
    All,
    /// Metro and walking.
    NoBus,
}

#[derive(Clone, Copy)]
enum Where {
    Outside(StationId),
    On(PlatformId),
    /// At a stop of a route.
    Aboard(RouteId, usize),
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
        known: Vec::new(),
        plans: HashMap::new(),
        options: HashMap::new(),
        disturbed: vec![None; people.len()],
        held: vec![None; people.len()],
        holding: Vec::new(),
        since: vec![0; people.len()],
    };
    for (i, p) in people.iter().enumerate() {
        sim.at(p.enter, Event::Enter(i));
    }
    for (t, train) in rail.trains.iter().enumerate() {
        if !rail.follows[t] {
            sim.at(train.start, Event::Arrive(t, 0));
        }
    }
    for c in closures {
        sim.at(c.from, Event::Changed);
        sim.at(c.until, Event::Changed);
        if c.from < c.told && c.told < c.until {
            sim.at(c.told, Event::Changed);
        }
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

    fn plan_for(&mut self, dest: StationId, view: View) -> Rc<Plan> {
        if let Some(plan) = self.plans.get(&(dest, view)) {
            return plan.clone();
        }
        let closed: &[Closed] = if view == View::Normal { &[] } else { &self.known };
        let full = matches!(view, View::All | View::NoBus);
        let (rail, now) = (self.rail, self.now / PERIOD * PERIOD);
        let options =
            self.options.entry(view).or_insert_with(|| Rc::new(rail.options(now, closed, full, view == View::NoBus))).clone();
        let plan = Rc::new(rail.plan(dest, &options, closed, full));
        self.plans.insert((dest, view), plan.clone());
        plan
    }

    fn plan(&mut self, who: PassengerId) -> Rc<Plan> {
        let view = match self.disturbed[who] {
            None => View::Metro,
            Some(d) if d.no_bus => View::NoBus,
            Some(_) => View::All,
        };
        self.plan_for(self.people[who].dest, view)
    }

    /// Whether a closure has spoiled the trip, now or before.
    fn is_disturbed(&mut self, who: PassengerId, place: Where) -> bool {
        if self.disturbed[who].is_some() {
            return true;
        }
        if self.known.is_empty() || self.rail.street.is_empty() {
            return false;
        }
        let (rail, dest) = (self.rail, self.people[who].dest);
        let mut cost = |view| {
            let plan = self.plan_for(dest, view);
            match place {
                Where::Outside(s) => plan.best_entry(rail, s).map_or(NEVER, |b| b.1),
                Where::On(p) => plan.next(rail, dest, p, 0).0,
                Where::Aboard(r, i) => {
                    let (off, stay) = plan.aboard(rail, r, i);
                    off.min(stay)
                }
            }
        };
        let (normal, now) = (cost(View::Normal), cost(View::Metro));
        if !normal.possible() || now.felt <= normal.felt + rail.bother {
            return false;
        }
        self.disturbed[who] =
            Some(Detour { due: self.now + normal.time + rail.extra, until: None, under_way: false, no_bus: false });
        let s = match place {
            Where::Outside(s) => s,
            Where::On(p) => rail.station[p],
            Where::Aboard(r, i) => rail.station[rail.routes[r].stops[i]],
        };
        self.note(who, Step::Disturbed(s));
        true
    }

    fn handle(&mut self, event: Event) {
        let rail = self.rail;
        match event {
            Event::Changed => {
                let now = self.now;
                self.closed = self.closures.iter().filter(|c| c.from <= now && now < c.until).map(|c| c.what).collect();
                let told =
                    |c: &&RailClosure| c.from <= now && now < c.until && (c.told <= now || matches!(c.what, Closed::Station(_)));
                self.known = self.closures.iter().filter(told).map(|c| c.what).collect();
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
                if p.origin == p.dest && !self.closed.contains(&Closed::Station(p.origin)) {
                    self.note(who, Step::Enter(p.origin));
                    return self.at(self.now + 2 * rail.gate, Event::AtGate(who));
                }
                if p.origin != p.dest && self.is_disturbed(who, Where::Outside(p.origin)) {
                    return self.find_way(who, rail.street[p.origin]);
                }
                match self.plan(who).best_entry(rail, p.origin) {
                    Some((platform, _)) if p.origin != p.dest => {
                        self.note(who, Step::Enter(p.origin));
                        self.at(self.now + rail.gate, Event::AtPlatform(who, platform));
                    }
                    _ => self.note(who, Step::GiveUp(p.origin)),
                }
            }
            Event::AtPlatform(who, p) => {
                if rail.street.get(self.people[who].dest) == Some(&p) {
                    return self.note(who, Step::Exit(self.people[who].dest));
                }
                self.note(who, Step::Wait(p));
                self.since[who] = self.now;
                if self.settle(who, p) {
                    self.waiting[p].push(who);
                }
            }
            Event::OutOfPatience(who) => {
                if let Some(p) = self.held[who].take() {
                    self.note(who, Step::GiveUp(rail.station[p]));
                }
            }
            Event::AtGate(who) => self.note(who, Step::Exit(self.people[who].dest)),
            Event::Arrive(t, i) => {
                let route = &rail.routes[rail.trains[t].route];
                let p = route.stops[i];
                let all_off = i + 1 == route.stops.len() || self.closed.contains(&Closed::Line(route.line));
                let off = self.unload(t, i, all_off);
                if i + 1 < route.stops.len() {
                    self.at(self.now + route.dwell[i] + self.delay(t, off), Event::Leave(t, i));
                } else if let Some((bus, rest)) = rail.next[t] {
                    let ready = self.now + self.delay(t, off) + rest;
                    self.at(ready.max(rail.trains[bus].start), Event::Arrive(bus, 0));
                }
                debug_assert!(!all_off || self.aboard[t].is_empty(), "train {t} still carries people at platform {p}");
            }
            Event::Leave(t, i) => {
                let route = &rail.routes[rail.trains[t].route];
                let on = if self.closed.contains(&Closed::Line(route.line)) {
                    self.unload(t, i, true);
                    0
                } else {
                    // Nobody is waiting at a closed station.
                    self.load(t, i)
                };
                self.at(self.now + self.delay(t, on) + route.run[i], Event::Arrive(t, i + 1));
            }
        }
    }

    /// How much longer a bus stands when this many people get on or off.
    fn delay(&self, t: TrainId, people: usize) -> Ms {
        if self.rail.is_bus(self.rail.trains[t].route) {
            people as Ms * self.rail.per_person
        } else {
            0
        }
    }

    /// Returns how many got off.
    fn unload(&mut self, t: TrainId, i: usize, all_off: bool) -> usize {
        let before = self.aboard[t].len();
        let r = self.rail.trains[t].route;
        let p = self.rail.routes[r].stops[i];
        let shut = self.closed.contains(&Closed::Station(self.rail.station[p]));
        for who in std::mem::take(&mut self.aboard[t]) {
            let leave = all_off
                || !shut && {
                    self.is_disturbed(who, Where::Aboard(r, i));
                    let (off, stay) = self.plan(who).aboard(self.rail, r, i);
                    // With no way left at all, get off here rather than ride to the end of the line.
                    off.felt < stay.felt || !stay.possible()
                };
            if leave {
                self.note(who, Step::Alight(p));
                self.go_on(who, p);
            } else {
                self.aboard[t].push(who);
            }
        }
        before - self.aboard[t].len()
    }

    /// Just off a train: to the gate, to another train, or out of the system.
    fn go_on(&mut self, who: PassengerId, p: PlatformId) {
        let rail = self.rail;
        let dest = self.people[who].dest;
        if rail.station[p] == dest {
            return self.at(self.now + rail.gate, Event::AtGate(who));
        }
        if self.is_disturbed(who, Where::On(p)) {
            return self.find_way(who, p);
        }
        match self.plan(who).next(rail, dest, p, 0) {
            (total, q, t) if total.possible() => {
                self.note(who, Step::Change(q));
                self.at(self.now + t, Event::AtPlatform(who, q));
            }
            _ => self.note(who, Step::GiveUp(rail.station[p])),
        }
    }

    /// Whether a way that takes this long is good enough. Those under way do not turn back for
    /// being late already, only if what is left takes too long.
    fn worth_it(&self, who: PassengerId, time: Ms) -> bool {
        self.disturbed[who].is_none_or(|d| self.now + time <= d.due || d.under_way && time <= self.rail.extra)
    }

    /// A disturbed passenger at `p` sets out on the best way that is good enough, or holds on.
    fn find_way(&mut self, who: PassengerId, p: PlatformId) {
        let rail = self.rail;
        let (total, q, t) = self.plan(who).next(rail, self.people[who].dest, p, 0);
        let worth_it = total.possible() && self.worth_it(who, total.time);
        let Some(detour) = &mut self.disturbed[who] else { unreachable!("only for disturbed passengers") };
        if worth_it {
            detour.under_way = true;
            self.held[who] = None;
            self.note(who, Step::Change(q));
            return self.at(self.now + t, Event::AtPlatform(who, q));
        }
        if self.held[who].is_some() {
            return;
        }
        let end = *detour.until.get_or_insert(self.now + rail.patience);
        // Those inside the metro go out to the street.
        let p = if p < rail.metro_platforms { rail.street[rail.station[p]] } else { p };
        if end <= self.now {
            return self.note(who, Step::GiveUp(rail.station[p]));
        }
        self.held[who] = Some(p);
        self.holding.push(who);
        self.note(who, Step::Hold(rail.station[p]));
        self.at(end, Event::OutOfPatience(who));
    }

    /// True if waiting here is still the best choice. Otherwise sends the passenger elsewhere.
    fn settle(&mut self, who: PassengerId, p: PlatformId) -> bool {
        let disturbed = self.is_disturbed(who, Where::On(p));
        let plan = self.plan(who);
        let elsewhere = plan.next(self.rail, self.people[who].dest, p, 1).0;
        let stay = plan.wait[p].possible() && plan.wait[p].felt <= elsewhere.felt && self.worth_it(who, plan.wait[p].time);
        if !stay && disturbed {
            self.find_way(who, p);
        } else if !stay {
            self.go_on(who, p);
        }
        stay
    }

    fn look_again(&mut self) {
        self.plans.clear();
        self.options.clear();
        for p in 0..self.waiting.len() {
            for who in std::mem::take(&mut self.waiting[p]) {
                if self.settle(who, p) {
                    self.waiting[p].push(who);
                }
            }
        }
        for who in std::mem::take(&mut self.holding) {
            if let Some(p) = self.held[who] {
                self.find_way(who, p);
                if self.held[who].is_some() {
                    self.holding.push(who);
                }
            }
        }
    }

    /// Full buses or trains for too long: walk, if that is good enough, or give up.
    fn had_enough(&mut self, who: PassengerId, p: PlatformId) {
        let first = self.disturbed[who].as_mut().is_some_and(|d| !std::mem::replace(&mut d.no_bus, true));
        let (total, q, t) = self.plan(who).next(self.rail, self.people[who].dest, p, 1);
        if first && total.possible() && self.worth_it(who, total.time) {
            self.note(who, Step::Change(q));
            self.at(self.now + t, Event::AtPlatform(who, q));
        } else {
            self.note(who, Step::GiveUp(self.rail.station[p]));
        }
    }

    /// First come, first served, among those for whom this train is worth taking.
    /// Returns how many got on.
    fn load(&mut self, t: TrainId, i: usize) -> usize {
        let before = self.aboard[t].len();
        let r = self.rail.trains[t].route;
        let route = &self.rail.routes[r];
        let p = route.stops[i];
        for who in std::mem::take(&mut self.waiting[p]) {
            let plan = self.plan(who);
            if plan.ride[self.rail.offset[r] + i].felt > plan.wait[p].felt {
                self.waiting[p].push(who);
            } else if self.aboard[t].len() < route.capacity {
                self.aboard[t].push(who);
                self.note(who, Step::Board(t));
            } else if self.disturbed[who].is_some() && self.now >= self.since[who] + self.rail.patience {
                self.had_enough(who, p);
            } else {
                self.waiting[p].push(who);
                self.note(who, Step::LeftBehind(t));
            }
        }
        self.aboard[t].len() - before
    }
}
