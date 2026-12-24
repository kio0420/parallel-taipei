//! Toy metros: trains, platforms, full trains, changes and closures. No real data.

use city_core::*;

const S: Ms = 1000;
const MIN: Ms = 60 * S;
const GATE: Ms = 30 * S;

/// A line that calls at `stops`, one minute apart, 20 s at each stop, in both directions.
fn both_ways(line: LineId, stops: &[PlatformId], capacity: usize) -> [Route; 2] {
    let mut back = stops.to_vec();
    back.reverse();
    [stops.to_vec(), back].map(|stops| {
        let n = stops.len();
        let mut dwell = vec![20 * S; n];
        dwell[0] = 0;
        dwell[n - 1] = 0;
        Route { line, stops, run: vec![MIN; n - 1], dwell, capacity }
    })
}

fn every(route: RouteId, from: Ms, until: Ms, gap: Ms) -> Vec<Train> {
    (0..).map(|k| from + k * gap).take_while(|&t| t < until).map(|start| Train { route, start }).collect()
}

fn run(rail: &Rail, people: &[Passenger], closures: &[RailClosure]) -> Vec<RailRecord> {
    let mut out = Vec::new();
    simulate_rail(rail, people, closures, |r| out.push(r)).unwrap();
    audit(rail, people, closures, &out);
    out
}

/// Follows everybody on their own through the timetable and stops at the first broken rule.
fn audit(rail: &Rail, people: &[Passenger], closures: &[RailClosure], records: &[RailRecord]) {
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum At {
        Home,
        Walking(Ms, StationId),
        Platform(PlatformId),
        Aboard(TrainId, usize),
        Off(Ms, PlatformId),
        Done,
    }
    let shut = |what: Closed, t: Ms| closures.iter().any(|c| c.what == what && c.from <= t && t < c.until);
    // Arrival and departure of a train at each stop, worked out here from the timetable alone.
    let calls = |t: TrainId| -> Vec<(Ms, Ms, PlatformId)> {
        let r = &rail.routes()[rail.trains()[t].route];
        let mut now = rail.trains()[t].start;
        let mut out = Vec::new();
        for i in 0..r.stops.len() {
            out.push((now, now + r.dwell[i], r.stops[i]));
            now += r.dwell[i] + r.run.get(i).unwrap_or(&0);
        }
        out
    };
    let mut at = vec![At::Home; people.len()];
    let mut load = vec![0; rail.trains().len()];
    let mut now = 0;
    for rec in records {
        assert!(rec.time >= now, "time went back");
        now = rec.time;
        let place = &mut at[rec.passenger];
        let who = people[rec.passenger];
        *place = match (rec.step, *place) {
            (Step::Enter(s), At::Home) => {
                assert_eq!((s, now), (who.origin, who.enter));
                assert!(!shut(Closed::Station(s), now));
                At::Walking(now + if who.origin == who.dest { 2 * GATE } else { GATE }, s)
            }
            (Step::Wait(p), At::Walking(due, _)) => {
                assert_eq!(due, now);
                At::Platform(p)
            }
            (Step::Change(q), At::Platform(p) | At::Off(_, p)) => {
                let same = rail.station_of(p) == rail.station_of(q);
                assert!(same, "walks in these toys stay inside a station");
                At::Walking(now + if p == q { 0 } else { 2 * MIN }, rail.station_of(q))
            }
            (Step::LeftBehind(t), At::Platform(p)) => {
                assert_eq!(load[t], rail.routes()[rail.trains()[t].route].capacity, "left behind by a train with room");
                At::Platform(p)
            }
            (Step::Board(t), At::Platform(p)) => {
                let r = &rail.routes()[rail.trains()[t].route];
                let i = calls(t).iter().position(|c| c.1 == now && c.2 == p).expect("boarded a train that was not there");
                assert!(!shut(Closed::Line(r.line), now) && !shut(Closed::Station(rail.station_of(p)), now));
                load[t] += 1;
                assert!(load[t] <= r.capacity, "train {t} is over its capacity");
                At::Aboard(t, i)
            }
            (Step::Alight(p), At::Aboard(t, i)) => {
                let j = calls(t).iter().position(|c| c.0 <= now && now <= c.1 && c.2 == p).expect("got off between stops");
                let r = &rail.routes()[rail.trains()[t].route];
                assert!(j > i);
                assert!((i..j).all(|k| !shut(Closed::Line(r.line), calls(t)[k].1)), "rode on a closed line");
                assert!(
                    j + 1 == r.stops.len() || !shut(Closed::Station(rail.station_of(p)), now) || shut(Closed::Line(r.line), now)
                );
                load[t] -= 1;
                At::Off(now, p)
            }
            (Step::Exit(s), At::Off(since, p)) => {
                assert_eq!((s, rail.station_of(p), now), (who.dest, s, since + GATE));
                At::Done
            }
            (Step::Exit(s), At::Walking(due, _)) => {
                assert_eq!((s, who.origin, now), (who.dest, who.dest, due));
                At::Done
            }
            (Step::GiveUp(s), At::Platform(p) | At::Off(_, p)) => {
                assert_eq!(s, rail.station_of(p));
                At::Done
            }
            (Step::GiveUp(s), At::Home) => {
                assert_eq!(s, who.origin);
                At::Done
            }
            (step, place) => panic!("{step:?} while {place:?}"),
        };
    }
    assert!(at.iter().all(|a| *a == At::Done), "somebody is unaccounted for");
}

