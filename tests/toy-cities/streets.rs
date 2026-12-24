//! Toy metros with buses and walking for when a line closes. No real data.

use city_core::*;

const S: Ms = 1000;
const MIN: Ms = 60 * S;
const GATE: Ms = 30 * S;

fn route(line: LineId, stops: &[usize], run: Ms, dwell: Ms, capacity: usize) -> Route {
    let n = stops.len();
    let mut stand = vec![dwell; n];
    stand[0] = 0;
    stand[n - 1] = 0;
    Route { line, stops: stops.to_vec(), run: vec![run; n - 1], dwell: stand, capacity }
}

fn every(route: RouteId, from: Ms, until: Ms, gap: Ms) -> Vec<Train> {
    (0..).map(|k| from + k * gap).take_while(|&t| t < until).map(|start| Train { route, start }).collect()
}

/// Stations 0-1-2-3, a train every 5 minutes both ways.
fn metro(streets: Option<Streets>) -> Rail {
    let routes = vec![route(0, &[0, 1, 2, 3], MIN, 20 * S, 500), route(0, &[3, 2, 1, 0], MIN, 20 * S, 500)];
    let trains = (0..2).flat_map(|r| every(r, 0, 180 * MIN, 5 * MIN)).collect();
    let rail = Rail::new(vec![0, 1, 2, 3], GATE, MIN, &[], routes, trains).unwrap();
    match streets {
        Some(s) => rail.with_streets(s).unwrap(),
        None => rail,
    }
}

/// Places 0, 1, 2 are bus stops by stations 1, 2, 3, two minutes on foot. A bus goes there and
/// comes back, 4 minutes a leg. Stations 0 and 1 are 12 minutes apart on foot.
fn streets(capacity: usize) -> Streets {
    let near = |s: usize| (Spot::Station(s), Spot::Place(s - 1), 2 * MIN);
    let out = every(0, 0, 160 * MIN, 10 * MIN);
    let n = out.len();
    Streets {
        places: 3,
        walks: vec![near(1), near(2), near(3), (Spot::Station(0), Spot::Station(1), 12 * MIN)],
        routes: vec![route(9, &[0, 1, 2], 4 * MIN, 30 * S, capacity), route(9, &[2, 1, 0], 4 * MIN, 30 * S, capacity)],
        // Out 8:30, rest 1:30.
        buses: out.iter().copied().chain(out.iter().map(|t| Train { route: 1, start: t.start + 10 * MIN })).collect(),
        turns: (0..n).map(|i| (i, n + i, 90 * S)).collect(),
        per_person: 0,
        bother: 5 * MIN,
        extra: 40 * MIN,
        patience: 20 * MIN,
    }
}

/// Outside the gates of station 3, and the first bus stop.
const OUTSIDE_3: PlatformId = 4 + 3;
const STOP_0: PlatformId = 8;

fn shut(from: Ms, until: Ms) -> RailClosure {
    RailClosure { what: Closed::Line(0), from, until, told: from }
}

fn simulate(rail: &Rail, people: &[Passenger], closures: &[RailClosure]) -> Vec<RailRecord> {
    let mut out = Vec::new();
    simulate_rail(rail, people, closures, |r| out.push(r)).unwrap();
    out
}

fn run(s: &Streets, people: &[Passenger], closures: &[RailClosure]) -> Vec<RailRecord> {
    let rail = metro(Some(s.clone()));
    let out = simulate(&rail, people, closures);
    audit(&rail, s, 4, 4, people, closures, &out);
    out
}

/// Seconds on foot from one platform, street or bus stop to another, from the lists alone.
fn on_foot(rail: &Rail, s: &Streets, platforms: usize, stations: usize, a: PlatformId, b: PlatformId) -> Ms {
    let spot = |p: PlatformId| match p {
        p if p < platforms => (Spot::Station(rail.station_of(p)), GATE),
        p if p < platforms + stations => (Spot::Station(p - platforms), 0),
        p => (Spot::Place(p - platforms - stations), 0),
    };
    let ((from, x), (to, y)) = (spot(a), spot(b));
    if a == b {
        0
    } else if from == to {
        // Between two platforms, or between a platform and the street.
        if x > 0 && y > 0 {
            2 * MIN
        } else {
            GATE
        }
    } else {
        let w = s.walks.iter().find(|w| (w.0, w.1) == (from, to) || (w.1, w.0) == (from, to)).expect("no such walk");
        x + w.2 + y
    }
}

