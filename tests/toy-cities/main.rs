//! Toy cities for the road queues (SPEC section 10). No real data.

use city_core::*;

/// Replays the records on its own and stops at the first broken rule: every vehicle in one
/// place and moving only between links that meet, no link over its storage (but for the squeezes it reports) or capacity, no banned mode, nobody entering a closed link,
/// and everybody accounted for at the end.
fn audit(net: &Network, trips: &[Trip], closures: &[Closure], traffic: Traffic, out: &Outcome) {
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum At {
        Home,
        Beside,
        On(LinkId),
        /// Left a link; has to be somewhere else at the same instant.
        Between(Ms),
        Arrived,
        GaveUp,
    }
    let links = net.links();
    let mut at = vec![At::Home; trips.len()];
    // Road length taken, and the first moment the exit is free again.
    let mut on = vec![0; links.len()];
    let mut exit = vec![0; links.len()];
    let mut left = vec![None; links.len()];
    let mut last = vec![None; trips.len()];
    let size = |v: usize| {
        let percent = if trips[v].mode == Mode::Car { 100 } else { traffic.motorcycle_space_percent };
        CAR_SPACE_MM * traffic.scale * percent / 100
    };
    let mut over = 0;
    let mut now = 0;
    for r in &out.records {
        assert!(r.time >= now, "time went back");
        if r.time > now {
            assert!(!at.iter().any(|a| matches!(a, At::Between(_))), "a vehicle vanished at {now}");
        }
        now = r.time;
        let place = &mut at[r.vehicle];
        match r.kind {
            Kind::Depart => {
                assert_eq!((*place, now), (At::Home, trips[r.vehicle].depart));
                *place = At::Beside;
            }
            Kind::Enter(l) => {
                assert!(matches!(*place, At::Beside | At::Between(_)), "{place:?}");
                let start = last[r.vehicle].replace(l).map_or(links[trips[r.vehicle].origin].from, |k: LinkId| links[k].to);
                assert_eq!(start, links[l].from, "jumped to link {l}");
                assert!(links[l].allows(trips[r.vehicle].mode), "banned mode on link {l}");
                assert!(!closures.iter().any(|c| c.link == l && c.from <= now && now < c.until), "entered closed link {l}");
                // A full link takes somebody in only while a circle is freed: another leaves it that moment.
                let in_circle = out.circles_freed > 0 && left[l] == Some(now);
                over += u64::from(on[l] >= links[l].room_mm() && !in_circle);
                on[l] += size(r.vehicle);
                *place = At::On(l);
            }
            Kind::Leave(l) => {
                assert_eq!(*place, At::On(l));
                on[l] -= size(r.vehicle);
                left[l] = Some(now);
                assert!(now >= exit[l], "link {l} is over its capacity");
                let percent = if trips[r.vehicle].mode == Mode::Car { 100 } else { traffic.motorcycle_flow_percent };
                let credit = links[l].headway_of((traffic.scale - 1) * traffic.credit_percent);
                exit[l] = exit[l].max(now.saturating_sub(credit)) + links[l].headway_of(percent * traffic.scale);
                *place = At::Between(now);
            }
            Kind::Reroute => assert!(matches!(*place, At::On(_))),
            Kind::Arrive => {
                assert!(matches!(*place, At::Between(_)));
                assert_eq!(last[r.vehicle], Some(trips[r.vehicle].dest));
                *place = At::Arrived;
            }
            Kind::NoRoute => {
                assert!(matches!(*place, At::Beside | At::Between(_)));
                *place = At::GaveUp;
            }
        }
    }
    assert!(over <= out.squeezed, "{over} entered a full link, {} squeezed", out.squeezed);
    assert!(at.iter().all(|a| matches!(a, At::Arrived | At::GaveUp)), "somebody never finished");
}

fn run(net: &Network, trips: &[Trip], closures: &[Closure]) -> Outcome {
    run_with(net, trips, closures, Traffic::default())
}

fn run_with(net: &Network, trips: &[Trip], closures: &[Closure], traffic: Traffic) -> Outcome {
    let out = simulate(net, trips, closures, traffic).unwrap();
    audit(net, trips, closures, traffic, &out);
    out
}

/// 10 m/s, one lane, all vehicles allowed.
fn road(from: NodeId, to: NodeId, metres: u64, per_hour: u64) -> Link {
    Link { from, to, length_mm: metres * 1000, speed_mm_s: 10_000, per_hour, lanes: 1, cars: true, motorcycles: true }
}