fn steps(records: &[RailRecord], who: PassengerId) -> Vec<(Ms, Step)> {
    records.iter().filter(|r| r.passenger == who).map(|r| (r.time, r.step)).collect()
}

fn count(records: &[RailRecord], f: impl Fn(&Step) -> bool) -> usize {
    records.iter().filter(|r| f(&r.step)).count()
}

/// Stations 0-1-2-3 on one line, a train every 5 minutes.
fn one_line(capacity: usize) -> Rail {
    let routes = both_ways(0, &[0, 1, 2, 3], capacity).to_vec();
    let trains = (0..2).flat_map(|r| every(r, 0, 120 * MIN, 5 * MIN)).collect();
    Rail::new(vec![0, 1, 2, 3], GATE, MIN, &[], routes, trains).unwrap()
}

/// Line 0 calls at stations 0-1-2-3, line 1 at 0-4-3 with slower trains; they meet at 0 and 3.
/// Line 2 runs from station 1 to station 5, which nothing else reaches.
fn ring(capacity: usize) -> Rail {
    let station = vec![0, 1, 2, 3, 0, 4, 3, 1, 5];
    let mut routes = both_ways(0, &[0, 1, 2, 3], capacity).to_vec();
    routes.extend(both_ways(1, &[4, 5, 6], capacity).map(|r| Route { run: vec![4 * MIN; 2], ..r }));
    routes.extend(both_ways(2, &[7, 8], capacity));
    let walks = [(0, 4), (3, 6), (1, 7)].map(|(from, to)| Walk { from, to, time: 2 * MIN });
    let trains = (0..6).flat_map(|r| every(r, r as Ms * 40 * S, 120 * MIN, 5 * MIN)).collect();
    Rail::new(station, GATE, MIN, &walks, routes, trains).unwrap()
}

#[test]
fn a_quiet_trip_takes_the_timetable_time() {
    let out = run(&one_line(10), &[Passenger { enter: 9 * MIN, origin: 0, dest: 2 }], &[]);
    let train = 2; // the third train of route 0, at minute 10
    let off = 12 * MIN + 20 * S;
    let want = vec![
        (9 * MIN, Step::Enter(0)),
        (9 * MIN + GATE, Step::Wait(0)),
        (10 * MIN, Step::Board(train)),
        (off, Step::Alight(2)),
        (off + GATE, Step::Exit(2)),
    ];
    assert_eq!(steps(&out, 0), want);
}

#[test]
fn a_full_train_leaves_people_on_the_platform_in_order() {
    let people: Vec<_> = (0..25).map(|i| Passenger { enter: 6 * MIN + i * S, origin: 1, dest: 3 }).collect();
    let out = run(&one_line(10), &people, &[]);
    let boarded: Vec<_> = out.iter().filter(|r| matches!(r.step, Step::Board(_))).map(|r| (r.passenger, r.step)).collect();
    let want: Vec<_> = (0..25).map(|i| (i, Step::Board(2 + i / 10))).collect();
    assert_eq!(boarded, want);
    assert_eq!(count(&out, |s| matches!(s, Step::LeftBehind(_))), 15 + 5);
}

