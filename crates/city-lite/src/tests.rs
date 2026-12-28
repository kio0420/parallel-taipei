use city_trips::{Pattern, Spot};

use super::*;

/// Homes in the west, work 5 km east, a metro line between two places farther north, and one road in
/// between with a side street that only leads away. All made up.
fn parts() -> Parts {
    let nodes: Vec<Spot> = (0..11).map(|i| (i * 500, 0)).chain([(2_000, 900)]).collect();
    let mut roads = Vec::new();
    for i in 0..10u32 {
        roads.push((i, i + 1, 500, 500));
        roads.push((i + 1, i, 500, 500));
    }
    roads.push((4, 11, 900, 900));
    let line = |platform, stops: Vec<usize>, seconds: u32, headway: u32| Pattern {
        platform,
        seconds: vec![vec![seconds; stops.len() - 1]; 2],
        stops,
        headway: vec![headway, headway * 2],
    };
    let cell = |from, to, period, journeys| Cell {
        from,
        to,
        period,
        journeys,
        bound: 0.5,
        swing: 0.25,
        metro: 0.0,
        bus: 0.0,
        felt: NO_WAY,
        level_bus: 40.0,
        level_metro: 40.0,
        pays: 0.0,
    };
    Parts {
        each: 10,
        periods: vec![(300, 720), (720, 1_560)],
        stops: vec![(0, 3_000), (5_000, 3_000), (1_000, 50), (3_000, 50)],
        stations: 2,
        patterns: vec![
            line(Some(0), vec![0, 1], 300, 300),
            line(Some(0), vec![1, 0], 300, 300),
            line(None, vec![2, 3], 400, 1_800),
        ],
        transfers: vec![],
        routes: vec![None, None, Some(7)],
        nodes,
        roads,
        halt_s: vec![20, 20],
        pace: vec![((0, 0), vec![120, 100]), ((5_000, 0), vec![240, 100])],
        zones: vec![vec![(0, 100), (0, -100)], vec![(5_000, 100), (5_000, -100)]],
        cells: vec![cell(0, 2, 0, 1_000.0), cell(2, 0, 1, 1_000.0)],
        scale: 0.04,
    }
}

const ENDS: [Spot; 2] = [(0, 0), (5_000, 0)];

fn riders(p: Parts, stops: &[Spot], headway_s: u32) -> Guess {
    let t = Town::new(p).unwrap();
    guess(&t, &plan(&t, stops).unwrap(), headway_s)
}

#[test]
fn packing_loses_nothing_that_matters() {
    let bytes = pack(&parts());
    let again = unpack(&bytes).unwrap();
    assert_eq!(pack(&again), bytes);
    let p = parts();
    assert_eq!((again.cells, again.nodes, again.roads, again.pace), (p.cells, p.nodes, p.roads, p.pace));
    assert_eq!((again.zones, again.stops, again.routes, again.halt_s), (p.zones, p.stops, p.routes, p.halt_s));
    for n in 0..bytes.len() / 4 {
        assert!(Town::unpack(&bytes[..n * 4]).is_err(), "cut off after {n} numbers");
    }
    assert!(Town::unpack(b"something else, really").is_err());
}

#[test]
fn a_plan_adds_up() {
    let t = Town::new(parts()).unwrap();
    let p = plan(&t, &[(0, 0), (2_000, 0), (5_000, 0)]).unwrap();
    assert_eq!(p.out.iter().map(|l| l.metres).collect::<Vec<_>>(), [2_000, 3_000]);
    // 120 s per km near the start, 240 near the end, and a halt.
    assert_eq!(p.out.iter().map(|l| l.seconds[0]).collect::<Vec<_>>(), [2 * 120 + 20, 3 * 240 + 20]);
    assert_eq!(p.times(0), [1_000, 1_000]);
    // Out and back with five minutes of rest at each end: 2,600 s.
    assert_eq!([p.buses(2_600), p.buses(2_599), p.buses(600)], [1, 2, 5]);
    assert_eq!(p.out[0].road, [0, 1, 2, 3, 4]);
    assert_eq!(p.back[1].road, [4, 3, 2, 1, 0]);
    assert!(plan(&t, &[(0, 0)]).is_err());
    assert!(plan(&t, &[(0, 0), (0, 0)]).is_err());
}

#[test]
fn dead_ends_are_told_and_the_other_side_of_the_road_is_found() {
    let t = Town::new(parts()).unwrap();
    // One can drive there, but not back.
    assert_eq!(plan(&t, &[(0, 0), (2_000, 900)]).unwrap_err(), "no road between two stops");
    // Two lines 30 m apart, one for each direction, joined far away on both ends.
    let mut p = parts();
    p.nodes = vec![(0, 0), (1_000, 0), (0, 30), (1_000, 30), (-3_000, 0), (4_000, 0)];
    p.roads = vec![
        (0, 1, 1_000, 1_000),
        (3, 2, 1_000, 1_000),
        (1, 5, 3_000, 3_000),
        (5, 3, 3_000, 3_000),
        (2, 4, 3_000, 3_000),
        (4, 0, 3_000, 3_000),
    ];
    let t = Town::new(p).unwrap();
    let p = plan(&t, &[(0, 0), (1_000, 0)]).unwrap();
    assert_eq!((p.out[0].metres, p.back[0].metres), (1_000, 1_000));
    assert_eq!((&p.out[0].road, &p.back[0].road), (&vec![0, 1], &vec![3, 2]));
}