fn cars(n: u64, every: Ms, origin: LinkId, dest: LinkId) -> Vec<Trip> {
    (0..n).map(|k| Trip { depart: k * every, mode: Mode::Car, origin, dest }).collect()
}

/// Time of the one record of this kind for each vehicle that has it.
fn times(out: &Outcome, kind: Kind) -> Vec<Ms> {
    out.records.iter().filter(|r| r.kind == kind).map(|r| r.time).collect()
}

fn count(out: &Outcome, kind: Kind) -> usize {
    times(out, kind).len()
}

#[test]
fn one_road_flows_freely_when_quiet_and_queues_when_busy() {
    let net = Network::new(2, vec![road(0, 1, 1000, 600)]).unwrap();
    // 600 an hour is one car every 6 s.
    let quiet = run(&net, &cars(50, 10_000, 0, 0), &[]);
    for (enter, leave) in times(&quiet, Kind::Enter(0)).iter().zip(times(&quiet, Kind::Leave(0))) {
        assert_eq!(leave - enter, 100_000);
    }
    let busy = run(&net, &cars(50, 3_000, 0, 0), &[]);
    let (enter, leave) = (times(&busy, Kind::Enter(0)), times(&busy, Kind::Leave(0)));
    // Arrivals gain 3 s on departures with every car.
    assert_eq!(leave[49] - enter[49], 100_000 + 49 * 3_000);
}

#[test]
fn closing_one_of_two_roads_moves_traffic_to_the_other() {
    // 0 -> 1, then link 1 (1 km) or link 2 (1.5 km), then 2 -> 3.
    let net = Network::new(4, vec![road(0, 1, 500, 1800), road(1, 2, 1000, 1800), road(1, 2, 1500, 1800), road(2, 3, 500, 1800)])
        .unwrap();
    let trips = cars(300, 4_000, 0, 3);
    let open = run(&net, &trips, &[]);
    assert_eq!((count(&open, Kind::Enter(1)), count(&open, Kind::Enter(2))), (300, 0));

    let closure = [Closure { link: 1, from: 400_000, until: 800_000 }];
    let out = run(&net, &trips, &closure);
    assert_eq!(count(&out, Kind::Arrive), 300);
    let detour = times(&out, Kind::Enter(2));
    assert!(count(&out, Kind::Reroute) > 0, "those already on the way must turn off");
    // Cars that set out while it was closed keep to their plan after it opens.
    assert!(detour[0] >= 400_000 && *detour.last().unwrap() <= 800_000 + 50_000);
    assert_eq!(count(&out, Kind::Enter(1)) + detour.len(), 300);
    assert!(times(&out, Kind::Enter(1)).iter().any(|&t| t >= 800_000), "traffic returns afterwards");
}

#[test]
fn without_another_way_everybody_is_counted_as_giving_up() {
    let net = Network::new(4, vec![road(0, 1, 500, 1800), road(1, 2, 100, 300), road(2, 3, 500, 1800)]).unwrap();
    // The queue reaches back beside the first road when the bridge shuts.
    let trips = cars(300, 1_000, 0, 2);
    let out = run(&net, &trips, &[Closure { link: 1, from: 200_000, until: 9_000_000 }]);
    let (arrived, gave_up) = (count(&out, Kind::Arrive), count(&out, Kind::NoRoute));
    assert!(arrived > 0 && gave_up > 0);
    assert_eq!(arrived + gave_up, 300);

    let shut = run(&net, &trips, &[Closure { link: 0, from: 100_000, until: 9_000_000 }]);
    assert!(count(&shut, Kind::NoRoute) >= 200);
}

#[test]
fn a_bridge_jam_reaches_upstream_and_clears() {
    // Link 2 is the bridge: 600 an hour behind roads that carry 1800.
    let net =
        Network::new(5, vec![road(0, 1, 500, 1800), road(1, 2, 500, 1800), road(2, 3, 300, 600), road(3, 4, 500, 1800)]).unwrap();
    let mut trips = cars(400, 2_000, 0, 3);
    trips.push(Trip { depart: 10_000_000, mode: Mode::Car, origin: 0, dest: 3 });
    let out = run(&net, &trips, &[]);

    let mut on = [0_usize; 4];
    let mut most = [0; 4];
    let mut held_beside = 0;
    for r in &out.records {
        match r.kind {
            Kind::Enter(l) => {
                on[l] += 1;
                most[l] = most[l].max(on[l]);
                if l == 0 && r.time > trips[r.vehicle].depart {
                    held_beside += 1;
                }
            }
            Kind::Leave(l) => on[l] -= 1,
            _ => {}
        }
    }
    let storage = |l: usize| net.links()[l].storage();
    assert_eq!((most[0], most[1]), (storage(0), storage(1)), "the jam fills both roads before the bridge");
    assert!(held_beside > 0);
    assert!(most[3] < storage(3) / 2, "no jam after the bridge");
    let last = out.records.last().unwrap();
    assert_eq!((last.vehicle, last.time), (400, 10_000_000 + 180_000), "a late car drives freely");
}

