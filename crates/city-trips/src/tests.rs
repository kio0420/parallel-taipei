use super::*;
use city_core::{Closure, Guide, Link, Mode, Ms, Network, Traffic};
use city_people::{Activity, Citizen, Kind, Role, DAY_END, DAY_START};

/// Stations 0, 1, 2 on line 7 and 1, 3 on line 8, 2 km apart; stops 4 and 5 of a bus beside 0 and 2;
/// stop 6 far from everything but the bus.
fn small() -> Transit {
    let spots = vec![(0, 0), (2_000, 0), (4_000, 0), (2_000, 2_000), (100, 0), (4_000, 100), (9_000, 0)];
    let line = |platform, stops: &[usize], leg: u32, headway: [u32; 2]| Pattern {
        platform,
        stops: stops.to_vec(),
        seconds: vec![vec![leg; stops.len() - 1]; 2],
        headway: headway.to_vec(),
    };
    let patterns = vec![
        line(Some(7), &[0, 1, 2], 120, [300, 300]),
        line(Some(8), &[1, 3], 120, [600, 600]),
        line(None, &[4, 5, 6], 500, [3_600, 0]),
    ];
    Transit::new(spots, 4, patterns, &[(1, 1, 2)], Rules::default()).unwrap()
}

#[test]
fn a_metro_trip_adds_up() {
    let t = small();
    let mut w = t.workspace();
    let at = |to: usize, metro: bool, period: usize, w: &mut Workspace| {
        t.spread(&[(0, Reach::start(60, &t.rules))], period, metro, None, w)[to]
    };
    // Walk 60, in 60, wait 150, ride 240, out 60.
    let r = at(2, true, 0, &mut w);
    assert_eq!((r.time, r.walk, r.metro, r.buses, r.metro_m), (570, 180, Some((0, 2)), 0, 4_000));
    // Walking and waiting count double, and 300 for the ride.
    assert_eq!(r.cost, 180 * 2 + 150 * 2 + 300 + 240);
    // Changing at station 1: 120 s on foot, then half of ten minutes.
    let r = at(3, true, 0, &mut w);
    assert_eq!((r.time, r.metro, r.metro_m), (60 + 60 + 150 + 120 + 120 + 300 + 120 + 60, Some((0, 3)), 4_000));
    // Without the metro, the bus next door; it waits for 10 minutes at most, not 30.
    let r = at(6, false, 0, &mut w);
    assert_eq!((r.time, r.buses, r.metro), (60 + 108 + 600 + 1_000, 1, None));
    assert!(!at(3, false, 0, &mut w).possible());
    assert!(!at(6, true, 1, &mut w).possible(), "no bus at that time of day");
}

#[test]
fn stopping_early_changes_nothing_for_the_stops_asked_for() {
    // A town of random lines.
    let mut random = Random(5);
    let spots: Vec<Spot> = (0..300).map(|_| (random.below(9_000) as i32, random.below(9_000) as i32)).collect();
    let patterns = (0..60)
        .map(|i| {
            let metro = i % 6 == 0;
            let n = 3 + random.below(8) as usize;
            Pattern {
                platform: metro.then_some(i / 6 % 4),
                stops: (0..n).map(|_| random.below(if metro { 40 } else { 300 }) as usize).collect(),
                seconds: vec![(1..n).map(|_| 30 + random.below(200) as u32).collect()],
                headway: vec![120 + random.below(1_800) as u32],
            }
        })
        .collect();
    let changes: Vec<_> = (0..40).map(|s| (s, s, 3)).collect();
    let t = Transit::new(spots, 40, patterns, &changes, Rules::default()).unwrap();
    let mut w = t.workspace();
    for from in 0..40 {
        let start = [(from, Reach::start(0, &t.rules))];
        let all = t.spread(&start, 0, true, None, &mut w).to_vec();
        let wanted: Vec<usize> = (0..10).map(|_| random.below(300) as usize).collect();
        let some = t.spread(&start, 0, true, Some(&wanted), &mut w);
        for &s in &wanted {
            assert_eq!(some[s].cost, all[s].cost);
        }
        assert!(all.iter().all(|r| !r.possible() || r.time <= r.cost));
    }
}

