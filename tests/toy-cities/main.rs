//! Toy cities for the road queues (SPEC section 10). No real data.

use city_core::*;

/// Replays the records on its own and stops at the first broken rule: every vehicle in one
/// place, no link over its storage or capacity, no banned mode, nobody entering a closed link,
/// and everybody accounted for at the end.
fn audit(net: &Network, trips: &[Trip], closures: &[Closure], out: &Outcome) {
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
    let mut on = vec![0; links.len()];
    let mut last_exit = vec![None; links.len()];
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
                assert!(links[l].allows(trips[r.vehicle].mode), "banned mode on link {l}");
                assert!(!closures.iter().any(|c| c.link == l && c.from <= now && now < c.until), "entered closed link {l}");
                on[l] += 1;
                assert!(on[l] <= links[l].storage(), "link {l} is over its storage");
                *place = At::On(l);
            }
            Kind::Leave(l) => {
                assert_eq!(*place, At::On(l));
                on[l] -= 1;
                if let Some(before) = last_exit[l] {
                    assert!(now - before >= links[l].headway(), "link {l} is over its capacity");
                }
                last_exit[l] = Some(now);
                *place = At::Between(now);
            }
            Kind::Reroute => assert!(matches!(*place, At::On(_))),
            Kind::Arrive => {
                assert!(matches!(*place, At::Between(_)));
                *place = At::Arrived;
            }
            Kind::NoRoute => {
                assert!(matches!(*place, At::Beside | At::Between(_)));
                *place = At::GaveUp;
            }
        }
    }
    assert!(at.iter().all(|a| matches!(a, At::Arrived | At::GaveUp)), "somebody never finished");
}

fn run(net: &Network, trips: &[Trip], closures: &[Closure]) -> Outcome {
    let out = simulate(net, trips, closures).unwrap();
    audit(net, trips, closures, &out);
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
    assert!(simulate(&net, &bad, &[]).is_err());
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
        let out = run(&net, &trips, &closures);
        let (net, trips, closures) = build();
        assert_eq!(out, simulate(&net, &trips, &closures).unwrap(), "seed {seed} did not repeat");
        assert_ne!(previous.as_ref(), Some(&out));
        circles += out.circles_freed;
        stranded += count(&out, Kind::NoRoute);
        previous = Some(out);
    }
    println!("circles freed {circles}, gave up {stranded} of {}", 30 * 1500);
    assert!(circles > 0 && stranded > 0, "the toy must be jammed enough to test these");
}

#[test]
fn bad_input_is_refused() {
    assert!(Network::new(1, vec![road(0, 1, 100, 600)]).is_err());
    assert!(Network::new(2, vec![road(0, 1, 100, 0)]).is_err());
    let net = Network::new(2, vec![road(0, 1, 100, 600)]).unwrap();
    assert!(simulate(&net, &cars(1, 0, 0, 7), &[]).is_err());
    assert!(simulate(&net, &[], &[Closure { link: 0, from: 5, until: 5 }]).is_err());
}