#[test]
fn the_chain_matches_matsim_car_by_car() {
    // tools/matsim-crosscheck: MATSim's link 0 only releases cars, here they wait beside link 1.
    let net = Network::new(5, vec![road(0, 1, 1000, 3600), road(1, 2, 500, 3600), road(2, 3, 500, 600), road(3, 4, 1000, 7200)])
        .unwrap();
    let out = run(&net, &cars(600, 2_000, 0, 3), &[]);
    let ours = [Kind::Enter(0), Kind::Leave(0), Kind::Leave(1), Kind::Leave(2)].map(|k| times(&out, k));
    let mut seen = 0;
    let mut worst = 0;
    for line in include_str!("chain/matsim_leave.csv").lines().skip(1) {
        let mut f = line.split(',');
        let car: usize = f.next().unwrap().parse().unwrap();
        let link: usize = f.next().unwrap()[1..].parse().unwrap();
        let time = (f.next().unwrap().parse::<u64>().unwrap() - 8 * 3600) * 1000;
        worst = worst.max(time.abs_diff(ours[link][car]));
        seen += 1;
    }
    assert_eq!(seen, 4 * 600);
    println!("largest gap to MATSim: {worst} ms");
    assert!(worst <= 10_000);
}

#[test]
fn motorcycles_take_the_long_way_round_a_road_they_may_not_use() {
    let mut fast = road(1, 2, 500, 1800);
    fast.motorcycles = false;
    let net = Network::new(4, vec![road(0, 1, 500, 1800), fast, road(1, 2, 900, 1800), road(2, 3, 500, 1800)]).unwrap();
    let mut trips = cars(40, 5_000, 0, 3);
    for t in trips.iter_mut().step_by(2) {
        t.mode = Mode::Motorcycle;
    }
    let out = run(&net, &trips, &[]);
    assert_eq!((count(&out, Kind::Enter(1)), count(&out, Kind::Enter(2))), (20, 20));

    // Shutting the only road they may use strands motorcycles, not cars.
    let out = run(&net, &trips, &[Closure { link: 2, from: 0, until: 9_000_000 }]);
    assert_eq!((count(&out, Kind::Arrive), count(&out, Kind::NoRoute)), (20, 20));
    let bad = [Trip { depart: 0, mode: Mode::Motorcycle, origin: 1, dest: 3 }];
    assert!(simulate(&net, &bad, &[], Traffic::default()).is_err());
}

const STREET: Traffic = Traffic {
    scale: 1,
    motorcycle_space_percent: 25,
    motorcycle_flow_percent: 25,
    filter_mm: 50_000,
    squeeze: None,
    credit_percent: 0,
};

fn motorcycles(n: u64, every: Ms, origin: LinkId, dest: LinkId) -> Vec<Trip> {
    cars(n, every, origin, dest).into_iter().map(|t| Trip { mode: Mode::Motorcycle, ..t }).collect()
}

#[test]
fn four_motorcycles_need_the_road_of_one_car() {
    // One car every 6 s, or four motorcycles; 75 m hold ten cars or forty motorcycles.
    let net = Network::new(3, vec![road(0, 1, 75, 3600), road(1, 2, 75, 600)]).unwrap();
    let time = |trips: &[Trip]| *times(&run_with(&net, trips, &[], STREET), Kind::Arrive).last().unwrap();
    assert_eq!(time(&motorcycles(400, 0, 0, 1)), time(&cars(100, 0, 0, 1)) + 3 * 1_500);
    let most_on_the_first = |trips: &[Trip]| {
        let (mut on, mut most) = (0, 0);
        for r in run_with(&net, trips, &[], STREET).records {
            on += i32::from(r.kind == Kind::Enter(0)) - i32::from(r.kind == Kind::Leave(0));
            most = most.max(on);
        }
        most
    };
    assert_eq!((most_on_the_first(&cars(100, 0, 0, 1)), most_on_the_first(&motorcycles(400, 0, 0, 1))), (10, 40));
}