#[test]
fn broken_lines_are_refused() {
    let p = |stops: Vec<usize>, seconds: Vec<u32>| Pattern { platform: None, stops, seconds: vec![seconds], headway: vec![60] };
    for bad in [p(vec![0], vec![]), p(vec![0, 1], vec![]), p(vec![0, 9], vec![5])] {
        assert!(Transit::new(vec![(0, 0), (1, 1)], 0, vec![bad], &[], Rules::default()).is_err());
    }
}

#[test]
fn near_finds_the_same_as_looking_at_everything() {
    let mut random = Random(3);
    let spots: Vec<Spot> = (0..500).map(|_| (random.below(5_000) as i32 - 2_500, random.below(5_000) as i32 - 2_500)).collect();
    let grid = Grid::new(spots.clone(), 300);
    let mut near = Vec::new();
    for at in spots.iter().take(50) {
        grid.near(*at, 700, &mut near);
        near.sort_unstable();
        let want: Vec<_> = spots.iter().enumerate().map(|(i, s)| (i, metres(*at, *s))).filter(|n| n.1 <= 700).collect();
        assert_eq!(near, want);
    }
}

#[test]
fn exponentials() {
    for x in [0.0, -0.001, -0.5, -1.0, -10.0, -100.0, -690.0] {
        assert!((exp(x) / f64::exp(x) - 1.0).abs() < 1e-9, "{x}");
    }
    assert_eq!(exp(-1e9), 0.0);
}

fn leg(minutes: [f32; WAYS]) -> Leg {
    let options = std::array::from_fn(|i| Option_ { minutes: minutes[i], metro: i == 2 || i == 4, bus: i == 3 });
    Leg { options, surveyed: true }
}

const NO: f32 = f32::INFINITY;

fn count(tour: &Tour, w: &[f64; 6], way: Way) -> f64 {
    let mut random = Random(9);
    let n = 20_000;
    (0..n).filter(|_| choose(tour, w, &Taste::default(), &mut random)[0] == way).count() as f64 / f64::from(n)
}

#[test]
fn chances_follow_the_logit_formula() {
    // Walk 10 minutes, metro 20, car 30.
    let tour = Tour { group: 0, legs: vec![leg([10.0, NO, 20.0, NO, NO, 30.0, NO, NO, NO])] };
    let e = |m: f64| f64::exp(-0.04 * m);
    let all = e(10.0) + e(20.0) + 2.0 * e(30.0);
    let w = [1.0, 1.0, 1.0, 1.0, 1.0, 2.0];
    for (way, want) in [(Way::Walk, e(10.0)), (Way::Transit, e(20.0)), (Way::Car, 2.0 * e(30.0)), (Way::Bike, 0.0)] {
        assert!((count(&tour, &w, way) - want / all).abs() < 0.01, "{way:?}");
    }
}

#[test]
fn a_vehicle_is_taken_for_the_whole_tour_or_not_at_all() {
    // The car is good on the way out and impossible back: nobody may leave it behind.
    let good = leg([60.0, NO, 60.0, NO, NO, 1.0, NO, NO, NO]);
    let back = leg([60.0, NO, 60.0, NO, NO, NO, NO, NO, NO]);
    let w = [1.0; 6];
    assert_eq!(count(&Tour { group: 0, legs: vec![good.clone(), back] }, &w, Way::Car), 0.0);
    // Without any other way there, it has to be the car.
    let only = leg([NO, NO, NO, NO, NO, 90.0, NO, NO, NO]);
    assert_eq!(count(&Tour { group: 0, legs: vec![good.clone(), only] }, &w, Way::Car), 1.0);
    let tour = Tour { group: 0, legs: vec![good.clone(), good] };
    let mut random = Random(1);
    let mut mixed = 0;
    for _ in 0..2_000 {
        let ways = choose(&tour, &w, &Taste::default(), &mut random);
        assert_eq!(ways[0] == Way::Car, ways[1] == Way::Car);
        mixed += i32::from(ways[0] != ways[1]);
    }
    assert!(mixed > 0, "without a car each leg is free");
    // Two legs of 59 minutes less: (e^2.36)^2 against 2 ways twice.
    let e = f64::exp(-0.04 * 1.0) / f64::exp(-0.04 * 60.0) / 2.0;
    assert!((count(&tour, &w, Way::Car) - e * e / (1.0 + e * e)).abs() < 0.01);
}