/// Rebuilds the day of every bus from who got on and off, then follows every passenger.
fn audit(
    rail: &Rail,
    s: &Streets,
    platforms: usize,
    stations: usize,
    people: &[Passenger],
    closures: &[RailClosure],
    records: &[RailRecord],
) {
    let metro = rail.trains().len() - s.buses.len();
    let route_of = |t: TrainId| &rail.routes()[rail.trains()[t].route];
    let stop = |t: TrainId, p: PlatformId| route_of(t).stops.iter().position(|&q| q == p).expect("calls there");
    let mut on: Vec<Vec<Ms>> = (0..rail.trains().len()).map(|t| vec![0; route_of(t).stops.len()]).collect();
    let mut off = on.clone();
    let mut at = vec![0; people.len()];
    let mut bus = vec![0; people.len()];
    for r in records {
        match r.step {
            Step::Wait(p) => at[r.passenger] = p,
            Step::Board(t) => {
                bus[r.passenger] = t;
                on[t][stop(t, at[r.passenger])] += 1;
            }
            Step::Alight(p) => off[bus[r.passenger]][stop(bus[r.passenger], p)] += 1,
            _ => {}
        }
    }
    // Per train and stop: arrival, and the moment people get on.
    let mut calls: Vec<Vec<(Ms, Ms)>> = Vec::new();
    for t in 0..rail.trains().len() {
        let per = if t < metro { 0 } else { s.per_person };
        let ready = s.turns.iter().find(|x| t >= metro && x.1 == t - metro).map_or(0, |&(a, _, rest)| {
            let a = a + metro;
            let last = calls[a].len() - 1;
            calls[a][last].0 + per * off[a][last] + rest
        });
        let mut now = ready.max(rail.trains()[t].start);
        let mut mine = Vec::new();
        for i in 0..route_of(t).stops.len() {
            let load = now + route_of(t).dwell[i] + per * off[t][i];
            mine.push((now, load));
            now = load + per * on[t][i] + route_of(t).run.get(i).unwrap_or(&0);
        }
        calls.push(mine);
    }
    let closed = |t: TrainId, now: Ms| {
        let line = Closed::Line(route_of(t).line);
        closures.iter().any(|c| c.what == line && c.from <= now && now < c.until)
    };
    let shut = |p: PlatformId, now: Ms| {
        let what = Closed::Station(rail.station_of(p));
        p < platforms && closures.iter().any(|c| c.what == what && c.from <= now && now < c.until)
    };
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum At {
        Home,
        Walking(Ms, Option<PlatformId>),
        Platform(PlatformId),
        Aboard(TrainId, usize),
        Off(Ms, PlatformId),
        Held(PlatformId),
        Done,
    }
    let mut place = vec![At::Home; people.len()];
    let mut disturbed = vec![false; people.len()];
    let mut since_hold = vec![None; people.len()];
    let mut since_wait = vec![0; people.len()];
    // Walked away from a full bus or train after waiting too long: happens once, and no bus after.
    let mut quit = vec![false; people.len()];
    let mut load = vec![0; rail.trains().len()];
    let mut before = 0;
    for r in records {
        let (who, now, is) = (r.passenger, r.time, place[r.passenger]);
        let (origin, dest) = (people[who].origin, people[who].dest);
        assert!(now >= before, "time went back");
        before = now;
        if is == At::Home {
            assert_eq!(now, people[who].enter);
        }
        place[who] = match (r.step, is) {
            (Step::Enter(s), At::Home) => {
                assert_eq!(s, origin);
                At::Walking(now + if origin == dest { 2 * GATE } else { GATE }, None)
            }
            (Step::Disturbed(_), was) => {
                assert!(!std::mem::replace(&mut disturbed[who], true) && !closures.is_empty());
                was
            }
            (Step::Wait(p), At::Walking(due, to)) => {
                assert!(due == now && to.is_none_or(|q| q == p));
                since_wait[who] = now;
                At::Platform(p)
            }
            (Step::Change(q), At::Home | At::Held(_) | At::Platform(_) | At::Off(..)) => {
                assert!(disturbed[who] || q < platforms, "only disturbed people use the streets");
                if let At::Platform(p) = is {
                    let full = |t: TrainId| {
                        let r = route_of(t);
                        let here = r.stops[..r.run.len()].iter().position(|&q| q == p);
                        load[t] == r.capacity && here.is_some_and(|i| calls[t][i].1 == now)
                    };
                    if disturbed[who] && now >= since_wait[who] + s.patience && (0..load.len()).any(full) {
                        assert!(!std::mem::replace(&mut quit[who], true), "walked away twice");
                    }
                }
                let from = match is {
                    At::Platform(p) | At::Off(_, p) | At::Held(p) => p,
                    _ => platforms + origin,
                };
                At::Walking(now + on_foot(rail, s, platforms, stations, from, q), Some(q))
            }
            (Step::Hold(at), At::Home | At::Platform(_) | At::Off(..)) => {
                assert!(disturbed[who]);
                since_hold[who].get_or_insert(now);
                At::Held(platforms + at)
            }
            (Step::LeftBehind(t), At::Platform(p)) => {
                assert_eq!((load[t], calls[t][stop(t, p)].1), (route_of(t).capacity, now));
                At::Platform(p)
            }
            (Step::Board(t), At::Platform(p)) => {
                assert_eq!(calls[t][stop(t, p)].1, now, "boarded {t}, which was not there");
                assert!(!closed(t, now) && !shut(p, now));
                assert!(t < metro || !quit[who], "took a bus after all");
                load[t] += 1;
                assert!(load[t] <= route_of(t).capacity);
                At::Aboard(t, stop(t, p))
            }
            (Step::Alight(p), At::Aboard(t, i)) => {
                let j = stop(t, p);
                let (arrive, leave) = calls[t][j];
                assert!(j > i && (arrive == now || closed(t, now) && leave == now));
                load[t] -= 1;
                At::Off(now, p)
            }
            (Step::Exit(s), At::Off(since, p)) => {
                assert_eq!((s, rail.station_of(p), now), (dest, s, since + GATE));
                At::Done
            }
            (Step::Exit(s), At::Walking(due, to)) => {
                assert_eq!((s, now), (dest, due));
                assert!(to.map_or(origin == dest, |q| q == platforms + dest));
                At::Done
            }
            (Step::GiveUp(at), At::Held(p)) => {
                assert_eq!((platforms + at, now), (p, since_hold[who].unwrap() + s.patience));
                At::Done
            }
            (Step::GiveUp(_), At::Home | At::Platform(_) | At::Off(..)) => At::Done,
            (step, was) => panic!("{step:?} while {was:?}"),
        };
    }
    assert!(place.iter().all(|p| *p == At::Done), "somebody is unaccounted for");
}