#[test]
fn motorcycles_pass_a_short_line_of_cars_but_not_a_long_one() {
    // Cars leave every 6 s. The motorcycle comes last, behind 4 or 19 cars that wait at the end.
    let net = Network::new(2, vec![road(0, 1, 300, 600)]).unwrap();
    let place = |waiting: u64, traffic: Traffic| {
        let mut trips = cars(waiting, 0, 0, 0);
        trips.push(Trip { depart: 29_000, mode: Mode::Motorcycle, origin: 0, dest: 0 });
        // Its end of the road comes at 59 s, when 5 cars have left.
        let out = run_with(&net, &trips, &[], traffic);
        out.records.iter().filter(|r| r.kind == Kind::Arrive).position(|r| r.vehicle == waiting as usize).unwrap()
    };
    assert_eq!(place(10, Traffic { filter_mm: 0, ..STREET }), 10);
    assert_eq!(place(10, STREET), 5);
    // With 30 waiting it stays behind until only 50 m, six cars, are left before it.
    assert_eq!(place(30, STREET), 24);
}

#[test]
fn a_motorcycle_leaves_a_line_that_waits_for_another_road() {
    // Cars wait for the slow road 1; the motorcycle behind them turns into the empty road 2.
    let net = Network::new(4, vec![road(0, 1, 75, 3600), road(1, 2, 15, 60), road(1, 3, 100, 3600)]).unwrap();
    let mut trips = cars(8, 0, 0, 1);
    trips.push(Trip { depart: 100, mode: Mode::Motorcycle, origin: 0, dest: 2 });
    trips.push(Trip { depart: 200, mode: Mode::Car, origin: 0, dest: 2 });
    let out = run_with(&net, &trips, &[], STREET);
    let arrive = |v: usize| out.records.iter().find(|r| r.kind == Kind::Arrive && r.vehicle == v).unwrap().time;
    assert!(arrive(8) < 60_000 && arrive(9) > 300_000, "{} {}", arrive(8), arrive(9));
}

#[test]
fn whoever_waits_too_long_squeezes_in_and_the_road_behind_moves_again() {
    // The first car wants the full side street 1; the others go straight on to the empty road 2.
    let net = Network::new(4, vec![road(0, 1, 75, 3600), road(1, 2, 15, 60), road(1, 3, 100, 3600)]).unwrap();
    let mut trips = cars(4, 0, 0, 1);
    trips.extend(cars(4, 0, 0, 2));
    let last = |squeeze| {
        let out = simulate(&net, &trips, &[], Traffic { squeeze, ..STREET }).unwrap();
        assert_eq!(count(&out, Kind::Arrive), 8);
        let straight = out.records.iter().filter(|r| r.kind == Kind::Arrive && r.vehicle >= 4).map(|r| r.time).max();
        (straight.unwrap(), out.squeezed)
    };
    assert_eq!(last(None).1, 0);
    let (time, squeezed) = last(Some(10_000));
    assert!(squeezed > 0 && 2 * time < last(None).0, "{time} {:?}", last(None));
}

#[test]
fn saved_up_exits_take_away_most_of_the_extra_waiting_of_a_sample() {
    // Quiet traffic at random over a chain of 20 roads.
    let net = Network::new(21, (0..20).map(|i| road(i, i + 1, 100, 900)).collect()).unwrap();
    let mut rng = Rng(3);
    let trips: Vec<Trip> =
        (0..3_000).map(|_| Trip { depart: rng.below(18_000_000), mode: Mode::Car, origin: 0, dest: 19 }).collect();
    let late = |trips: &[Trip], traffic: Traffic| {
        let out = simulate(&net, trips, &[], traffic).unwrap();
        out.records.iter().filter(|r| r.kind == Kind::Arrive).map(|r| r.time - trips[r.vehicle].depart - 200_000).sum::<u64>()
            / trips.len() as u64
    };
    let tenth: Vec<Trip> = trips.iter().step_by(10).cloned().collect();
    let all = late(&trips, STREET);
    let (without, with) =
        (late(&tenth, Traffic { scale: 10, ..STREET }), late(&tenth, Traffic { scale: 10, credit_percent: 100, ..STREET }));
    assert!(without > 5 * all && 2 * with < without && with >= all, "all {all}, sample {without}, with credit {with}");
    // Over an hour no more get through than the road allows.
    let rush = cars(200, 0, 0, 0);
    let out = simulate(&net, &rush, &[], Traffic { scale: 10, credit_percent: 100, ..STREET }).unwrap();
    let hour = times(&out, Kind::Leave(0)).iter().filter(|&&t| t < 3_600_000).count();
    assert!((89..=92).contains(&hour), "{hour}");
}

