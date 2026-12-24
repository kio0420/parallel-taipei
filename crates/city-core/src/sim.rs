use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

use crate::{LinkId, Mode, Ms, Network, CAR_SPACE_MM};

pub type VehicleId = usize;

/// One vehicle's trip. It enters at the upstream end of `origin` and ends at the downstream
/// end of `dest`.
#[derive(Clone, Debug)]
pub struct Trip {
    pub depart: Ms,
    pub mode: Mode,
    pub origin: LinkId,
    pub dest: LinkId,
}

/// How vehicles share the road.
#[derive(Clone, Copy, Debug)]
pub struct Traffic {
    /// One vehicle here stands for this many, and takes up as much room and time.
    pub scale: u64,
    /// Room and time at the exit that a motorcycle needs, compared with a car.
    pub motorcycle_space_percent: u64,
    pub motorcycle_flow_percent: u64,
    /// Motorcycles pass cars waiting at the end of a link when these are not a longer line than this.
    pub filter_mm: u64,
    /// After waiting this long for room on the next link, a vehicle squeezes in all the same, over
    /// the storage but never over the capacity of its own link. None: it waits for ever.
    /// Without it one full side street in a large network holds up everybody behind (MATSim: 10 s).
    pub squeeze: Option<Ms>,
    /// Unused time an exit may save up, percent of the time one vehicle of a sample needs.
    pub credit_percent: u64,
}

impl Default for Traffic {
    /// Motorcycles behave like cars.
    fn default() -> Self {
        Traffic {
            scale: 1,
            motorcycle_space_percent: 100,
            motorcycle_flow_percent: 100,
            filter_mm: 0,
            squeeze: None,
            credit_percent: 0,
        }
    }
}

/// Nobody may enter `link` from `from` until just before `until`. Nobody is told beforehand.
#[derive(Clone, Debug)]
pub struct Closure {
    pub link: LinkId,
    pub from: Ms,
    pub until: Ms,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Ready to go, waiting beside the first link.
    Depart,
    Enter(LinkId),
    Leave(LinkId),
    Reroute,
    Arrive,
    /// Gave up: no way left to the destination.
    NoRoute,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub time: Ms,
    pub vehicle: VehicleId,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub records: Vec<Record>,
    /// Times a full circle of blocked links was freed by moving every first vehicle at once.
    pub circles_freed: u64,
    /// Times a vehicle entered a full link after waiting too long.
    pub squeezed: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Event {
    Open(LinkId),
    Close(LinkId),
    Depart(VehicleId),
    Exit(LinkId),
    /// Look again for a circle of full links through this one.
    Circle(LinkId),
    /// The vehicle has waited long enough at the end of the link.
    Squeeze(LinkId, usize, VehicleId),
}

/// Who waits for space on a link: the first car or motorcycle of another link, or those beside the road.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Waiter {
    Link(LinkId, usize),
    Beside,
}

const CAR: usize = 0;
const MOTORCYCLE: usize = 1;

fn lane(mode: Mode) -> usize {
    match mode {
        Mode::Car => CAR,
        Mode::Motorcycle => MOTORCYCLE,
    }
}

struct Queued {
    vehicle: VehicleId,
    /// Order of entering the link, both kinds together.
    turn: u64,
    /// When it reaches the downstream end.
    end: Ms,
}

#[derive(Default)]
struct Road {
    /// Cars and motorcycles in order.
    queues: [VecDeque<Queued>; 2],
    /// Road length taken, all lanes together.
    used_mm: u64,
    next_exit: Ms,
    /// Time of the pending Exit event.
    wake: Option<Ms>,
    beside: VecDeque<VehicleId>,
    waiters: VecDeque<Waiter>,
    /// The full link the first car or motorcycle wants to enter.
    blocked_on: [Option<LinkId>; 2],
    closures: u32,
}

impl Road {
    /// The kind of the vehicle that came first.
    fn head(&self) -> Option<usize> {
        (0..2).filter_map(|k| self.queues[k].front().map(|q| (q.turn, k))).min().map(|(_, k)| k)
    }
}

struct Sim<'a> {
    net: &'a Network,
    trips: &'a [Trip],
    traffic: Traffic,
    now: Ms,
    seq: u64,
    turns: u64,
    events: BinaryHeap<Reverse<(Ms, u64, Event)>>,
    roads: Vec<Road>,
    /// Links still ahead of each vehicle, the next one last.
    ahead: Vec<Vec<LinkId>>,
    planned: bool,
    /// Links that may have space for their waiters.
    freed: Vec<LinkId>,
    /// Full links where the vehicle holding up the others may have changed.
    filled: Vec<LinkId>,
    circles_freed: u64,
    squeezed: u64,
    tell: &'a mut dyn FnMut(Record),
}