#[test]
fn tuning_reaches_the_wanted_shares_and_leaves_out_who_is_not_surveyed() {
    let mut random = Random(4);
    let mut tours: Vec<Tour> = (0..3_000)
        .map(|i| {
            let m = |r: &mut Random| 5.0 + r.below(60) as f32;
            let legs = (0..2).map(|_| leg(std::array::from_fn(|_| m(&mut random)))).collect();
            Tour { group: i % 2, legs }
        })
        .collect();
    for t in tours.iter_mut().step_by(7) {
        t.legs[0].surveyed = false;
        t.legs[1].surveyed = false;
        t.legs[0].options = [NONE; WAYS];
        t.legs[0].options[0] = Option_ { minutes: 1.0, metro: false, bus: false };
    }
    let wanted = [[20.0, 4.0, 16.0, 14.0, 20.0, 16.0], [12.0, 2.0, 11.0, 10.0, 39.0, 18.0]];
    let (weights, got) = tune(&tours, &wanted, &Taste::default(), 60);
    for (g, want) in got.iter().zip(&wanted) {
        let sum: f64 = want.iter().sum();
        assert!(g.iter().zip(want).all(|(a, b)| (a - b / sum).abs() < 1e-3), "{g:?}");
    }
    assert!(weights.iter().all(|w| w[0] == 1.0));

    // One leg of a tour surveyed: that one alone has to come out right.
    for t in &mut tours {
        let legs = vec![leg([5.0, NO, 9.0, NO, NO, NO, NO, NO, NO]), leg([90.0, NO, 5.0, NO, NO, NO, NO, NO, NO])];
        *t = Tour { group: 0, legs };
        t.legs[1].surveyed = false;
    }
    let (w, got) = tune(&tours, &[[60.0, 0.0, 40.0, 0.0, 0.0, 0.0]], &Taste::default(), 60);
    assert!((got[0][0] - 0.6).abs() < 1e-3 && (count(&tours[0], &w[0], Way::Walk) - 0.6).abs() < 0.01, "{got:?}");
}

fn person(home: usize, household: u32, age: Option<u8>, role: Role) -> Citizen {
    let day = vec![Activity { kind: Kind::Home, zone: home, point: 0, from: DAY_START, until: DAY_END }];
    Citizen { home, household, age, role, day }
}

#[test]
fn vehicles_go_to_grown_ups_and_first_one_to_each_household() {
    // 100 households of a worker, another adult and a child.
    let people: Vec<Citizen> = (0..300)
        .map(|i| person(0, i / 3, Some([7, 7, 1][i as usize % 3]), [Role::Worker, Role::Neither, Role::Student][i as usize % 3]))
        .chain([person(1, 100, None, Role::Worker)])
        .collect();
    let things = |cars, motorcycles| equip(&people, &Owned { cars: vec![cars], motorcycles: vec![motorcycles] }, 200, 1);
    let t = things(80, 120);
    assert_eq!((t[..300].iter().filter(|b| b.car).count(), t[..300].iter().filter(|b| b.motorcycle).count()), (80, 120));
    for (i, b) in t[..300].iter().enumerate() {
        assert!(!(b.car || b.motorcycle) || i % 3 != 2, "a child with a vehicle");
        assert!(!b.car || i % 3 == 0, "the one who works drives");
        assert_eq!(b.car_at_home, !b.car && t[i / 3 * 3].car);
    }
    let t = things(130, 0);
    assert!((0..100).all(|h| t[h * 3].car), "a second car only when every household has one");
    assert_eq!(t[..300].iter().filter(|b| b.car).count(), 130);
    let mut value: Vec<u32> = t.iter().map(|b| b.value_of_time).collect();
    value.sort_unstable();
    assert_eq!((value[150], value[0], value[300]), (200, 80, 500));
}