#[test]
fn a_sample_of_one_in_ten_jams_like_everybody() {
    let net = Network::new(4, vec![road(0, 1, 1500, 1800), road(1, 2, 1500, 600), road(2, 3, 1500, 1800)]).unwrap();
    let mean = |n: u64, every: Ms, scale: u64| {
        let trips = cars(n, every, 0, 2);
        let out = run_with(&net, &trips, &[], Traffic { scale, ..STREET });
        out.records.iter().filter(|r| r.kind == Kind::Arrive).map(|r| r.time - trips[r.vehicle].depart).sum::<u64>() / n
    };
    let (all, tenth) = (mean(1000, 3_000, 1), mean(100, 30_000, 10));
    assert!(all > 1_500_000 && all.abs_diff(tenth) * 50 < all, "{all} {tenth}");
}

#[test]
fn given_routes_are_followed_and_broken_ones_refused() {
    let net = Network::new(4, vec![road(0, 1, 500, 1800), road(1, 2, 500, 1800), road(1, 2, 900, 1800), road(2, 3, 500, 1800)])
        .unwrap();
    let trips = cars(2, 1_000, 0, 3);
    let go = |ways: Vec<Vec<LinkId>>| {
        let mut entered = Vec::new();
        simulate_routes(&net, &trips, Some(ways), &[], STREET, &mut |r| {
            if let Kind::Enter(l) = r.kind {
                entered.push((r.vehicle, l));
            }
        })
        .map(|_| entered)
    };
    let entered = go(vec![vec![2, 3], vec![1, 3]]).unwrap();
    assert!(entered.contains(&(0, 2)) && entered.contains(&(1, 1)) && entered.len() == 6);
    for bad in [vec![3], vec![1], vec![1, 3, 9], vec![]] {
        assert!(go(vec![bad, vec![1, 3]]).is_err());
    }
    assert!(go(vec![vec![1, 3]]).is_err());
}

#[test]
fn a_planned_route_is_changed_at_home_when_it_is_closed_by_then() {
    // The way over link 1 leads into link 2, where one cannot turn; link 3 goes round.
    let ways = [(0, 1, 500), (1, 2, 500), (2, 3, 500), (1, 3, 3000), (3, 0, 100)];
    let net = Network::new(4, ways.map(|(a, b, m)| road(a, b, m, 1800)).to_vec()).unwrap();
    let trips = cars(2, 200_000, 0, 4);
    let mut seen = Vec::new();
    let shut = [Closure { link: 2, from: 60_000, until: 9_000_000 }];
    simulate_routes(&net, &trips, Some(vec![vec![1, 2, 4]; 2]), &shut, STREET, &mut |r| seen.push((r.vehicle, r.kind))).unwrap();
    // The first is caught on the way in, the second hears of it before setting out.
    assert!(seen.contains(&(0, Kind::NoRoute)));
    assert!(seen.contains(&(1, Kind::Enter(3))) && seen.contains(&(1, Kind::Arrive)) && !seen.contains(&(1, Kind::Reroute)));
}

#[test]
fn a_full_circle_does_not_lock_forever() {
    // A roundabout of four short links; every car goes three quarters of the way round.
    let net = Network::new(4, (0..4).map(|i| road(i, (i + 1) % 4, 30, 1800)).collect()).unwrap();
    let trips: Vec<Trip> = (0..200).map(|k| Trip { depart: 0, mode: Mode::Car, origin: k % 4, dest: (k + 2) % 4 }).collect();
    let out = run(&net, &trips, &[]);
    assert!(out.circles_freed > 0);
    assert_eq!(count(&out, Kind::Arrive), 200);
}

/// SplitMix64: enough for a toy demand that depends only on the seed.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % n
    }
}