/// Run until every vehicle has arrived or given up. Everybody takes the fastest empty road.
pub fn simulate(net: &Network, trips: &[Trip], closures: &[Closure], traffic: Traffic) -> Result<Outcome, String> {
    let mut records = Vec::new();
    let (circles_freed, squeezed) = simulate_routes(net, trips, None, closures, traffic, &mut |r| records.push(r))?;
    Ok(Outcome { records, circles_freed, squeezed })
}

/// The same with a way for every trip, the links after `origin` up to `dest`. Records go to `tell`
/// one at a time, as a whole city makes too many to keep. Returns `circles_freed` and `squeezed`.
pub fn simulate_routes(
    net: &Network,
    trips: &[Trip],
    routes: Option<Vec<Vec<LinkId>>>,
    closures: &[Closure],
    traffic: Traffic,
    tell: &mut dyn FnMut(Record),
) -> Result<(u64, u64), String> {
    let links = net.links();
    if traffic.scale == 0 || traffic.motorcycle_space_percent == 0 || traffic.motorcycle_flow_percent == 0 {
        return Err("vehicles must take some room and time".into());
    }
    for (id, t) in trips.iter().enumerate() {
        for l in [t.origin, t.dest] {
            if l >= links.len() {
                return Err(format!("trip {id} uses a link that does not exist"));
            }
        }
        if !links[t.origin].allows(t.mode) {
            return Err(format!("trip {id} starts on a link closed to its mode"));
        }
    }
    let planned = routes.is_some();
    let mut ahead = routes.unwrap_or_else(|| vec![Vec::new(); trips.len()]);
    if ahead.len() != trips.len() {
        return Err("every trip needs a route".into());
    }
    if planned {
        for (id, (t, way)) in trips.iter().zip(&mut ahead).enumerate() {
            let mut at = t.origin;
            for &l in way.iter() {
                if l >= links.len() || links[l].from != links[at].to || !links[l].allows(t.mode) {
                    return Err(format!("trip {id} has a broken route"));
                }
                at = l;
            }
            if at != t.dest {
                return Err(format!("the route of trip {id} ends elsewhere"));
            }
            way.reverse();
        }
    }
    let mut sim = Sim {
        net,
        trips,
        traffic,
        now: 0,
        seq: 0,
        turns: 0,
        events: BinaryHeap::new(),
        roads: links.iter().map(|_| Road::default()).collect(),
        ahead,
        planned,
        freed: Vec::new(),
        filled: Vec::new(),
        circles_freed: 0,
        squeezed: 0,
        tell,
    };
    // Closures first: at the same instant they take effect before anybody moves.
    for (id, c) in closures.iter().enumerate() {
        if c.link >= links.len() || c.from >= c.until {
            return Err(format!("closure {id} has no such link or no duration"));
        }
        sim.at(c.from, Event::Close(c.link));
        sim.at(c.until, Event::Open(c.link));
    }
    for (v, t) in trips.iter().enumerate() {
        sim.at(t.depart, Event::Depart(v));
    }
    while let Some(Reverse((time, _, event))) = sim.events.pop() {
        sim.now = time;
        match event {
            Event::Open(l) => sim.roads[l].closures -= 1,
            Event::Close(l) => sim.close(l),
            Event::Depart(v) => sim.depart(v),
            Event::Exit(l) => {
                if sim.roads[l].wake == Some(time) {
                    sim.roads[l].wake = None;
                    sim.try_exit(l, MOTORCYCLE, false);
                    sim.try_exit(l, CAR, false);
                }
            }
            Event::Circle(l) => sim.free_circle(l),
            Event::Squeeze(l, kind, v) => sim.squeeze(l, kind, v),
        }
        loop {
            if let Some(l) = sim.freed.pop() {
                sim.serve(l);
            } else if let Some(l) = sim.filled.pop() {
                sim.free_circle(l);
            } else {
                break;
            }
        }
    }
    Ok((sim.circles_freed, sim.squeezed))
}