#[test]
fn bikes_are_never_made_or_lost() {
    let station = |docks, bikes, others| Station { docks, bikes, others };
    let ride = |start, from, to| BikeRide { start, ride: 600, from, to };
    let stations = vec![station(2, 2, vec![(1, 200)]), station(3, 1, vec![(0, 200), (2, 900)]), station(2, 2, vec![(1, 900)])];
    // Three leave station 0: the third walks to station 1. A fourth finds nothing.
    let out = borrow(&stations, &[ride(0, 0, 2), ride(1, 0, 2), ride(2, 0, 1), ride(3, 0, 1)]);
    assert_eq!((out.no_bike, out.elsewhere, out.done), (1, 1, 3));
    // Station 2 is full: both go on to station 1.
    assert_eq!((out.returned_elsewhere, out.bikes_at_end.clone(), out.by_hour[0]), (2, vec![0, 3, 2], 3));

    // Nobody walks 400 s for a bike.
    let far = [station(2, 0, vec![(1, 400)]), station(2, 2, vec![(0, 400)])];
    assert_eq!(borrow(&far, &[ride(0, 0, 1)]).no_bike, 1);

    let mut random = Random(8);
    let stations: Vec<Station> = (0..30)
        .map(|i| station(5 + random.below(9) as u32, random.below(6) as u32, vec![((i + 1) % 30, 100), ((i + 7) % 30, 250)]))
        .collect();
    let rides: Vec<BikeRide> =
        (0..3_000).map(|_| ride(random.below(40_000) as u32, random.below(30) as usize, random.below(4) as usize)).collect();
    let out = borrow(&stations, &rides);
    assert_eq!(out.bikes_at_end.iter().sum::<u32>(), stations.iter().map(|s| s.bikes).sum());
    assert!(out.bikes_at_end.iter().zip(&stations).all(|(b, s)| *b <= s.docks));
    assert_eq!(out.done + out.far_away + out.no_bike, 3_000);
    assert!(out.no_bike > 0 && out.waits > 0 && out.far_away > 0);
    assert_eq!(out, borrow(&stations, &rides));
}

fn street(from: usize, to: usize, metres: u64, per_hour: u64) -> Link {
    Link { from, to, length_mm: metres * 1000, speed_mm_s: 10_000, per_hour, lanes: 1, cars: true, motorcycles: true }
}

/// Everybody drives from node 0 to node 3 between 8 and 9, or takes a metro that needs `metro` minutes.
fn toy_morning(net: &Network, n: u64, metro: f32) -> (Vec<Tour>, Vec<Stage>, Plans) {
    let car = Drive { way: Way::Car, extra: 0.0, park: 0 };
    let at = |i: u64| 28_800_000 + i * 3_600_000 / n;
    let stage = |i| Stage { from: 0, to: 3, at: at(i), to_be_there: false, drives: [Some(car), None] };
    let guide = Guide::new(net, Mode::Car, 0, 2);
    let way = city_core::Search::new(net).fastest(net, &guide, 0, 3, |l, _| net.links()[l].free_flow()).unwrap();
    let options = leg([NO, NO, metro, NO, NO, way.0 as f32 / 60_000.0, NO, NO, NO]);
    let tours = (0..n).map(|_| Tour { group: 0, legs: vec![options.clone()] }).collect();
    let plans = Plans {
        way: vec![Way::Car; n as usize],
        roads: vec![way.1; n as usize],
        start: (0..n).map(at).collect(),
        expected: vec![[Some(way.0), None]; n as usize],
    };
    (tours, (0..n).map(stage).collect(), plans)
}