fn steps(records: &[RailRecord], who: PassengerId) -> Vec<(Ms, Step)> {
    records.iter().filter(|r| r.passenger == who).map(|r| (r.time, r.step)).collect()
}

fn count(records: &[RailRecord], f: impl Fn(&Step) -> bool) -> usize {
    records.iter().filter(|r| f(&r.step)).count()
}

fn person(enter: Ms, origin: StationId, dest: StationId) -> Passenger {
    Passenger { enter, origin, dest }
}

/// Trains of the metro come first, so this is the first bus.
fn first_bus() -> TrainId {
    metro(None).trains().len()
}

#[test]
fn without_a_closure_nobody_looks_at_the_buses() {
    let people: Vec<_> = (0..200).map(|i| person(i * 30 * S, i as usize % 4, i as usize % 3)).collect();
    let want = simulate(&metro(None), &people, &[]);
    assert_eq!(run(&streets(20), &people, &[]), want);
}

#[test]
fn a_closed_line_sends_people_to_the_bus() {
    let out = run(&streets(20), &[person(25 * MIN, 1, 3)], &[shut(20 * MIN, 100 * MIN)]);
    let bus = first_bus() + 3; // leaves at minute 30
    let off = 38 * MIN + 30 * S;
    let want = vec![
        (25 * MIN, Step::Disturbed(1)),
        (25 * MIN, Step::Change(STOP_0)),
        (27 * MIN, Step::Wait(STOP_0)),
        (30 * MIN, Step::Board(bus)),
        (off, Step::Alight(STOP_0 + 2)),
        (off, Step::Change(OUTSIDE_3)),
        (off + 2 * MIN, Step::Exit(3)),
    ];
    assert_eq!(steps(&out, 0), want);
}

#[test]
fn people_put_off_a_train_go_on_by_bus() {
    // The train of minute 20 is between stations 1 and 2 when the line closes.
    let out = run(&streets(20), &[person(19 * MIN, 0, 3)], &[shut(22 * MIN, 100 * MIN)]);
    let got: Vec<Step> = steps(&out, 0).into_iter().map(|s| s.1).collect();
    assert_eq!(got[3..6], [Step::Alight(2), Step::Disturbed(2), Step::Change(STOP_0 + 1)]);
    assert_eq!(*got.last().unwrap(), Step::Exit(3));
}

