//! Boils the learned day down to the town of the quick guess (`day --lite FILE`), says what the full
//! model expects of the same new line (`day --try FILE`), and runs the quick guess (`city-cli lite`).

use std::collections::BTreeMap;

use city_core::{Network, Search};
use city_lite::{describe, pack, Cell, Parts, Town};
use city_people::Role;
use city_trips::{chances, metres, Belongings, Chances, Pattern, Random, Spot, Way};
use serde_json::{json, Value};

use crate::day::{look, spot, with_lines, City, Costs, Ground, Journey, Lines, LONGEST_WALK_M};
use crate::roads;
use crate::scenario::{renew_with_better_buses, with_new_bus, Event, Scenario, Usual, LOOSE};

/// Zones, and places in each.
const ZONES: usize = 500;
const PLACES: usize = 8;
/// Tours that are enough to know where people go.
const TOURS: usize = 150_000;
/// Bus legs whose middle lies in one square of this size share their speed.
const PACE_M: i32 = 1_000;
const FEWEST_LEGS: usize = 5;
/// A way this much longer than the straight line is not where the bus goes.
const DETOUR: u32 = 2;

/// Splits the spots into so many groups of about the same size, across the longer side each time.
fn split(spots: &mut [(Spot, u32)], into: usize, done: &mut Vec<Vec<(Spot, u32)>>) {
    if into <= 1 || spots.len() < 2 {
        done.push(spots.to_vec());
        return;
    }
    let side = |f: fn(&Spot) -> i32| {
        let all = || spots.iter().map(|s| f(&s.0));
        all().max().unwrap_or(0) - all().min().unwrap_or(0)
    };
    if side(|s| s.0) >= side(|s| s.1) {
        spots.sort_unstable_by_key(|s| (s.0 .0, s.0 .1, s.1));
    } else {
        spots.sort_unstable_by_key(|s| (s.0 .1, s.0 .0, s.1));
    }
    let half = into / 2;
    let (a, b) = spots.split_at_mut(spots.len() * half / into);
    split(a, half, done);
    split(b, into - half, done);
}

/// Zones with their places, given as numbers of `ends`, and for every end the place that stands for it,
/// counted through all zones.
fn zones(ends: &[Spot]) -> (Vec<Vec<usize>>, Vec<u32>) {
    let mut all: Vec<(Spot, u32)> = ends.iter().enumerate().map(|(i, s)| (*s, i as u32)).collect();
    let mut groups = Vec::new();
    split(&mut all, ZONES, &mut groups);
    let mut of = vec![0; ends.len()];
    let mut out = Vec::new();
    let mut place = 0;
    for g in &mut groups {
        let mut parts = Vec::new();
        split(g, PLACES, &mut parts);
        parts.retain(|p| !p.is_empty());
        for p in &parts {
            p.iter().for_each(|s| of[s.1 as usize] = place);
            place += 1;
        }
        // The middle one of each part, which is a real place on a street.
        out.push(parts.iter().map(|p| p[p.len() / 2].1 as usize).collect());
    }
    (out, of)
}

/// Roads for buses that all reach each other, with new numbers for their points.
type Streets = (Vec<Spot>, Vec<(u32, u32, u32, u32)>);