type Day = (Vec<Tour>, Vec<Stage>, Plans);

fn repeat(net: &Network, closures: &[Closure], day: &mut Day, how: &Learning) -> Vec<Round> {
    repeat_with(net, closures, day, how, Traffic::default())
}

fn repeat_with(net: &Network, closures: &[Closure], day: &mut Day, how: &Learning, traffic: Traffic) -> Vec<Round> {
    let (car, motorcycle) = (Guide::new(net, Mode::Car, 0, 2), Guide::new(net, Mode::Motorcycle, 0, 2));
    let place = Place { net, guides: [&car, &motorcycle], traffic, closures };
    learn(&place, &mut day.0, &day.1, &[[1.0; 6]], &Taste::default(), &mut day.2, how, None, &|_| false, |_, _, _| {}).unwrap().0
}

#[test]
fn a_closure_at_night_does_not_make_people_forget_the_roads() {
    let net = Network::new(
        4,
        vec![street(0, 1, 100, 3_600), street(1, 2, 1_000, 600), street(1, 2, 4_000, 1_500), street(2, 3, 100, 3_600)],
    )
    .unwrap();
    let guides = [Mode::Car, Mode::Motorcycle].map(|m| Guide::new(&net, m, 0, 2));
    let how = Learning { modes: false, ..Learning::default() };
    let mut day = toy_morning(&net, 1_800, NO);
    let go = |closures: &[Closure], how: &Learning, past: Option<&Past>, day: &mut Day| {
        let place = Place { net: &net, guides: [&guides[0], &guides[1]], traffic: Traffic::default(), closures };
        learn(&place, &mut day.0, &day.1, &[[1.0; 6]], &Taste::default(), &mut day.2, how, past, &|_| false, |_, _, _| {})
            .unwrap()
    };
    let (usual, past) = go(&[], &how, None, &mut day);
    assert_eq!(past.days, usual.len());
    let mut twin = (day.0.clone(), toy_morning(&net, 1_800, NO).1, day.2.clone());
    let mut third = (day.0.clone(), toy_morning(&net, 1_800, NO).1, day.2.clone());
    // One minute, long after the last car.
    let night = [Closure { link: 1, from: 72_000_000, until: 72_060_000 }];
    let closed = go(&night, &how, Some(&past), &mut day).0;
    let as_long = Learning { least: closed.len(), most: closed.len(), ..how };
    let same = go(&[], &as_long, Some(&past), &mut twin).0;
    let minutes = |r: &[Round]| r.iter().map(|r| r.minutes).collect::<Vec<_>>();
    println!("{:.2?}\n{:.2?}\n{:.2?}", minutes(&usual), minutes(&closed), minutes(&same));
    assert_eq!(minutes(&closed), minutes(&same), "the same people choose again on the same days");
    // One quiet day does not wipe out what the days before were like.
    let one = Learning { least: 1, most: 1, ..how };
    let first = go(&[], &one, None, &mut toy_morning(&net, 1_800, NO)).1;
    let jam = first.profile.time(Mode::Car, 1, 30_600_000);
    let after = go(&[], &one, Some(&first), &mut toy_morning(&net, 1, NO)).1.profile.time(Mode::Car, 1, 30_600_000);
    assert!(jam > 600_000 && after > jam / 2 && after < jam, "{jam} {after}");
    // Others choose again than on the first days, and `least` keeps on when all is stable.
    let longer = go(&[], &Learning { least: closed.len() + 3, ..how }, Some(&past), &mut third).0;
    assert!(longer.len() >= closed.len() + 3 && longer[closed.len() - 1].stable, "{}", longer.len());
    assert_ne!(longer[0].chose, usual[0].chose);
}