#[test]
fn routes_that_go_the_same_way_are_named() {
    let t = Town::new(parts()).unwrap();
    let p = plan(&t, &[(0, 0), (1_000, 0), (3_000, 0), (5_000, 0)]).unwrap();
    assert_eq!((p.covered, p.routes), (40, vec![(7, 40)]));
    let p = plan(&t, &[(3_000, 0), (1_000, 0)]).unwrap();
    assert_eq!((p.covered, p.routes), (0, vec![]), "the other direction is not served");
}

#[test]
fn riders_follow_the_logit_model() {
    let g = riders(parts(), &ENDS, 600);
    // Morning: 100 m on foot at both ends, 5 minutes of waiting, 5 km at 120 s with a halt.
    let walk = f64::from(100 * 1083 / 1000);
    let felt = (4.0 * walk + 2.0 * 300.0 + 5.0 * 120.0 + 20.0) / 60.0;
    let new = (0.04 * (40.0 - felt)).exp();
    // All have a vehicle and take it half of the time; a tour is two journeys.
    let still = 0.5 / (0.5 + 0.5 * (1.0 + new).powi(2));
    let want = 1_000.0 * (1.0 - still) * new / (1.0 + new);
    assert!((g.by_period[0] - want).abs() < 0.01, "{} is not {want}", g.by_period[0]);
    assert!((g.instead[0] - (0.5 - still) * 1_000.0 * 2.0).abs() < 60.0);
    assert!((g.riders - g.by_period.iter().sum::<f64>()).abs() < 1e-6);
    assert!((g.instead.iter().sum::<f64>() - g.riders).abs() < 1e-6);
    // Out in the morning and home later.
    assert!((g.boarding[0] - g.by_period[0]).abs() < 1e-6 && (g.boarding[1] - g.by_period[1]).abs() < 1e-6);
    assert!((g.fullest[0] - g.by_period[0] / (420.0 / 10.0)).abs() < 1e-6);
}

#[test]
fn people_who_cannot_drive_or_always_do_are_told_apart() {
    let mut p = parts();
    // Half always drive, the others never: nobody gives up a vehicle.
    p.cells.iter_mut().for_each(|c| c.swing = 0.0);
    let g = riders(p, &ENDS, 600);
    assert_eq!(g.instead[0], 0.0);
    assert!(g.riders < riders(parts(), &ENDS, 600).riders);
}

#[test]
fn better_buses_have_more_riders_and_useless_ones_none() {
    let at = |headway| riders(parts(), &ENDS, headway).riders;
    assert!(at(300) > at(600) && at(600) > at(1_200));
    assert_eq!(at(1_200), at(3_600), "nobody waits longer than 10 minutes");
    let mut p = parts();
    p.cells.iter_mut().for_each(|c| (c.metro, c.felt, c.level_bus) = (0.9, 5.0, -100.0));
    assert!(riders(p, &ENDS, 300).riders < 20.0, "the metro is far better");
    assert_eq!(riders(parts(), &[(1_500, 0), (3_500, 0)], 300).riders, 0.0, "too far to walk to");
    let mut p = parts();
    p.zones[1] = vec![(300, 100)];
    assert_eq!(riders(p, &[(0, 0), (300, 0)], 300).riders, 0.0, "sooner on foot");
}

#[test]
fn a_new_bus_leaves_the_metro_on_the_list() {
    // Half take the metro, the others walk or cycle. The bus is a little better than the metro.
    let mut p = parts();
    p.cells.iter_mut().for_each(|c| (c.metro, c.felt, c.level_bus) = (0.5, 40.0, 25.0));
    let g = riders(p, &ENDS, 600);
    assert!(g.riders > 0.0 && g.instead[0] > 0.0, "more to choose from, fewer in cars: {:?}", g.instead);
    // With buses as good as the new one there already, nobody new comes for it.
    let mut p = parts();
    p.cells.iter_mut().for_each(|c| (c.bus, c.felt, c.level_bus) = (0.5, 1.0, 0.0));
    assert_eq!(riders(p, &ENDS, 600).riders, 0.0);
}

#[test]
fn a_bus_to_the_metro_is_used_with_it() {
    // Work moves next to the far station; the bus only reaches the near one.
    let mut p = parts();
    p.nodes = vec![(0, 0), (0, 3_000)];
    p.roads = vec![(0, 1, 3_000, 3_000), (1, 0, 3_000, 3_000)];
    p.zones[1] = vec![(5_000, 3_000)];
    p.cells.iter_mut().for_each(|c| c.level_bus = -200.0);
    let g = riders(p, &[(0, 0), (0, 3_000)], 300);
    assert!(g.by_period.iter().all(|r| *r > 50.0), "{:?}", g.by_period);
}

#[test]
fn the_browser_gets_words_not_crashes() {
    let t = Town::new(parts()).unwrap();
    assert!(describe(&t, &ENDS, 60, false).is_err());
    let v = describe(&t, &ENDS, 600, true).unwrap();
    assert!(v.get("riders").is_none());
    assert_eq!(v["metres"], serde_json::json!([5_000, 5_000]));
    assert_eq!(v["seconds"][0].as_array().unwrap().len(), 2);
    assert!(describe(&t, &ENDS, 600, false).unwrap()["riders"].as_f64().unwrap() > 0.0);
}