#[test]
fn jammed_random_cities_keep_every_rule_and_repeat_exactly() {
    let side = 6;
    let mut circles = 0;
    let mut stranded = 0;
    let mut previous = None;
    for seed in 101..=130 {
        let build = || {
            let mut rng = Rng(seed);
            let mut links = Vec::new();
            for y in 0..side {
                for x in 0..side {
                    let a = y * side + x;
                    let mut both = |b: usize| {
                        for (from, to) in [(a, b), (b, a)] {
                            let mut l = road(from, to, 20 + rng.below(150), 300 + rng.below(1500));
                            l.motorcycles = rng.below(10) > 0;
                            links.push(l);
                        }
                    };
                    if x + 1 < side {
                        both(a + 1);
                    }
                    if y + 1 < side {
                        both(a + side);
                    }
                }
            }
            let n = links.len() as u64;
            let mut trips = Vec::new();
            while trips.len() < 1500 {
                let origin = rng.below(n) as usize;
                let mode = if rng.below(2) == 0 && links[origin].motorcycles { Mode::Motorcycle } else { Mode::Car };
                trips.push(Trip { depart: rng.below(900_000), mode, origin, dest: rng.below(n) as usize });
            }
            let closures: Vec<Closure> = (0..12)
                .map(|_| {
                    let from = rng.below(900_000);
                    Closure { link: rng.below(n) as usize, from, until: from + 1 + rng.below(1_200_000) }
                })
                .collect();
            (Network::new(side * side, links).unwrap(), trips, closures)
        };
        let (net, trips, closures) = build();
        let mixed = Traffic { scale: 1 + seed % 3, ..STREET };
        let traffic = match seed % 4 {
            0 | 2 => Traffic::default(),
            1 => mixed,
            _ => Traffic { squeeze: Some(10_000), credit_percent: 100, ..mixed },
        };
        assert_eq!(traffic.squeeze.is_some(), run_with(&net, &trips, &closures, traffic).squeezed > 0);
        let out = run_with(&net, &trips, &closures, traffic);
        let (net, trips, closures) = build();
        assert_eq!(out, simulate(&net, &trips, &closures, traffic).unwrap(), "seed {seed} did not repeat");
        assert_ne!(previous.as_ref(), Some(&out));
        circles += out.circles_freed;
        stranded += count(&out, Kind::NoRoute);
        previous = Some(out);
    }
    println!("circles freed {circles}, gave up {stranded} of {}", 30 * 1500);
    assert!(circles > 0 && stranded > 0, "the toy must be jammed enough to test these");
}

#[test]
fn the_guided_search_finds_ways_as_quick_as_any() {
    for seed in 1..=20 {
        let mut rng = Rng(seed);
        let nodes = 40;
        let mut links = Vec::new();
        for _ in 0..110 {
            let (a, b) = (rng.below(nodes) as usize, rng.below(nodes) as usize);
            let mut l = road(a, b, 10 + rng.below(500), 600);
            l.motorcycles = rng.below(4) > 0;
            links.push(l);
        }
        let net = Network::new(nodes as usize, links).unwrap();
        // Links slower than when empty, as in traffic.
        let slow: Vec<Ms> = net.links().iter().map(|l| l.free_flow() * (100 + rng.below(200)) / 100).collect();
        let guide = Guide::new(&net, Mode::Motorcycle, 0, 4);
        let mut search = Search::new(&net);
        for from in 0..nodes as usize {
            // Bellman-Ford, too simple to be wrong.
            let mut want = vec![Ms::MAX; nodes as usize];
            want[from] = 0;
            for _ in 0..nodes {
                for (i, l) in net.links().iter().enumerate() {
                    if l.motorcycles && want[l.from] < Ms::MAX {
                        want[l.to] = want[l.to].min(want[l.from] + slow[i]);
                    }
                }
            }
            for (to, &want) in want.iter().enumerate() {
                let got = search.fastest(&net, &guide, from, to, |l, _| slow[l]);
                assert_eq!(got.as_ref().map_or(Ms::MAX, |g| g.0), want, "seed {seed}: {from} to {to}");
                if let Some((time, way)) = got {
                    assert_eq!(way.iter().map(|&l| slow[l]).sum::<Ms>(), time);
                    let mut at = from;
                    for l in way {
                        assert!(net.links()[l].from == at && net.links()[l].motorcycles);
                        at = net.links()[l].to;
                    }
                    assert_eq!(at, to);
                }
            }
        }
    }
}

#[test]
fn bad_input_is_refused() {
    assert!(Network::new(1, vec![road(0, 1, 100, 600)]).is_err());
    assert!(Network::new(2, vec![road(0, 1, 100, 0)]).is_err());
    let net = Network::new(2, vec![road(0, 1, 100, 600)]).unwrap();
    assert!(simulate(&net, &cars(1, 0, 0, 7), &[], Traffic::default()).is_err());
    assert!(simulate(&net, &[], &[Closure { link: 0, from: 5, until: 5 }], Traffic::default()).is_err());
}