#[test]
fn seats_freed_at_a_stop_are_used_there() {
    let mut people = vec![Passenger { enter: 0, origin: 0, dest: 1 }; 10];
    people.extend(vec![Passenger { enter: 0, origin: 1, dest: 2 }; 10]);
    let out = run(&one_line(10), &people, &[]);
    assert_eq!(count(&out, |s| matches!(s, Step::LeftBehind(_))), 0);
}

#[test]
fn changing_lines_takes_the_walk_and_a_new_wait() {
    let out = run(&ring(100), &[Passenger { enter: 9 * MIN, origin: 0, dest: 5 }], &[]);
    let got = steps(&out, 0);
    let walk = got.iter().position(|s| s.1 == Step::Change(7)).expect("changes to line 2");
    assert_eq!(got[walk + 1], (got[walk].0 + 2 * MIN, Step::Wait(7)));
    assert!(matches!(got[walk + 2].1, Step::Board(_)));
    assert_eq!(got.last().unwrap().1, Step::Exit(5));
}

#[test]
fn short_trains_are_used_only_when_they_help() {
    // Route 2 turns back at station 1, two minutes after each full-length train.
    let mut routes = both_ways(0, &[0, 1, 2, 3], 100).to_vec();
    routes.push(both_ways(0, &[0, 1], 100)[0].clone());
    let mut trains = every(0, 0, 60 * MIN, 10 * MIN);
    trains.extend(every(2, 2 * MIN, 60 * MIN, 10 * MIN));
    let first_short = trains.iter().position(|t| t.route == 2).unwrap();
    let rail = Rail::new(vec![0, 1, 2, 3], GATE, MIN, &[], routes, trains).unwrap();
    let people = [1, 3].map(|dest| Passenger { enter: MIN, origin: 0, dest });
    let out = run(&rail, &people, &[]);
    assert_eq!(steps(&out, 0)[2], (2 * MIN, Step::Board(first_short)));
    assert_eq!(steps(&out, 1)[2], (10 * MIN, Step::Board(1)));
}

#[test]
fn expected_time_matches_the_average_trip() {
    let rail = ring(10_000);
    for (origin, dest) in [(0, 2), (0, 3), (3, 0), (4, 1), (2, 5)] {
        let people: Vec<_> = (0..1800).map(|i| Passenger { enter: 30 * MIN + i * S, origin, dest }).collect();
        let out = run(&rail, &people, &[]);
        let sum: Ms = out.iter().filter(|r| r.step == Step::Exit(dest)).map(|r| r.time - people[r.passenger].enter).sum();
        let (mean, want) = (sum / 1800, rail.expected(dest, 30 * MIN)[origin].unwrap());
        // A connection has its own fixed wait, at most half a headway from the expected one.
        let changes = out.iter().any(|r| matches!(r.step, Step::Change(_)));
        let slack = if changes { 150 * S + 5 * S } else { 5 * S };
        assert!(mean.abs_diff(want) <= slack, "{origin}-{dest}: {mean} against {want}");
    }
}

#[test]
fn a_closed_line_puts_people_off_and_they_go_round() {
    let rail = ring(100);
    let people: Vec<_> = (0..300).map(|i| Passenger { enter: 20 * MIN + i * S, origin: 0, dest: 3 }).collect();
    let before = run(&rail, &people, &[]);
    let closure = RailClosure { what: Closed::Line(0), from: 26 * MIN, until: 50 * MIN, told: 26 * MIN };
    let after = run(&rail, &people, &[closure]);
    let by_line_1 = |out: &[RailRecord]| count(out, |s| matches!(s, Step::Board(t) if rail.trains()[*t].route == 2));
    assert_eq!(by_line_1(&before), 0);
    assert!(by_line_1(&after) > 0, "those still at station 0 walk over to line 1");
    let gave_up = count(&after, |s| matches!(s, Step::GiveUp(_)));
    assert!(gave_up > 0, "those put off at stations 1 and 2 have no other line");
    assert!(after.iter().all(|r| !matches!(r.step, Step::GiveUp(0 | 3 | 4 | 5))));
    assert_eq!(gave_up + count(&after, |s| matches!(s, Step::Exit(3))), 300);
}

#[test]
fn service_returns_after_the_closure() {
    let closure = RailClosure { what: Closed::Line(0), from: 24 * MIN, until: 50 * MIN, told: 24 * MIN };
    let people = [30, 51].map(|m| Passenger { enter: m * MIN, origin: 1, dest: 2 });
    let out = run(&one_line(100), &people, &[closure]);
    assert_eq!(steps(&out, 0), vec![(30 * MIN, Step::GiveUp(1))]);
    assert_eq!(steps(&out, 1).last().unwrap().1, Step::Exit(2));
}