#[test]
fn near_stations_are_walked() {
    let out = run(&streets(20), &[person(25 * MIN, 0, 1)], &[shut(20 * MIN, 100 * MIN)]);
    assert_eq!(steps(&out, 0)[1..], [(25 * MIN, Step::Change(4 + 1)), (37 * MIN, Step::Exit(1))]);
}

#[test]
fn a_short_delay_bothers_nobody() {
    // Two lines from station 0 to 1; the other one takes 6 minutes more, a bus 2 minutes.
    let step = |bother| {
        let routes = vec![route(0, &[0, 1], MIN, 0, 100), route(1, &[2, 3], 7 * MIN, 0, 100)];
        let trains = (0..2).flat_map(|r| every(r, 0, 100 * MIN, 5 * MIN)).collect();
        let walks = [(0, 2), (1, 3)].map(|(from, to)| Walk { from, to, time: 2 * MIN });
        let s = Streets {
            places: 2,
            walks: vec![(Spot::Station(0), Spot::Place(0), 1), (Spot::Place(1), Spot::Station(1), 1)],
            routes: vec![route(9, &[0, 1], 2 * MIN, 0, 100)],
            buses: every(0, 0, 100 * MIN, 5 * MIN),
            bother,
            ..streets(1)
        };
        let s = Streets { turns: Vec::new(), ..s };
        let rail = Rail::new(vec![0, 1, 0, 1], GATE, MIN, &walks, routes, trains).unwrap().with_streets(s.clone()).unwrap();
        let (people, closures) = ([person(21 * MIN, 0, 1)], [shut(20 * MIN, 90 * MIN)]);
        let out = simulate(&rail, &people, &closures);
        audit(&rail, &s, 4, 2, &people, &closures, &out);
        steps(&out, 0)[0].1
    };
    assert_eq!((step(7 * MIN), step(5 * MIN)), (Step::Enter(0), Step::Disturbed(0)));
}

#[test]
fn full_buses_leave_people_until_they_lose_patience() {
    let people = vec![person(25 * MIN, 1, 3); 5];
    let out = run(&streets(1), &people, &[shut(20 * MIN, 160 * MIN)]);
    let bus = |m: Ms| first_bus() + m as usize / 10;
    // At the stop since minute 27: buses of minutes 30 and 40 take one each, at 50 patience is over.
    assert_eq!(steps(&out, 1)[3..5], [(30 * MIN, Step::LeftBehind(bus(30))), (40 * MIN, Step::Board(bus(40)))]);
    assert_eq!(steps(&out, 2).iter().filter(|s| matches!(s.1, Step::LeftBehind(_))).count(), 2);
    assert_eq!(steps(&out, 2)[5].1, Step::Board(bus(50)));
    for who in [3, 4] {
        assert_eq!(*steps(&out, who).last().unwrap(), (50 * MIN, Step::GiveUp(4)));
    }
}

#[test]
fn full_buses_make_people_walk_when_it_is_not_too_far() {
    let mut s = streets(1);
    s.walks.push((Spot::Place(0), Spot::Station(3), 35 * MIN));
    let out = run(&s, &[person(25 * MIN, 1, 3); 5], &[shut(20 * MIN, 160 * MIN)]);
    for who in [3, 4] {
        assert_eq!(steps(&out, who)[5..], [(50 * MIN, Step::Change(OUTSIDE_3)), (85 * MIN, Step::Exit(3))]);
    }
    s.walks.last_mut().unwrap().2 = 45 * MIN;
    let out = run(&s, &[person(25 * MIN, 1, 3); 5], &[shut(20 * MIN, 160 * MIN)]);
    assert_eq!(*steps(&out, 4).last().unwrap(), (50 * MIN, Step::GiveUp(4)));
}

#[test]
fn nobody_sets_out_on_a_way_that_takes_too_long() {
    let hurried = Streets { extra: 5 * MIN, ..streets(20) };
    let out = run(&hurried, &[person(25 * MIN, 1, 3)], &[shut(20 * MIN, 100 * MIN)]);
    let want = [(25 * MIN, Step::Disturbed(1)), (25 * MIN, Step::Hold(1)), (45 * MIN, Step::GiveUp(1))];
    assert_eq!(steps(&out, 0), want);
}