fn streets(file: &roads::File, net: &Network, points: &[Spot], middle: Spot) -> Streets {
    let good = roads::for_buses(file);
    let reached = |start: usize, back: bool| {
        let mut seen = vec![false; points.len()];
        let mut todo = vec![start];
        seen[start] = true;
        while let Some(p) = todo.pop() {
            for &l in if back { net.into(p) } else { net.out_of(p) } {
                let link = &net.links()[l];
                let next = if back { link.from } else { link.to };
                if good[l] && link.cars && !seen[next] {
                    seen[next] = true;
                    todo.push(next);
                }
            }
        }
        seen
    };
    // The nearest point may lie on a stub; take the first from which much of the city is within reach.
    let mut near: Vec<usize> = (0..points.len()).filter(|&p| net.out_of(p).iter().any(|&l| good[l])).collect();
    near.sort_unstable_by_key(|&p| (metres(points[p], middle), p));
    let much = |seen: &[bool]| seen.iter().filter(|s| **s).count() * 2 > near.len();
    let both = near.iter().take(1_000).map(|&p| (reached(p, false), reached(p, true)));
    let (there, back) = both.into_iter().find(|b| much(&b.0) && much(&b.1)).unwrap_or_default();
    if there.is_empty() {
        return (vec![middle], Vec::new());
    }
    let mut number = vec![u32::MAX; points.len()];
    let mut nodes = Vec::new();
    for p in (0..points.len()).filter(|&p| there[p] && back[p]) {
        number[p] = nodes.len() as u32;
        nodes.push(points[p]);
    }
    let mut out = Vec::new();
    for (l, link) in net.links().iter().enumerate() {
        let (a, b) = (number[link.from], number[link.to]);
        if good[l] && link.cars && a != u32::MAX && b != u32::MAX && a != b {
            out.push((a, b, (link.length_mm / 1000).max(1) as u32, (link.free_flow() / 100).max(1) as u32));
        }
    }
    out.sort_unstable();
    (nodes, out)
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_unstable_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

/// Halts, and seconds per km around some places.
type Pace = (Vec<u32>, Vec<(Spot, Vec<u32>)>);

/// How fast the buses of today are, from their times between stops: seconds lost at each stop, and
/// seconds per km of road around some places, by time of day.
fn pace(u: &Usual, lines: &Lines) -> Pace {
    let points = u.ground.points;
    let spots: Vec<Spot> = lines.stops.iter().map(|s| spot(s.0, s.1)).collect();
    let grid = city_trips::Grid::new(points.to_vec(), 300);
    let mut near = Vec::new();
    let mut search = Search::new(u.net);
    let mut known = std::collections::HashMap::new();
    // Metres along the road, middle, seconds by time of day.
    let mut legs: Vec<(f64, Spot, Vec<f64>)> = Vec::new();
    for p in lines.patterns.iter().filter(|p| p.line.is_empty()) {
        for (k, w) in p.stops.windows(2).enumerate() {
            let (a, b) = (spots[w[0]], spots[w[1]]);
            let long = *known.entry((w[0], w[1])).or_insert_with(|| {
                let mut at = |s: Spot| {
                    grid.near(s, 300, &mut near);
                    near.iter().min_by_key(|n| (n.1, n.0)).map(|n| n.0)
                };
                let (from, to) = (at(a)?, at(b)?);
                let free = |l: usize, _| u.net.links()[l].free_flow();
                let way = search.fastest(u.net, &u.ground.guides[0], from, to, free)?.1;
                let long = way.iter().map(|&l| u.net.links()[l].length_mm / 1000).sum::<u64>() as u32;
                (long >= 100 && long <= metres(a, b) * DETOUR + 200).then_some(long)
            });
            if let Some(long) = long {
                let seconds = p.seconds.iter().map(|s| f64::from(s[k])).collect();
                legs.push((f64::from(long), ((a.0 + b.0) / 2, (a.1 + b.1) / 2), seconds));
            }
        }
    }
    let times = u.ground.modes.periods.len();
    // A straight line through legs of all lengths: what does not grow with the length is the halt.
    let halt: Vec<f64> = (0..times)
        .map(|t| {
            let mut slopes = Vec::new();
            let mut by_length: BTreeMap<u32, Vec<f64>> = BTreeMap::new();
            for l in legs.iter().filter(|l| l.0 < 1_000.0) {
                by_length.entry(l.0 as u32 / 100).or_default().push(l.2[t]);
            }
            let middles: Vec<(f64, f64)> = by_length
                .iter_mut()
                .filter(|b| b.1.len() >= 30)
                .map(|(k, v)| (f64::from(*k) * 100.0 + 50.0, median(v)))
                .collect();
            for (i, a) in middles.iter().enumerate() {
                slopes.extend(middles[i + 1..].iter().map(|b| (b.1 - a.1) / (b.0 - a.0)));
            }
            let slope = median(&mut slopes);
            let mut rest: Vec<f64> = middles.iter().map(|m| m.1 - m.0 * slope).collect();
            median(&mut rest).max(0.0).round()
        })
        .collect();
    let mut squares: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
    for (i, l) in legs.iter().enumerate() {
        squares.entry((l.1 .0.div_euclid(PACE_M), l.1 .1.div_euclid(PACE_M))).or_default().push(i);
    }
    let per_km = |own: &[usize]| {
        let one = |t: usize| {
            let mut all: Vec<f64> = own.iter().map(|&i| (legs[i].2[t] - halt[t]).max(0.0) / legs[i].0 * 1000.0).collect();
            // 5 to 60 km/h between stops.
            median(&mut all).clamp(60.0, 720.0).round() as u32
        };
        (0..times).map(one).collect::<Vec<u32>>()
    };
    let mut out: Vec<(Spot, Vec<u32>)> = squares
        .iter()
        .filter(|s| s.1.len() >= FEWEST_LEGS)
        .map(|(k, own)| ((k.0 * PACE_M + PACE_M / 2, k.1 * PACE_M + PACE_M / 2), per_km(own)))
        .collect();
    if out.is_empty() {
        out.push(((0, 0), per_km(&(0..legs.len()).collect::<Vec<_>>())));
    }
    (halt.iter().map(|h| *h as u32).collect(), out)
}

/// The best way with the metro or buses, and the best with buses only, as positions in `Chances::legs`.
const TRANSIT: usize = 2;
const BUS_ONLY: usize = 3;

pub fn write(u: &Usual, city: &City, path: &str) -> Result<(), String> {
    let lines = &u.ground.modes.transit;
    // Some tours are enough; each stands for more people then.
    let every = (u.choices.len() / TOURS).max(1);
    let mut tours = Vec::new();
    let mut j = 0;
    for (i, t) in u.choices.iter().enumerate() {
        if i % every == every / 2 {
            tours.push((t, j));
        }
        j += t.legs.len();
    }
    let legs: Vec<usize> = tours.iter().flat_map(|(t, j)| *j..j + t.legs.len()).collect();
    let points: Vec<usize> = legs.iter().flat_map(|&j| [u.journeys[j].from, u.journeys[j].to]).collect();
    let ends: Vec<Spot> = points.iter().map(|&p| u.ground.points[p]).collect();
    let (zones, place) = zones(&ends);
    let stands: Vec<usize> = zones.iter().flatten().map(|&e| points[e]).collect();
    // The same journeys between the places that stand for their ends, by people of ordinary taste. The
    // quick guess compares a new bus with these, so both have to be worked out from the same places.
    let moved: Vec<Journey> = legs
        .iter()
        .enumerate()
        .map(|(k, &j)| {
            let [from, to] = [place[2 * k], place[2 * k + 1]].map(|p| stands[p as usize]);
            Journey { from, to, ..u.journeys[j].clone() }
        })
        .collect();
    let plain: Vec<_> =
        u.things.iter().map(|b| Belongings { value_of_time: u.prices.value_of_time, walk_bother: 100, ..*b }).collect();
    let costs = look(city, &moved, u.who, &plain, false, &|_| true);
    #[derive(Default)]
    struct Sum {
        n: f64,
        loose: f64,
        /// Bound and bound × loose; the rest times loose: metro, only buses, pays, levels.
        parts: [f64; 7],
        /// Those who could go by the metro or buses, and their felt minutes.
        could: f64,
        felt: f64,
    }
    let mut sums: BTreeMap<(u32, u32, u32), Sum> = BTreeMap::new();
    let taste = &u.prices.taste;
    let mut j = 0;
    for (tour, _) in &tours {
        let w = &u.weights[tour.group];
        let mut tour = (*tour).clone();
        for (k, leg) in tour.legs.iter_mut().enumerate() {
            let c = costs[j + k].as_ref().expect("all were looked at");
            for way in LOOSE {
                leg.options[way as usize] = c.options[way as usize];
            }
        }
        let c = chances(&tour, w, taste);
        let bound: f64 = c.bound.iter().sum();
        for (k, (leg, sum)) in c.legs.iter().zip(&c.sums).enumerate() {
            let x = &moved[j];
            let (a, b) = (place[2 * j], place[2 * j + 1]);
            j += 1;
            // Who is left with a walk of many hours has no way at all (A71). In the quick guess a new bus
            // would look like a rescue.
            let far = metres(u.ground.points[x.from], u.ground.points[x.to]) > LONGEST_WALK_M;
            let hopeless = far && tour.legs[k].options[Way::Walk as usize].minutes.is_finite();
            if x.from == x.to || *sum <= 0.0 || hopeless {
                continue;
            }
            let s = sums.entry((city.period(x.at) as u32, a, b)).or_default();
            // Felt minutes at which a new way is worth as much as all others together.
            let level = |kind: f64| (kind / sum).ln() / taste.scale;
            let pays = u.who[x.person].role == Role::Neither;
            s.n += 1.0;
            s.loose += c.loose;
            // The fastest way may be one with the metro or not.
            let option = tour.legs[k].options[Way::Transit as usize];
            let (metro, bus) = if option.metro { (leg[TRANSIT], leg[BUS_ONLY]) } else { (0.0, leg[TRANSIT] + leg[BUS_ONLY]) };
            let felt = option.minutes;
            if felt.is_finite() {
                s.could += c.loose;
                s.felt += c.loose * f64::from(felt);
            }
            let of_loose = [metro, bus, f64::from(u8::from(pays)), level(w[3]), level(w[2] * w[3])];
            s.parts[0] += bound;
            s.parts[1] += bound * c.loose;
            s.parts[2..].iter_mut().zip(of_loose).for_each(|(p, v)| *p += v * c.loose);
        }
    }
    let stands_for = (u.sample as usize * every) as f64;
    let cells: Vec<Cell> = sums
        .into_iter()
        .map(|((period, from, to), s)| {
            let of_loose = |k: usize| s.parts[k] / s.loose.max(1e-9);
            Cell {
                from,
                to,
                period,
                journeys: s.n * stands_for,
                bound: s.parts[0] / s.n,
                swing: s.parts[1] / s.n,
                metro: of_loose(2),
                bus: of_loose(3),
                pays: of_loose(4),
                felt: if s.could > 0.0 { s.felt / s.could } else { city_lite::NO_WAY },
                level_bus: of_loose(5),
                level_metro: of_loose(6),
            }
        })
        .collect();
    let mut names: Vec<&str> = lines.patterns.iter().filter(|p| p.line.is_empty()).map(|p| p.route.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    let mut metro: Vec<&str> = lines.patterns.iter().map(|p| p.line.as_str()).filter(|l| !l.is_empty()).collect();
    metro.sort_unstable();
    metro.dedup();
    let patterns = lines.patterns.iter().map(|p| Pattern {
        platform: metro.binary_search(&p.line.as_str()).ok(),
        stops: p.stops.clone(),
        seconds: p.seconds.clone(),
        headway: p.headway.clone(),
    });
    let route = |p: &crate::day::Line| p.line.is_empty().then(|| names.binary_search(&p.route.as_str()).expect("listed") as u32);
    let (nodes, streets) = streets(u.file, u.net, u.ground.points, spot(121.517, 25.047));
    let (halt_s, pace) = pace(u, lines);
    let parts = Parts {
        each: u.sample as u32,
        periods: u.ground.modes.periods.clone(),
        stops: lines.stops.iter().map(|s| spot(s.0, s.1)).collect(),
        stations: lines.metro_stations.len(),
        patterns: patterns.collect(),
        transfers: lines.transfers.clone(),
        routes: lines.patterns.iter().map(route).collect(),
        nodes,
        roads: streets,
        halt_s,
        pace,
        zones: zones.iter().map(|z| z.iter().map(|&e| ends[e]).collect()).collect(),
        cells,
        scale: taste.scale,
    };
    let metro_lines: Vec<Value> = metro
        .iter()
        .map(|l| {
            let own = lines.patterns.iter().filter(|p| p.line == **l).max_by_key(|p| p.stops.len());
            json!({"line": l, "stations": own.map(|p| &p.stops)})
        })
        .collect();
    let about = json!({
        "routes": names, "stations": lines.metro_stations, "at": &lines.stops[..lines.metro_stations.len()], "lines": metro_lines,
        "seed": u.seed, "each_stands_for": u.sample, "zones": parts.zones.len(), "cells": parts.cells.len(),
        "nodes": parts.nodes.len(), "roads": parts.roads.len(), "halt_s": parts.halt_s,
    });
    let bytes = pack(&parts);
    Town::unpack(&bytes)?;
    std::fs::write(path, bytes).map_err(|e| format!("{path}: {e}"))?;
    std::fs::write(format!("{path}.json"), about.to_string()).map_err(|e| format!("{path}.json: {e}"))
}

/// Chance of driving or being driven, of going on foot or by bike, and of the metro and buses, on one leg.
fn kinds(c: &Chances, leg: usize) -> [f64; 3] {
    let l = &c.legs[leg];
    [c.bound.iter().sum(), c.loose * (l[0] + l[1]), c.loose * (l[2] + l[3] + l[4])]
}

/// How many the full model expects on a new bus, before anybody meets the traffic of those who changed.
///
/// Counted are chances, not draws, so there is no luck in it. A journey takes the new bus when its best
/// way with the metro and buses got better, because nothing else changed.
pub fn expect(u: &Usual, s: &Scenario) -> Result<Value, String> {
    let Event::NewBus { stops, .. } = &s.event else { return Err(format!("{}: not a new bus", s.id)) };
    let all = with_new_bus(&u.ground.modes.transit, &s.event)?;
    let ground = Ground { more_stops: stops, ..u.ground };
    let city = with_lines(&ground, &all, u.rules, u.prices)?;
    let new = look(&city, u.journeys, u.who, u.things, false, &|_| true);
    let mut riders = 0.0;
    let mut by_period = vec![0.0; u.ground.modes.periods.len()];
    let mut moved = [0.0; 3];
    let mut j = 0;
    for tour in u.choices {
        let mine = j..j + tour.legs.len();
        j = mine.end;
        let w = &u.weights[tour.group];
        // What each leg takes now, None when the new bus is of no use.
        let changed: Vec<Option<Costs>> = mine
            .clone()
            .map(|j| {
                let mut c = u.cost[j].clone();
                let new = new[j].as_ref().expect("all were looked at");
                renew_with_better_buses(&mut c, new, w, &u.prices.taste).then_some(c)
            })
            .collect();
        if changed.iter().all(Option::is_none) {
            continue;
        }
        const WAYS: [(Way, usize); 3] = [(Way::Transit, 2), (Way::BusOnly, 3), (Way::BikeAndMetro, 4)];
        let mut then = tour.clone();
        for (leg, c) in then.legs.iter_mut().zip(&changed) {
            for (way, _) in WAYS.iter().filter(|_| c.is_some()) {
                leg.options[*way as usize] = c.as_ref().expect("just asked").options[*way as usize];
            }
        }
        let (a, b) = (chances(tour, w, &u.prices.taste), chances(&then, w, &u.prices.taste));
        for (k, j) in mine.enumerate() {
            for (m, (x, y)) in moved.iter_mut().zip(kinds(&a, k).iter().zip(kinds(&b, k))) {
                *m += y - x;
            }
            for (way, at) in WAYS {
                // A way of before may only have changed its place on the list.
                let old = &u.cost[j];
                let known = |c: &Costs| {
                    let mine = (c.options[way as usize], c.seconds[way as usize]);
                    WAYS.iter().any(|(o, _)| mine == (old.options[*o as usize], old.seconds[*o as usize]))
                };
                let differs = changed[k].as_ref().is_some_and(|c| !known(c));
                if differs && then.legs[k].options[way as usize].minutes.is_finite() {
                    let on = b.loose * b.legs[k][at];
                    riders += on;
                    by_period[city.period(u.journeys[j].at)] += on;
                }
            }
        }
    }
    let real = |v: f64| (v * u.sample as f64).round();
    Ok(json!({
        "id": s.id, "riders": real(riders), "by_period": by_period.into_iter().map(real).collect::<Vec<_>>(),
        "fewer_by_vehicle": real(-moved[0]), "fewer_on_foot_or_bike": real(-moved[1]), "more_by_metro_or_bus": real(moved[2]),
    }))
}

fn back_to_degrees(s: Spot) -> (f64, f64) {
    let six = |v: f64| (v * 1e6).round() / 1e6;
    (six(121.5 + f64::from(s.0) / 100_900.0), six(25.0 + f64::from(s.1) / 110_900.0))
}

/// A line between two places people really go between in the model, along the road, with a stop every
/// 450 m. For comparing the two models, not a proposal.
fn made_up(town: &Town, random: &mut Random) -> Option<Vec<Spot>> {
    let places: Vec<Spot> = town.zones.iter().flatten().copied().collect();
    let all: f64 = town.cells.iter().map(|c| c.journeys).sum();
    let mut draw = random.part() * all;
    let c = town.cells.iter().find(|c| (draw -= c.journeys, draw < 0.0).1)?;
    let (a, b) = (places[c.from as usize], places[c.to as usize]);
    if !(3_000..=12_000).contains(&metres(a, b)) {
        return None;
    }
    let way = city_lite::plan(town, &[a, b]).ok()?;
    let mut stops = vec![a];
    let mut since = 0;
    let road: Vec<Spot> = way.out[0].road.iter().map(|&n| town.nodes[n as usize]).collect();
    for w in road.windows(2) {
        since += metres(w[0], w[1]);
        if since >= 450 && metres(w[1], b) > 300 {
            stops.push(w[1]);
            since = 0;
        }
    }
    stops.push(b);
    stops.dedup();
    (stops.len() <= 40).then_some(stops)
}

pub fn run(args: &[String]) -> Result<(), String> {
    const USAGE: &str = "usage: city-cli lite TOWN SCENARIO.json... | city-cli lite TOWN --made-up N DIR";
    let [path, rest @ ..] = args else { return Err(USAGE.into()) };
    let town = Town::unpack(&std::fs::read(path).map_err(|e| format!("{path}: {e}"))?)?;
    if let [flag, n, dir] = rest {
        if flag == "--made-up" {
            let n: usize = n.parse().map_err(|_| USAGE)?;
            let mut random = Random(19);
            for k in 1..=n {
                let stops = std::iter::repeat_with(|| made_up(&town, &mut random)).take(10_000).flatten().next();
                let stops = stops.ok_or("no journeys of the right length")?;
                let headway_min = [5, 10, 15, 20][k % 4];
                let v = describe(&town, &stops, headway_min * 60, true)?;
                let id = format!("made_up_{k:02}");
                let s = json!({
                    "id": id, "name": format!("測試路線 {k}"), "group": "新增", "trust": "玩具情境", "base": "weekday_v1",
                    "event": {"type": "new_bus", "stops": stops.iter().map(|s| back_to_degrees(*s)).collect::<Vec<_>>(),
                              "headway_min": headway_min, "out": v["seconds"][0], "back": v["seconds"][1]},
                    "responses": ["adapted"], "notes": ["隨機產生，只用來比較兩種模型。"],
                });
                let file = format!("{dir}/{id}.json");
                std::fs::write(&file, s.to_string()).map_err(|e| format!("{file}: {e}"))?;
            }
            return Ok(());
        }
    }
    for file in rest {
        println!("{}", quick(&town, file)?);
    }
    Ok(())
}

/// The quick guess for the line in a scenario file, without the parts only the page needs.
pub fn quick(town: &Town, file: &str) -> Result<Value, String> {
    let s = crate::scenario::read(file)?;
    let Event::NewBus { stops, headway_min, .. } = &s.event else { return Err(format!("{file}: not a new bus")) };
    let stops: Vec<Spot> = stops.iter().map(|s| spot(s.0, s.1)).collect();
    let mut v = describe(town, &stops, headway_min * 60, false)?;
    (v["id"], v["stops"], v["headway_min"]) = (json!(s.id), json!(stops.len()), json!(headway_min));
    for k in ["seconds", "road"] {
        v.as_object_mut().expect("made above").remove(k);
    }
    Ok(v)
}