#[test]
fn trains_pass_a_closed_station() {
    let closure = RailClosure { what: Closed::Station(1), from: 20 * MIN, until: 60 * MIN, told: 20 * MIN };
    let people = [(0, 2), (0, 1), (1, 3)].map(|(origin, dest)| Passenger { enter: 25 * MIN, origin, dest });
    let waiting = Passenger { enter: 19 * MIN, origin: 1, dest: 3 };
    let out = run(&one_line(100), &[people[0], people[1], people[2], waiting], &[closure]);
    assert_eq!(steps(&out, 0).last().unwrap().1, Step::Exit(2));
    assert_eq!(steps(&out, 1), vec![(25 * MIN, Step::GiveUp(0))]);
    assert_eq!(steps(&out, 2), vec![(25 * MIN, Step::GiveUp(1))]);
    assert_eq!(steps(&out, 3).last().unwrap(), &(20 * MIN, Step::GiveUp(1)));
}

#[test]
fn nobody_waits_for_ever_after_the_last_train() {
    let people = [119, 126].map(|m| Passenger { enter: m * MIN, origin: 0, dest: 3 });
    let out = run(&one_line(100), &people, &[]);
    assert!(out.iter().any(|r| matches!(r.step, Step::GiveUp(0))));
    // Turning round inside the gates is recorded too.
    let out = run(&one_line(100), &[Passenger { enter: 5, origin: 2, dest: 2 }], &[]);
    assert_eq!(steps(&out, 0), vec![(5, Step::Enter(2)), (5 + 2 * GATE, Step::Exit(2))]);
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % n
    }
}

#[test]
fn random_crowded_metros_with_closures_keep_every_rule() {
    let (mut exits, mut gave_up, mut left, mut changes) = (0, 0, 0, 0);
    for seed in 0..60 {
        let mut dice = Dice(seed);
        // Up to 5 lines through 9 stations, one platform per line and station.
        let mut station = Vec::new();
        let mut routes = Vec::new();
        for line in 0..2 + dice.roll(4) {
            let mut left: Vec<StationId> = (0..9).collect();
            let stops: Vec<PlatformId> = (0..3 + dice.roll(4))
                .map(|_| {
                    station.push(left.swap_remove(dice.roll(left.len())));
                    station.len() - 1
                })
                .collect();
            routes.extend(both_ways(line, &stops, 5 + dice.roll(30)));
        }
        let mut walks = Vec::new();
        for a in 0..station.len() {
            walks.extend((a + 1..station.len()).filter(|&b| station[a] == station[b]).map(|to| Walk {
                from: a,
                to,
                time: 2 * MIN,
            }));
        }
        let stations = station.iter().max().unwrap() + 1;
        let trains = (0..routes.len())
            .flat_map(|r| every(r, dice.roll(300) as Ms * S, 90 * MIN, (3 + dice.roll(8)) as Ms * MIN))
            .collect();
        let lines = routes.len() / 2;
        let rail = Rail::new(station, GATE, MIN, &walks, routes, trains).unwrap();
        let people: Vec<_> = (0..1500)
            .map(|_| Passenger { enter: dice.roll(6000) as Ms * S, origin: dice.roll(stations), dest: dice.roll(stations) })
            .collect();
        let closures: Vec<_> = (0..dice.roll(4))
            .map(|_| {
                let from = dice.roll(5000) as Ms * S;
                let what = if dice.roll(2) == 0 { Closed::Line(dice.roll(lines)) } else { Closed::Station(dice.roll(stations)) };
                RailClosure { what, from, until: from + dice.roll(2400) as Ms * S, told: from }
            })
            .collect();
        let out = run(&rail, &people, &closures);
        assert_eq!(out, run(&rail, &people, &closures), "seed {seed} is not repeatable");
        exits += count(&out, |s| matches!(s, Step::Exit(_)));
        gave_up += count(&out, |s| matches!(s, Step::GiveUp(_)));
        left += count(&out, |s| matches!(s, Step::LeftBehind(_)));
        changes += count(&out, |s| matches!(s, Step::Change(_)));
    }
    assert!(exits > 9000 && gave_up > 1000 && left > 1000 && changes > 1000, "{exits} {gave_up} {left} {changes}");
}