#[test]
fn those_under_way_go_on_although_they_are_late() {
    // 60 people take 10 s each to board, far more than anybody allowed for, and then have to
    // walk over to a second bus, which leaves long after they meant to be there.
    let mut s = Streets { per_person: 10 * S, extra: 20 * MIN, ..streets(100) };
    s.places = 5;
    s.walks.retain(|w| w.0 != Spot::Station(3));
    s.walks.extend([(Spot::Place(2), Spot::Place(3), MIN), (Spot::Place(4), Spot::Station(3), MIN)]);
    s.routes.push(route(10, &[3, 4], MIN, 0, 100));
    s.buses.extend(every(2, 0, 170 * MIN, 5 * MIN));
    let out = run(&s, &vec![person(28 * MIN, 1, 3); 60], &[shut(20 * MIN, 160 * MIN)]);
    assert_eq!(count(&out, |s| *s == Step::Exit(3)), 60);
    assert!(steps(&out, 0).last().unwrap().0 > 50 * MIN);
    assert_eq!(count(&out, |s| matches!(s, Step::Hold(_))), 0);
}

#[test]
fn those_who_hold_on_take_the_metro_when_it_returns() {
    let hurried = Streets { extra: 15 * MIN, walks: Vec::new(), ..streets(20) };
    let out = run(&hurried, &[person(25 * MIN, 1, 3)], &[shut(20 * MIN, 33 * MIN)]);
    let got = steps(&out, 0);
    assert_eq!(got[1..3], [(25 * MIN, Step::Hold(1)), (33 * MIN, Step::Change(1))]);
    assert_eq!(got.last().unwrap().1, Step::Exit(3));
}

#[test]
fn getting_on_and_off_makes_a_bus_late_and_its_way_back_too() {
    let slow = Streets { per_person: 10 * S, ..streets(100) };
    // 30 people board at minute 30 and leave at the end; the way back is due 1:30 later.
    let mut people = vec![person(25 * MIN, 1, 3); 30];
    people.push(person(36 * MIN, 3, 1));
    let out = run(&slow, &people, &[shut(20 * MIN, 160 * MIN)]);
    let boards = |who| steps(&out, who).into_iter().find(|s| matches!(s.1, Step::Board(_))).unwrap();
    assert_eq!(boards(0).0, 30 * MIN);
    // Out: 5 min late from boarding, 5 min more to empty, then the rest.
    let turned = 30 * MIN + 5 * MIN + 8 * MIN + 30 * S + 5 * MIN + 90 * S;
    assert_eq!(boards(30), (turned, Step::Board(first_bus() + 16 + 3)));
}

#[test]
fn those_not_told_wait_for_trains_that_do_not_come() {
    let late = RailClosure { told: 40 * MIN, ..shut(20 * MIN, 100 * MIN) };
    let out = run(&streets(20), &[person(25 * MIN, 1, 3)], &[late]);
    let got = steps(&out, 0);
    let want = [(25 * MIN, Step::Enter(1)), (25 * MIN + GATE, Step::Wait(1)), (40 * MIN, Step::Disturbed(1))];
    assert_eq!(got[..3], want);
    assert_eq!(got.last().unwrap().1, Step::Exit(3));
}

#[test]
fn a_closed_station_is_reached_from_the_next_one_on_foot() {
    let closure = RailClosure { what: Closed::Station(0), from: 20 * MIN, until: 100 * MIN, told: 20 * MIN };
    let out = run(&streets(20), &[person(25 * MIN, 3, 0), person(25 * MIN, 0, 3)], &[closure]);
    let last = |who| steps(&out, who).last().unwrap().1;
    assert_eq!((last(0), last(1)), (Step::Exit(0), Step::Exit(3)));
    assert!(steps(&out, 0).iter().any(|s| s.1 == Step::Change(4)));
}

#[test]
fn impossible_streets_are_refused() {
    let bad = |s: Streets| {
        let rail = metro(None);
        assert!(rail.with_streets(s).is_err());
    };
    bad(Streets { walks: vec![(Spot::Station(4), Spot::Place(0), MIN)], ..streets(1) });
    bad(Streets { walks: vec![(Spot::Station(0), Spot::Place(3), MIN)], ..streets(1) });
    bad(Streets { walks: vec![(Spot::Station(0), Spot::Place(0), 0)], ..streets(1) });
    bad(Streets { turns: vec![(1, 1, 0)], ..streets(1) });
    bad(Streets { turns: vec![(0, 2, 0), (1, 2, 0)], ..streets(1) });
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % n
    }

    fn some(&mut self, from: usize, n: usize) -> Vec<usize> {
        let mut left: Vec<usize> = (0..from).collect();
        (0..n).map(|_| left.swap_remove(self.roll(left.len()))).collect()
    }
}