impl Sim<'_> {
    fn at(&mut self, time: Ms, event: Event) {
        self.events.push(Reverse((time, self.seq, event)));
        self.seq += 1;
    }

    fn record(&mut self, vehicle: VehicleId, kind: Kind) {
        (self.tell)(Record { time: self.now, vehicle, kind });
    }

    fn size_mm(&self, kind: usize) -> u64 {
        let percent = [100, self.traffic.motorcycle_space_percent][kind];
        CAR_SPACE_MM * self.traffic.scale * percent / 100
    }

    /// In a sample one vehicle stands for several that would not come all at once. So that chance
    /// meetings do not cost more than among all vehicles, an exit nobody used for a while lets
    /// some follow at once. Over a longer time no more leave than the capacity allows.
    fn credit(&self, l: LinkId) -> Ms {
        self.net.links()[l].headway_of(100 * (self.traffic.scale - 1) * self.traffic.credit_percent / 100)
    }

    /// Any room at all is enough, so a link always holds at least one vehicle.
    fn has_space(&self, l: LinkId) -> bool {
        self.roads[l].used_mm < self.net.links()[l].room_mm()
    }

    /// Plan the way on from link `after`; false when there is none.
    fn plan(&mut self, v: VehicleId, after: LinkId) -> bool {
        let t = &self.trips[v];
        let roads = &self.roads;
        let route = self.net.route(after, t.dest, t.mode, |l| roads[l].closures == 0);
        let found = route.is_some();
        self.ahead[v] = route.unwrap_or_default();
        self.ahead[v].reverse();
        found
    }

    fn depart(&mut self, v: VehicleId) {
        let Trip { origin, dest, .. } = self.trips[v];
        self.record(v, Kind::Depart);
        // What is closed at this moment is known when setting out, also to those with a route.
        let fits = self.planned && self.ahead[v].iter().all(|&l| self.roads[l].closures == 0);
        if self.roads[origin].closures > 0 || (origin != dest && !fits && !self.plan(v, origin)) {
            self.record(v, Kind::NoRoute);
            return;
        }
        let road = &mut self.roads[origin];
        road.beside.push_back(v);
        if road.beside.len() == 1 {
            road.waiters.push_back(Waiter::Beside);
            self.freed.push(origin);
        }
    }

    fn enter(&mut self, v: VehicleId, l: LinkId) {
        self.record(v, Kind::Enter(l));
        let end = self.now + self.net.links()[l].free_flow();
        let kind = lane(self.trips[v].mode);
        self.roads[l].used_mm += self.size_mm(kind);
        self.roads[l].queues[kind].push_back(Queued { vehicle: v, turn: self.turns, end });
        self.turns += 1;
        self.schedule(l);
        if !self.has_space(l) {
            self.filled.push(l);
        }
    }

    /// The first vehicle of a kind and when it reaches the end, if nobody it cannot pass is ahead.
    fn first(&self, l: LinkId, kind: usize) -> Option<(VehicleId, Ms)> {
        let road = &self.roads[l];
        let q = road.queues[kind].front()?;
        let before = road.queues[1 - kind].partition_point(|o| o.turn < q.turn) as u64;
        let line = before * self.size_mm(1 - kind) / self.net.links()[l].lanes;
        // In a sample one car stands for a whole line, so it may be passed in any case.
        let passes =
            kind == MOTORCYCLE && line <= self.traffic.filter_mm.max((self.traffic.scale - 1).min(1) * self.size_mm(CAR));
        (before == 0 || passes).then_some((q.vehicle, q.end))
    }

    fn schedule(&mut self, l: LinkId) {
        let next = self.roads[l].next_exit;
        let time = (0..2)
            .filter(|&kind| self.roads[l].blocked_on[kind].is_none())
            .filter_map(|kind| self.first(l, kind))
            .map(|(_, end)| end.max(next).max(self.now))
            .min();
        if let Some(time) = time {
            if self.roads[l].wake.is_none_or(|w| w > time) {
                self.roads[l].wake = Some(time);
                self.at(time, Event::Exit(l));
            }
        }
    }

    /// Take the first vehicle of a kind off `l`. The caller decides where it goes.
    fn leave(&mut self, l: LinkId, kind: usize) -> VehicleId {
        let percent = [100, self.traffic.motorcycle_flow_percent][kind];
        let wait = self.net.links()[l].headway_of(self.traffic.scale * percent);
        let size = self.size_mm(kind);
        let credit = self.credit(l);
        let road = &mut self.roads[l];
        let v = road.queues[kind].pop_front().expect("only called with a vehicle waiting").vehicle;
        road.used_mm -= size;
        road.next_exit = road.next_exit.max(self.now.saturating_sub(credit)) + wait;
        road.blocked_on[kind] = None;
        self.schedule(l);
        if !self.has_space(l) {
            // An overfull link stays full, but another vehicle now holds it up.
            self.filled.push(l);
        }
        self.record(v, Kind::Leave(l));
        v
    }

    /// Let the first car or motorcycle of `l` go if it can. `served`: it is its turn to enter the next link.
    fn try_exit(&mut self, l: LinkId, kind: usize, served: bool) {
        if self.roads[l].blocked_on[kind].is_some() {
            return;
        }
        let Some((v, end)) = self.first(l, kind) else { return };
        if end.max(self.roads[l].next_exit) > self.now {
            self.schedule(l);
            return;
        }
        if self.ahead[v].last().is_some_and(|&n| self.roads[n].closures > 0) {
            if !self.plan(v, l) {
                self.leave(l, kind);
                self.freed.push(l);
                self.record(v, Kind::NoRoute);
                return;
            }
            self.record(v, Kind::Reroute);
        }
        let Some(&next) = self.ahead[v].last() else {
            self.leave(l, kind);
            self.freed.push(l);
            self.record(v, Kind::Arrive);
            return;
        };
        // Others already waiting for that link go first.
        let my_turn = self.roads[next].waiters.is_empty() || served;
        if my_turn && self.has_space(next) {
            self.leave(l, kind);
            self.freed.push(l);
            self.ahead[v].pop();
            self.enter(v, next);
        } else {
            self.roads[l].blocked_on[kind] = Some(next);
            self.roads[next].waiters.push_back(Waiter::Link(l, kind));
            if let Some(patience) = self.traffic.squeeze {
                self.at(self.now + patience, Event::Squeeze(l, kind, v));
            }
            self.free_circle(l);
        }
    }

    /// Give the free space on `l` to its waiters, one each in turn.
    fn serve(&mut self, l: LinkId) {
        while self.has_space(l) {
            match self.roads[l].waiters.pop_front() {
                None => return,
                Some(Waiter::Link(from, kind)) => {
                    self.roads[from].blocked_on[kind] = None;
                    self.try_exit(from, kind, true);
                }
                Some(Waiter::Beside) => {
                    let road = &mut self.roads[l];
                    let v = road.beside.pop_front().expect("only listed when somebody waits");
                    if !road.beside.is_empty() {
                        road.waiters.push_back(Waiter::Beside);
                    }
                    self.enter(v, l);
                }
            }
        }
    }

    /// If `l` waits for a link that waits ... for `l`, all full, nobody would ever move again.
    /// Move every first vehicle one link on at the same moment. What fits on the circle as a whole
    /// stays the same; a link gets fuller only where a car takes the place of a motorcycle.
    fn free_circle(&mut self, l: LinkId) {
        let mut circle = Vec::new();
        let mut at = l;
        let mut ready = self.now;
        loop {
            if self.has_space(at) {
                return;
            }
            let Some(kind) = self.roads[at].head() else { return };
            let Some(next) = self.roads[at].blocked_on[kind] else { return };
            ready = ready.max(self.roads[at].next_exit);
            circle.push((at, kind, next));
            if next == l {
                break;
            }
            at = next;
            if circle.len() > self.roads.len() {
                return;
            }
        }
        if ready > self.now {
            self.at(ready, Event::Circle(l));
            return;
        }
        self.circles_freed += 1;
        let mut moving = Vec::with_capacity(circle.len());
        for (from, kind, next) in circle {
            self.roads[next].waiters.retain(|&w| w != Waiter::Link(from, kind));
            moving.push((self.leave(from, kind), next));
        }
        for (v, next) in moving {
            self.ahead[v].pop();
            self.enter(v, next);
            self.freed.push(next);
        }
    }

    fn squeeze(&mut self, l: LinkId, kind: usize, v: VehicleId) {
        let Some(next) = self.roads[l].blocked_on[kind] else { return };
        if self.first(l, kind).map(|f| f.0) != Some(v) {
            return;
        }
        if self.roads[l].next_exit > self.now {
            // A vehicle of the other kind left meanwhile.
            self.at(self.roads[l].next_exit, Event::Squeeze(l, kind, v));
            return;
        }
        self.roads[next].waiters.retain(|&w| w != Waiter::Link(l, kind));
        self.squeezed += 1;
        self.leave(l, kind);
        self.freed.push(l);
        self.ahead[v].pop();
        self.enter(v, next);
    }

    fn close(&mut self, l: LinkId) {
        self.roads[l].closures += 1;
        // Vehicles on the link drive out; those waiting to enter look for another way.
        for w in std::mem::take(&mut self.roads[l].waiters) {
            match w {
                Waiter::Link(from, kind) => {
                    self.roads[from].blocked_on[kind] = None;
                    self.try_exit(from, kind, false);
                }
                Waiter::Beside => {
                    for v in std::mem::take(&mut self.roads[l].beside) {
                        self.record(v, Kind::NoRoute);
                    }
                }
            }
        }
    }
}