#[test]
fn drivers_learn_to_share_two_roads() {
    // 1,800 cars in an hour: the short road takes 600 of them, the long one 1,500 and 5 more minutes.
    let net = Network::new(
        4,
        vec![street(0, 1, 100, 3_600), street(1, 2, 1_000, 600), street(1, 2, 4_000, 1_500), street(2, 3, 100, 3_600)],
    )
    .unwrap();
    let mut day = toy_morning(&net, 1_800, NO);
    let how = Learning { modes: false, ..Learning::default() };
    let rounds = repeat(&net, &[], &mut day, &how);
    println!("{:.1?}", rounds.iter().map(|r| (r.minutes, r.gap)).collect::<Vec<_>>());
    let last = rounds.last().unwrap();
    assert!(last.stable, "stable after {} rounds", rounds.len());
    assert_eq!((last.drivers, last.arrived), (1_800, 1_800));
    // At first all queue for the short road: up to two hours. In the end nobody waits much longer
    // than the long road takes: 7 minutes.
    assert!(rounds[0].minutes > 50.0 && last.minutes < 9.0, "{} {}", rounds[0].minutes, last.minutes);
    let long = day.2.roads.iter().filter(|r| r.contains(&2)).count();
    assert!((1_000..1_300).contains(&long), "{long} on the long road");
    // The same again, whatever the threads do.
    let mut twin = toy_morning(&net, 1_800, NO);
    assert_eq!(repeat(&net, &[], &mut twin, &how), rounds);
    assert_eq!(twin.2, day.2);
}

#[test]
fn a_jam_makes_people_take_the_metro_until_both_are_as_good() {
    let net =
        Network::new(4, vec![street(0, 1, 1_000, 72_000), street(1, 2, 1_000, 6_000), street(2, 3, 1_000, 72_000)]).unwrap();
    let mut day = toy_morning(&net, 18_000, 30.0);
    let rounds = repeat(&net, &[], &mut day, &Learning { most: 60, ..Learning::default() });
    let last = rounds.last().unwrap();
    println!("{:.1?}", rounds.iter().map(|r| (r.minutes, r.shares[5], r.drift)).collect::<Vec<_>>());
    assert!(last.stable && rounds[0].drift > 20.0);
    // As many drive as the logit model expects from what everybody knows.
    let want = day.0.iter().map(|t| {
        let e = |k: usize| f64::exp(-0.04 * f64::from(t.legs[0].options[k].minutes));
        100.0 * e(5) / (e(5) + e(2)) / 18_000.0
    });
    let (want, got) = (want.sum::<f64>(), last.shares[Way::Car as usize]);
    assert!((got - want).abs() < 4.0 && (45.0..75.0).contains(&got), "{got} but {want}");
}

#[test]
fn a_closure_hurts_more_on_the_first_day_than_once_everybody_knows() {
    let net = Network::new(
        4,
        vec![
            street(0, 1, 500, 3_600),
            street(1, 2, 1_000, 1_200),
            street(0, 2, 2_500, 1_200),
            street(2, 3, 100, 3_600),
            street(1, 2, 6_000, 1_200),
        ],
    )
    .unwrap();
    let mut day = toy_morning(&net, 900, NO);
    let how = Learning { modes: false, ..Learning::default() };
    let usual = repeat(&net, &[], &mut day, &how).last().unwrap().minutes;
    let closed = [Closure { link: 1, from: 0, until: 100_000_000 }];
    let rounds = repeat(&net, &closed, &mut day, &how);
    let (surprise, known) = (rounds[0].minutes, rounds.last().unwrap().minutes);
    assert!(usual < known && known + 1.0 < surprise, "usual {usual}, first day {surprise}, later {known}");
    assert!(day.2.roads.iter().all(|r| !r.contains(&1)), "nobody plans to use it any more");
}

