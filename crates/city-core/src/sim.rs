use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

use crate::{LinkId, Mode, Ms, Network};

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
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Event {
    Open(LinkId),
    Close(LinkId),
    Depart(VehicleId),
    Exit(LinkId),
}

/// Who waits for space on a link: the first vehicle of another link, or those beside the road.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Waiter {
    Link(LinkId),
    Beside,
}

#[derive(Default)]
struct Road {
    /// Vehicles in order, with the time each reaches the downstream end.
    queue: VecDeque<(VehicleId, Ms)>,
    next_exit: Ms,
    /// Time of the pending Exit event.
    wake: Option<Ms>,
    beside: VecDeque<VehicleId>,
    waiters: VecDeque<Waiter>,
    /// The full link the first vehicle wants to enter.
    blocked_on: Option<LinkId>,
    closures: u32,
}

struct Sim<'a> {
    net: &'a Network,
    trips: &'a [Trip],
    now: Ms,
    seq: u64,
    events: BinaryHeap<Reverse<(Ms, u64, Event)>>,
    roads: Vec<Road>,
    /// Links still ahead of each vehicle, the next one last.
    ahead: Vec<Vec<LinkId>>,
    /// Links that may have space for their waiters.
    freed: Vec<LinkId>,
    out: Outcome,
}

/// Run until every vehicle has arrived or given up.
pub fn simulate(net: &Network, trips: &[Trip], closures: &[Closure]) -> Result<Outcome, String> {
    let links = net.links();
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
    let mut sim = Sim {
        net,
        trips,
        now: 0,
        seq: 0,
        events: BinaryHeap::new(),
        roads: links.iter().map(|_| Road::default()).collect(),
        ahead: vec![Vec::new(); trips.len()],
        freed: Vec::new(),
        out: Outcome { records: Vec::new(), circles_freed: 0 },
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
                    sim.try_exit(l, false);
                }
            }
        }
        while let Some(l) = sim.freed.pop() {
            sim.serve(l);
        }
    }
    Ok(sim.out)
}

impl Sim<'_> {
    fn at(&mut self, time: Ms, event: Event) {
        self.events.push(Reverse((time, self.seq, event)));
        self.seq += 1;
    }

    fn record(&mut self, vehicle: VehicleId, kind: Kind) {
        self.out.records.push(Record { time: self.now, vehicle, kind });
    }

    fn has_space(&self, l: LinkId) -> bool {
        self.roads[l].queue.len() < self.net.links()[l].storage()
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
        if self.roads[origin].closures > 0 || (origin != dest && !self.plan(v, origin)) {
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
        self.roads[l].queue.push_back((v, end));
        if self.roads[l].queue.len() == 1 {
            self.wake_at(l, end);
        }
    }

    fn wake_at(&mut self, l: LinkId, time: Ms) {
        if self.roads[l].wake.is_none_or(|w| w > time) {
            self.roads[l].wake = Some(time);
            self.at(time, Event::Exit(l));
        }
    }

    /// Take the first vehicle off `l`. The caller decides where it goes.
    fn leave(&mut self, l: LinkId) -> VehicleId {
        let headway = self.net.links()[l].headway();
        let road = &mut self.roads[l];
        let (v, _) = road.queue.pop_front().expect("only called with a vehicle waiting");
        road.next_exit = self.now + headway;
        road.blocked_on = None;
        if let Some(&(_, end)) = road.queue.front() {
            let time = end.max(road.next_exit);
            self.wake_at(l, time);
        }
        self.record(v, Kind::Leave(l));
        v
    }

    /// Let the first vehicle of `l` go if it can. `served`: it is its turn to enter the next link.
    fn try_exit(&mut self, l: LinkId, served: bool) {
        let road = &self.roads[l];
        if road.blocked_on.is_some() {
            return;
        }
        let Some(&(v, end)) = road.queue.front() else { return };
        let ready = end.max(road.next_exit);
        if ready > self.now {
            self.wake_at(l, ready);
            return;
        }
        if self.ahead[v].last().is_some_and(|&n| self.roads[n].closures > 0) {
            if !self.plan(v, l) {
                self.leave(l);
                self.freed.push(l);
                self.record(v, Kind::NoRoute);
                return;
            }
            self.record(v, Kind::Reroute);
        }
        let Some(&next) = self.ahead[v].last() else {
            self.leave(l);
            self.freed.push(l);
            self.record(v, Kind::Arrive);
            return;
        };
        // Others already waiting for that link go first.
        let my_turn = self.roads[next].waiters.is_empty() || served;
        if my_turn && self.has_space(next) {
            self.leave(l);
            self.freed.push(l);
            self.ahead[v].pop();
            self.enter(v, next);
        } else {
            self.roads[l].blocked_on = Some(next);
            self.roads[next].waiters.push_back(Waiter::Link(l));
            self.free_circle(l);
        }
    }

    /// Give the free space on `l` to its waiters, one each in turn.
    fn serve(&mut self, l: LinkId) {
        while self.has_space(l) {
            match self.roads[l].waiters.pop_front() {
                None => return,
                Some(Waiter::Link(from)) => {
                    self.roads[from].blocked_on = None;
                    self.try_exit(from, true);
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
    /// Move every first vehicle one link on at the same moment; no link gets fuller.
    fn free_circle(&mut self, l: LinkId) {
        let mut circle = vec![l];
        let mut at = l;
        loop {
            if self.has_space(at) {
                return;
            }
            match self.roads[at].blocked_on {
                None => return,
                Some(next) if next == l => break,
                Some(next) => at = next,
            }
            circle.push(at);
            if circle.len() > self.roads.len() {
                return;
            }
        }
        self.out.circles_freed += 1;
        let mut moving = Vec::with_capacity(circle.len());
        for &from in &circle {
            let next = self.roads[from].blocked_on.expect("every link in the circle is blocked");
            self.roads[next].waiters.retain(|&w| w != Waiter::Link(from));
            moving.push((self.leave(from), next));
        }
        for (v, next) in moving {
            self.ahead[v].pop();
            self.enter(v, next);
        }
    }

    fn close(&mut self, l: LinkId) {
        self.roads[l].closures += 1;
        // Vehicles on the link drive out; those waiting to enter look for another way.
        for w in std::mem::take(&mut self.roads[l].waiters) {
            match w {
                Waiter::Link(from) => {
                    self.roads[from].blocked_on = None;
                    self.try_exit(from, false);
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