#[test]
fn random_cities_keep_every_rule() {
    let (mut buses, mut gave_up, mut held, mut late) = (0, 0, 0, 0);
    for seed in 0..60 {
        let mut dice = Dice(seed);
        let (mut station, mut routes) = (Vec::new(), Vec::new());
        let lines = 2 + dice.roll(3);
        for line in 0..lines {
            let n = 3 + dice.roll(4);
            let mut stops = Vec::new();
            for s in dice.some(8, n) {
                station.push(s);
                stops.push(station.len() - 1);
            }
            let capacity = 5 + dice.roll(30);
            routes.push(route(line, &stops, MIN, 20 * S, capacity));
            stops.reverse();
            routes.push(route(line, &stops, MIN, 20 * S, capacity));
        }
        let (n, stations) = (station.len(), station.iter().max().unwrap() + 1);
        let mut changes = Vec::new();
        for a in 0..n {
            changes.extend((a + 1..n).filter(|&b| station[a] == station[b]).map(|to| Walk { from: a, to, time: 2 * MIN }));
        }
        let trains = (0..routes.len())
            .flat_map(|r| every(r, dice.roll(300) as Ms * S, 90 * MIN, (3 + dice.roll(8)) as Ms * MIN))
            .collect::<Vec<_>>();
        let mut s = Streets {
            places: 12,
            per_person: dice.roll(5) as Ms * S,
            bother: dice.roll(10) as Ms * MIN,
            extra: (10 + dice.roll(50)) as Ms * MIN,
            patience: (5 + dice.roll(30)) as Ms * MIN,
            ..Streets::default()
        };
        for a in 0..12 {
            s.walks.push((Spot::Station(dice.roll(stations)), Spot::Place(a), (1 + dice.roll(8)) as Ms * MIN));
            if a > 0 {
                s.walks.push((Spot::Place(a), Spot::Place(a - 1), (1 + dice.roll(8)) as Ms * MIN));
            }
        }
        for _ in 0..4 {
            let count = 3 + dice.roll(5);
            let mut stops = dice.some(12, count);
            let (r, capacity) = (s.routes.len(), 1 + dice.roll(15));
            s.routes.push(route(99, &stops, 2 * MIN, 30 * S, capacity));
            stops.reverse();
            s.routes.push(route(99, &stops, 2 * MIN, 30 * S, capacity));
            for t in every(r, dice.roll(600) as Ms * S, 90 * MIN, (4 + dice.roll(10)) as Ms * MIN) {
                let k = s.buses.len();
                s.buses.extend([t, Train { route: r + 1, start: t.start + 20 * MIN }]);
                s.turns.push((k, k + 1, dice.roll(5) as Ms * MIN));
            }
        }
        let first = trains.len();
        let rail = Rail::new(station, GATE, MIN, &changes, routes, trains).unwrap().with_streets(s.clone()).unwrap();
        let people: Vec<_> =
            (0..1200).map(|_| person(dice.roll(5400) as Ms * S, dice.roll(stations), dice.roll(stations))).collect();
        let closures: Vec<_> = (0..1 + dice.roll(3))
            .map(|_| {
                let from = dice.roll(3600) as Ms * S;
                let what = if dice.roll(3) > 0 { Closed::Line(dice.roll(lines)) } else { Closed::Station(dice.roll(stations)) };
                RailClosure { what, from, until: from + dice.roll(3600) as Ms * S, told: from + dice.roll(900) as Ms * S }
            })
            .collect();
        let out = simulate(&rail, &people, &closures);
        audit(&rail, &s, n, stations, &people, &closures, &out);
        assert_eq!(out, simulate(&rail, &people, &closures), "seed {seed} is not repeatable");
        buses += count(&out, |s| matches!(s, Step::Board(t) if *t >= first));
        gave_up += count(&out, |s| matches!(s, Step::GiveUp(_)));
        held += count(&out, |s| matches!(s, Step::Hold(_)));
        late += count(&out, |s| matches!(s, Step::LeftBehind(t) if *t >= first));
    }
    assert!(buses > 2000 && gave_up > 1000 && held > 1000 && late > 200, "{buses} {gave_up} {held} {late}");
}