#[test]
fn one_in_ten_and_one_in_a_hundred_agree_on_what_a_closure_does() {
    // 9,000 cars in an hour, of which 900 or 90 are simulated.
    let net = Network::new(
        4,
        vec![
            street(0, 1, 5_000, 36_000),
            street(1, 2, 10_000, 8_000),
            street(0, 2, 25_000, 8_000),
            street(2, 3, 1_000, 36_000),
            street(1, 2, 60_000, 12_000),
        ],
    )
    .unwrap();
    let closed = [Closure { link: 1, from: 0, until: 100_000_000 }];
    let how = Learning { modes: false, ..Learning::default() };
    let minutes = [10, 100].map(|scale| {
        let traffic = Traffic { scale, credit_percent: 100, squeeze: Some(10_000), ..Traffic::default() };
        let mut day = toy_morning(&net, 9_000 / scale, NO);
        let usual = repeat_with(&net, &[], &mut day, &how, traffic).last().unwrap().minutes;
        let rounds = repeat_with(&net, &closed, &mut day, &how, traffic);
        [usual, rounds[0].minutes, rounds.last().unwrap().minutes]
    });
    for [usual, surprise, known] in minutes {
        assert!(usual + 1.0 < known && known + 1.0 < surprise, "{minutes:?}");
    }
}

#[test]
fn who_has_to_be_there_sets_out_earlier_when_it_takes_longer() {
    let net = Network::new(4, vec![street(0, 1, 100, 3_600), street(1, 2, 1_000, 600), street(2, 3, 100, 3_600)]).unwrap();
    let mut day = toy_morning(&net, 300, NO);
    for s in &mut day.1 {
        (s.at, s.to_be_there) = (32_400_000, true);
    }
    day.2.start.fill(32_400_000 - 120_000);
    let how = Learning { modes: false, most: 40, ..Learning::default() };
    let rounds = repeat(&net, &[], &mut day, &how);
    // 300 cars need half an hour through the narrow road.
    let first: Ms = *day.2.start.iter().min().unwrap();
    assert!(rounds[0].minutes > 10.0 && rounds.last().unwrap().minutes < rounds[0].minutes);
    assert!(first < 32_400_000 - 600_000, "{first}");
}

#[test]
fn parking_and_money_count_and_a_closed_town_leaves_only_the_metro() {
    let net =
        Network::new(4, vec![street(0, 1, 1_000, 72_000), street(1, 2, 1_000, 72_000), street(2, 3, 1_000, 72_000)]).unwrap();
    let mut day = toy_morning(&net, 2_000, 20.0);
    for s in &mut day.1 {
        s.drives[0] = Some(Drive { way: Way::Car, extra: 15.0, park: 480_000 });
        (s.at, s.to_be_there) = (32_400_000 + s.at / 10, true);
    }
    let how = Learning { first: 100.0, most: 2, ..Learning::default() };
    repeat(&net, &[], &mut day, &how);
    for ((tour, stage), (way, start)) in day.0.iter().zip(&day.1).zip(day.2.way.iter().zip(&day.2.start)) {
        // Five minutes on the empty road and 15 more.
        assert!((tour.legs[0].options[Way::Car as usize].minutes - 20.0).abs() < 0.2);
        assert!(*way != Way::Car || (stage.at - 480_000 - 300_000).abs_diff(*start) < 15_000, "8 minutes to park");
    }
    let shut = [Closure { link: 1, from: 0, until: 200_000_000 }];
    let last = repeat(&net, &shut, &mut day, &how).pop().unwrap();
    assert!((last.shares[Way::Transit as usize] - 100.0).abs() < 1e-6 && last.drivers == 0);
}

#[test]
fn older_days_are_remembered() {
    let net = Network::new(
        4,
        vec![street(0, 1, 100, 3_600), street(1, 2, 1_000, 600), street(1, 2, 4_000, 1_500), street(2, 3, 100, 3_600)],
    )
    .unwrap();
    let run = |newest| {
        let mut day = toy_morning(&net, 1_800, NO);
        repeat(&net, &[], &mut day, &Learning { modes: false, most: 6, newest, ..Learning::default() })
    };
    let (all, some) = (run(100), run(30));
    assert_eq!(all[0], some[0], "one day known");
    assert_ne!(all[1].gap, some[1].gap);
}
