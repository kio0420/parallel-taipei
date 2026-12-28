//! `city-cli day`: everybody chooses how to travel, and bikes are borrowed. First round only:
//! people expect ordinary traffic, not the jams they make (T14). `city-cli drive` puts the cars and
//! motorcycles on the roads.

use std::io::Write;

use city_core::{Closure, Guide, Mode, Ms, Network, Profile, Search};
use city_people::{populate, Citizen, Guesses, Kind, Role};
use city_trips::{
    borrow, choose, equip, learn, metres, shared, tune, Belongings, BikeRide, Drive, Grid, Learning, Leg, Option_, Owned, Past,
    Pattern, Place, Plans, Random, Reach, Round, Rules, Spot, Stage, Station, Taste, Tour, Transit, Way, NONE, WAYS,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::drive::{in_taipei, spread_out, Driver};
use crate::{lite, people, roads, scenario};

#[derive(Deserialize)]
struct Survey {
    /// Share of trips to work and school by minutes: under 10, 10 to 20, … 60 and more.
    #[serde(default)]
    commute_minutes: Vec<f64>,
    metro: f64,
    bus: f64,
    walk: f64,
    bike: f64,
    motorcycle: f64,
    car: f64,
}

#[derive(Clone, Deserialize)]
pub struct Line {
    pub line: String,
    /// Name of the bus route.
    #[serde(default)]
    pub route: String,
    pub stops: Vec<usize>,
    pub seconds: Vec<Vec<u32>>,
    pub headway: Vec<u32>,
}

#[derive(Deserialize)]
pub struct Lines {
    pub stops: Vec<(f64, f64)>,
    pub metro_stations: Vec<String>,
    pub patterns: Vec<Line>,
    pub transfers: Vec<(usize, usize, u32)>,
}

#[derive(Deserialize)]
struct Ridden {
    rides: u64,
    by_hour: Vec<u64>,
    by_half_km: Vec<u64>,
    median_straight_m_per_s: f64,
}

#[derive(Deserialize)]
struct Rides {
    calibrate: Ridden,
    validate: Ridden,
}

#[derive(Deserialize)]
pub struct Modes {
    pub periods: Vec<(u32, u32)>,
    pub zones: Vec<String>,
    cars: Vec<u64>,
    motorcycles: Vec<u64>,
    /// Name, longitude, latitude, docks, bikes, city.
    bikes: Vec<(String, f64, f64, u32, u32, String)>,
    rides: Rides,
    surveys: std::collections::BTreeMap<String, Survey>,
    pub transit: Lines,
}

/// Values without data behind them; A49, A51 and A52 in docs/ASSUMPTIONS.md.
#[derive(Clone, Copy)]
pub struct Prices {
    pub value_of_time: u32,
    /// NT$ per km and per leg, felt minutes for getting to the vehicle and parking.
    car: (f64, f64, f64),
    motorcycle: (f64, f64, f64),
    /// Expected time compared with an empty road, percent, in the rush hours and otherwise.
    car_delay: (u32, u32),
    motorcycle_delay: (u32, u32),
    /// How a minute on a bike feels, percent of one in a vehicle.
    pub cycling: u32,
    /// Felt minutes for every ride on a bike besides, such as getting wet.
    pub wet: u32,
    pub taste: Taste,
}

impl Default for Prices {
    fn default() -> Self {
        Prices {
            value_of_time: 200,
            car: (3.5, 40.0, 8.0),
            motorcycle: (1.0, 10.0, 3.0),
            car_delay: (150, 125),
            motorcycle_delay: (125, 110),
            cycling: 100,
            wet: 0,
            taste: Taste::default(),
        }
    }
}

/// Journeys that begin this close together share one search through the metro and buses.
const CELL_M: i32 = 400;
const BIKE_WALK_M: u32 = 500;
const BIKE_TO_METRO_M: (u32, u32) = (500, 3_000);
pub const LONGEST_WALK_M: u32 = 4_000;
const LONGEST_BIKE_M: u32 = 8_000;
/// Taking and returning a bike.
const BIKE_HANDLING_S: u32 = 60;

pub fn spot(lon: f64, lat: f64) -> Spot {
    (((lon - 121.5) * 100_900.0) as i32, ((lat - 25.0) * 110_900.0) as i32)
}

/// Metro fare in NT$ by distance along the line.
fn fare(m: u32) -> u32 {
    match m {
        0 => 0,
        1..=5_000 => 20,
        5_001..=23_000 => 20 + 5 * (m - 5_000).div_ceil(3_000),
        23_001..=31_000 => 50 + 5 * (m - 23_000).div_ceil(4_000),
        _ => 65,
    }
}

/// A journey between two activities.
#[derive(Clone)]
pub struct Journey {
    pub person: usize,
    pub from: usize,
    pub to: usize,
    /// Minute it should end, when it starts at home, or start.
    pub at: u32,
    pub to_be_there: bool,
}

#[derive(Clone)]
pub struct Costs {
    pub options: [Option_; WAYS],
    /// Seconds each way takes door to door.
    pub seconds: [u32; WAYS],
    /// Of these, standing at stops, and how many vehicles, for the metro and buses, only buses, and a bike with the metro.
    pub waits: [(u16, u8); 3],
    pub metro: [Option<(u16, u16)>; 2],
    /// Bike stations and seconds of riding, for a bike all the way and one with the metro.
    pub bike: [Option<(usize, usize, u32)>; 2],
    /// Seconds before the bike ride with the metro begins.
    pub bike_after: u32,
    /// By car and by motorcycle: what it costs besides the road, and the expected time on it in ms.
    pub drives: [Option<(Drive, Ms)>; 2],
}

/// What stays the same whatever happens to the metro and buses.
#[derive(Clone, Copy)]
pub struct Ground<'a> {
    pub points: &'a [Spot],
    pub walk: &'a Network,
    /// For cars, motorcycles and people on foot.
    pub guides: &'a [Guide; 3],
    pub modes: &'a Modes,
    /// Stops that are not there yet, numbered after the others.
    pub more_stops: &'a [(f64, f64)],
}

pub struct City<'a> {
    points: &'a [Spot],
    walk: &'a Network,
    guides: &'a [Guide; 3],
    pub transit: Transit,
    periods: Vec<(u32, u32)>,
    bikes: &'a [(String, f64, f64, u32, u32, String)],
    bike_spots: Vec<Spot>,
    bike_grid: Grid,
    /// Bike station next to each metro station, with metres.
    bike_at_metro: Vec<Option<(usize, u32)>>,
    /// Straight-line speed of a ride, m/s.
    bike_speed: f64,
    prices: Prices,
    /// By time of day and metro station: what it takes from there to every stop.
    from_station: Vec<Vec<Vec<Reach>>>,
}

struct Tools<'a> {
    walk: Search,
    space: city_trips::Workspace,
    near: Vec<(usize, u32)>,
    city: &'a City<'a>,
}

impl City<'_> {
    pub fn period(&self, minute: u32) -> usize {
        self.periods.iter().position(|p| (p.0..p.1).contains(&minute)).unwrap_or(if minute < 720 {
            0
        } else {
            self.periods.len() - 1
        })
    }

    fn nearest_bike(&self, at: Spot, near: &mut Vec<(usize, u32)>) -> Option<(usize, u32)> {
        self.bike_grid.near(at, BIKE_WALK_M, near);
        near.iter().copied().min_by_key(|n| (n.1, n.0))
    }

    fn on_foot(&self, m: u32) -> u32 {
        m * self.transit.rules.walk_s_per_km / 1000
    }

    fn cycled(&self, r: Reach, seconds: u32) -> Reach {
        let mut r = r.later(seconds);
        r.cost += seconds * self.prices.cycling.saturating_sub(100) / 100 + self.prices.wet * 60;
        r
    }

    fn riding(&self, straight: u32) -> u32 {
        (f64::from(straight) / self.bike_speed) as u32 + BIKE_HANDLING_S
    }
}

/// Felt minutes of a trip by metro and bus. The bother of the first ride is part of the constants.
fn felt(r: &Reach, b: &Belongings, pays: bool, rules: &Rules) -> Option_ {
    if !r.possible() || (r.buses == 0 && r.metro.is_none()) {
        return NONE;
    }
    let walking = f64::from(r.walk) * f64::from(rules.walk) / 100.0 * (f64::from(b.walk_bother) / 100.0 - 1.0);
    let money = if pays { f64::from(u32::from(r.buses) * 15 + fare(r.metro_m)) } else { 0.0 };
    let minutes = (f64::from(r.cost - rules.change_s) + walking) / 60.0 + money * 60.0 / f64::from(b.value_of_time);
    Option_ { minutes: minutes as f32, metro: r.metro.is_some(), bus: r.buses > 0 }
}

/// Milliseconds and metres by car, or by motorcycle, from one neighbourhood to where each journey goes.
type Tree = Vec<Option<(u32, u32)>>;

/// What every journey from one neighbourhood at one time of day takes, by every way possible.
fn costs(
    group: &[usize],
    trees: &[&[Option<(u32, u32)>]; 2],
    journeys: &[Journey],
    who: &[Citizen],
    things: &[Belongings],
    period: usize,
    t: &mut Tools,
) -> Vec<Costs> {
    let city = t.city;
    let rules = &city.transit.rules;
    let n = group.len() as i64;
    let sum = group.iter().fold((0i64, 0i64), |s, &j| {
        let p = city.points[journeys[j].from];
        (s.0 + i64::from(p.0), s.1 + i64::from(p.1))
    });
    let middle = ((sum.0 / n) as i32, (sum.1 / n) as i32);
    let mut starts = Vec::new();
    city.transit.walk_to_stops(middle, &mut starts);
    let on_foot: Vec<_> = starts.iter().map(|&(s, walk)| (s, Reach::start(walk, rules))).collect();
    // Stops near the destinations, and all metro stations, from where one could go on by bike.
    let mut wanted: Vec<usize> = (0..city.transit.stations).collect();
    for &j in group {
        city.transit.walk_to_stops(city.points[journeys[j].to], &mut starts);
        wanted.extend(starts.iter().map(|s| s.0));
    }
    let all = city.transit.spread(&on_foot, period, true, Some(&wanted), &mut t.space).to_vec();
    let bus = city.transit.spread(&on_foot, period, false, Some(&wanted[city.transit.stations..]), &mut t.space).to_vec();
    // By bike to a metro station.
    let mut by_bike = Vec::new();
    let mut taken = std::collections::HashMap::new();
    let here = city.nearest_bike(middle, &mut t.near);
    if let Some((bike, walk)) = here {
        for s in 0..city.transit.stations {
            let d = metres(middle, city.transit.spots[s]);
            if let (true, Some((there, m))) = ((BIKE_TO_METRO_M.0..=BIKE_TO_METRO_M.1).contains(&d), city.bike_at_metro[s]) {
                let ride = city.riding(metres(city.bike_spots[bike], city.bike_spots[there]));
                by_bike.push((s, city.cycled(Reach::start(city.on_foot(walk + m), rules), ride)));
                taken.insert(s, (bike, there, ride));
            }
        }
    }
    let rush = period == 1 || period == 3;
    let delay = |d: (u32, u32)| if rush { d.0 } else { d.1 };

    group
        .iter()
        .enumerate()
        .map(|(number, &j)| {
            let journey = &journeys[j];
            let (person, b) = (&who[journey.person], &things[journey.person]);
            let (a, z) = (city.points[journey.from], city.points[journey.to]);
            let straight = metres(a, z);
            let felt_per_dollar = 60.0 / f64::from(b.value_of_time);
            let felt_walk = f64::from(rules.walk) / 100.0 * f64::from(b.walk_bother) / 100.0 / 60.0;
            let mut c = Costs {
                options: [NONE; WAYS],
                seconds: [0; WAYS],
                waits: [(0, 0); 3],
                metro: [None; 2],
                bike: [None; 2],
                bike_after: 0,
                drives: [None; 2],
            };
            let mut set = |way: Way, seconds: u32, option: Option_| {
                c.options[way as usize] = option;
                c.seconds[way as usize] = seconds;
            };
            let plain = |minutes: f64| Option_ { minutes: minutes as f32, metro: false, bus: false };

            // Metres on foot along the streets; far away an estimate is enough to rule walking out.
            let along = if straight <= LONGEST_BIKE_M {
                t.walk.fastest(city.walk, &city.guides[2], journey.from, journey.to, |l, _| city.walk.links()[l].free_flow())
            } else {
                None
            };
            let on_foot = along.as_ref().map_or(city.on_foot(straight) * 2, |a| (a.0 / 1000) as u32);
            if along.is_some() && straight <= LONGEST_WALK_M {
                set(Way::Walk, on_foot, plain(f64::from(on_foot) * felt_walk));
            }
            let old_enough = person.age.is_none_or(|a| a >= 2);
            let bike_there = city.nearest_bike(z, &mut t.near);
            if let (true, true, Some((s, d))) = (old_enough, along.is_some(), bike_there) {
                if let Some((s0, d0)) = city.nearest_bike(a, &mut t.near).filter(|x| x.0 != s) {
                    // As much longer than the usual detour as the way on foot is, for example around a river.
                    let straight = metres(city.bike_spots[s0], city.bike_spots[s]).max(on_foot * 1000 / rules.walk_s_per_km);
                    let (walk, ride) = (city.on_foot(d0 + d), city.riding(straight));
                    set(
                        Way::Bike,
                        walk + ride,
                        plain(
                            f64::from(ride) / 60.0 * f64::from(city.prices.cycling) / 100.0
                                + f64::from(walk) * felt_walk
                                + 5.0 * felt_per_dollar
                                + f64::from(city.prices.wet),
                        ),
                    );
                    c.bike[0] = Some((s0, s, ride));
                }
            }

            // The metro and buses.
            let pays = person.role == Role::Neither;
            city.transit.walk_to_stops(z, &mut starts);
            let last = |from: &[Reach]| {
                let ways = starts.iter().filter(|s| from[s.0].possible()).map(|&(s, walk)| from[s].walked(walk, rules));
                ways.min_by_key(|r| r.cost)
            };
            let best = last(&all);
            let by_bus = last(&bus).filter(|r| Some(r.cost) != best.map(|b| b.cost));
            for (way, r) in [(Way::Transit, best), (Way::BusOnly, by_bus)] {
                if let Some(r) = r {
                    c.options[way as usize] = felt(&r, b, pays, rules);
                    c.seconds[way as usize] = r.time;
                    c.waits[way as usize - Way::Transit as usize] = (r.wait as u16, r.rides);
                }
            }
            c.metro[0] = best.and_then(|r| r.metro);
            if old_enough {
                let onward = by_bike.iter().filter_map(|(s, to_metro)| {
                    let r = last(&city.from_station[period][*s]).filter(|r| r.metro.is_some())?;
                    Some((to_metro.then(&r), None))
                });
                let first = onward.min_by_key(|w: &(Reach, Option<(usize, usize, u32, u32)>)| w.0.cost);
                let then = bike_there.and_then(|(bike, walk)| {
                    let ways = (0..city.transit.stations).filter_map(|s| {
                        let d = metres(z, city.transit.spots[s]);
                        let (there, m) = city.bike_at_metro[s]?;
                        if !(BIKE_TO_METRO_M.0..=BIKE_TO_METRO_M.1).contains(&d) || all[s].metro.is_none() || !all[s].possible() {
                            return None;
                        }
                        let ride = city.riding(metres(city.bike_spots[bike], city.bike_spots[there]));
                        let r = city.cycled(all[s].walked(city.on_foot(walk + m), rules), ride);
                        Some((r, Some((there, bike, ride, all[s].time + city.on_foot(m)))))
                    });
                    ways.min_by_key(|w| w.0.cost)
                });
                if let Some((r, end)) = first.into_iter().chain(then).min_by_key(|w| w.0.cost) {
                    c.options[Way::BikeAndMetro as usize] = felt(&r, b, pays, rules);
                    c.seconds[Way::BikeAndMetro as usize] = r.time;
                    c.waits[2] = (r.wait as u16, r.rides);
                    c.metro[1] = r.metro;
                    if let Some((s0, s1, ride, after)) = end {
                        c.bike[1] = Some((s0, s1, ride));
                        c.bike_after = after;
                    } else {
                        c.bike[1] = r.metro.and_then(|m| taken.get(&(m.0 as usize)).copied());
                        c.bike_after = here.map_or(0, |h| city.on_foot(h.1));
                    }
                }
            }

            // Vehicles.
            let p = &city.prices;
            for (guide, own, along, late, (per_km, per_leg, extra), ways) in [
                (0, b.car, b.car_at_home, delay(p.car_delay), p.car, (Way::Car, Way::CarPassenger)),
                (
                    1,
                    b.motorcycle,
                    b.motorcycle_at_home,
                    delay(p.motorcycle_delay),
                    p.motorcycle,
                    (Way::Motorcycle, Way::MotorcyclePassenger),
                ),
            ] {
                if !own && !along {
                    continue;
                }
                let Some((ms, metres)) = trees[guide][number].filter(|_| journey.from != journey.to) else { continue };
                let km = f64::from(metres) / 1000.0;
                let seconds = (u64::from(ms) * u64::from(late) / 100_000) as u32;
                let besides = extra + (km * per_km + per_leg) * felt_per_dollar;
                let minutes = f64::from(seconds) / 60.0 + besides;
                let way = if own { ways.0 } else { ways.1 };
                c.options[way as usize] = plain(minutes);
                let park = (extra * 60.0) as u32;
                c.seconds[way as usize] = seconds + park;
                c.drives[guide] = Some((Drive { way, extra: besides, park: Ms::from(park) * 1000 }, Ms::from(seconds) * 1000));
            }
            if c.options.iter().all(|o| !o.minutes.is_finite()) {
                // Nothing else goes there: on foot after all, however far.
                c.options[0] = plain(f64::from(on_foot) * felt_walk);
                c.seconds[0] = on_foot;
            }
            c
        })
        .collect()
}

/// The city with these lines of the metro and buses.
pub fn with_lines<'a>(ground: &Ground<'a>, lines: &[Line], rules: Rules, prices: Prices) -> Result<City<'a>, String> {
    let modes = ground.modes;
    let stations = modes.transit.metro_stations.len();
    let mut names: Vec<&str> = lines.iter().map(|p| p.line.as_str()).filter(|l| !l.is_empty()).collect();
    names.sort_unstable();
    names.dedup();
    let patterns = lines.iter().map(|p| Pattern {
        platform: names.binary_search(&p.line.as_str()).ok(),
        stops: p.stops.clone(),
        seconds: p.seconds.clone(),
        headway: p.headway.clone(),
    });
    let spots: Vec<Spot> = modes.transit.stops.iter().chain(ground.more_stops).map(|s| spot(s.0, s.1)).collect();
    let transit = Transit::new(spots, stations, patterns.collect(), &modes.transit.transfers, rules)?;
    let bike_spots: Vec<Spot> = modes.bikes.iter().map(|b| spot(b.1, b.2)).collect();
    let bike_grid = Grid::new(bike_spots.clone(), 300);
    let mut near = Vec::new();
    let bike_at_metro = (0..stations)
        .map(|s| {
            bike_grid.near(transit.spots[s], 300, &mut near);
            near.iter().copied().min_by_key(|n| (n.1, n.0))
        })
        .collect();
    let from_station = shared(
        modes.periods.len() * stations,
        || transit.workspace(),
        |i, space| {
            let start = [(i % stations, Reach::start(0, &transit.rules))];
            transit.spread(&start, i / stations, true, None, space).to_vec()
        },
    );
    let from_station: Vec<Vec<Vec<Reach>>> = from_station.chunks(stations).map(<[_]>::to_vec).collect();
    Ok(City {
        points: ground.points,
        walk: ground.walk,
        guides: ground.guides,
        transit,
        periods: modes.periods.clone(),
        bikes: &modes.bikes,
        bike_spots,
        bike_grid,
        bike_at_metro,
        bike_speed: modes.rides.calibrate.median_straight_m_per_s,
        prices,
        from_station,
    })
}

/// What every journey takes by every way possible. Only neighbourhoods and times of day with a journey
/// that `matters`, None for the others; driving is left out unless `roads`.
pub fn look(
    city: &City,
    journeys: &[Journey],
    who: &[Citizen],
    things: &[Belongings],
    roads: bool,
    matters: &dyn Fn(usize) -> bool,
) -> Vec<Option<Costs>> {
    let mut order: Vec<_> = journeys
        .iter()
        .enumerate()
        .map(|(j, x)| {
            let p = city.points[x.from];
            ((p.0.div_euclid(CELL_M), p.1.div_euclid(CELL_M), city.period(x.at)), j)
        })
        .collect();
    order.sort_unstable();
    // Neighbourhoods, and in each the journeys by time of day. These stay together, because they share a start.
    let places: Vec<Vec<(usize, Vec<usize>)>> = order
        .chunk_by(|a, b| (a.0 .0, a.0 .1) == (b.0 .0, b.0 .1))
        .map(|c| {
            let times = c.chunk_by(|a, b| a.0 == b.0).filter(|c| c.iter().any(|x| matters(x.1)));
            times.map(|c| (c[0].0 .2, c.iter().map(|x| x.1).collect())).collect()
        })
        .filter(|c: &Vec<_>| !c.is_empty())
        .collect();
    let tools = || Tools { walk: Search::new(city.walk), space: city.transit.workspace(), near: Vec::new(), city };
    let found = shared(places.len(), tools, |i, t| {
        // The drive is worked out from one point in the middle of the list.
        let all: Vec<usize> = places[i].iter().flat_map(|g| g.1.iter().copied()).collect();
        let from = journeys[all[all.len() / 2]].from;
        let to: Vec<usize> = all.iter().map(|&j| journeys[j].to).collect();
        let trees: [Tree; 2] =
            std::array::from_fn(|k| if roads { city.guides[k].times_to(from, &to) } else { vec![None; to.len()] });
        let mut done = 0;
        let one = |(period, group): &(usize, Vec<usize>)| {
            let part = done..done + group.len();
            done = part.end;
            costs(group, &[&trees[0][part.clone()], &trees[1][part]], journeys, who, things, *period, t)
        };
        places[i].iter().map(one).collect::<Vec<_>>()
    });
    let mut cost: Vec<Option<Costs>> = vec![None; journeys.len()];
    for ((_, group), list) in places.iter().flatten().zip(found.into_iter().flatten()) {
        for (&j, c) in group.iter().zip(list) {
            cost[j] = Some(c);
        }
    }
    cost
}

pub fn in_words(r: &Round) -> String {
    let both = |a: Way, b: Way| r.shares[a as usize] + r.shares[b as usize];
    format!(
        "{} drivers, {} stranded, {:.1} min ({:.1} when empty), car {:.1}% motorcycle {:.1}%, chose {:.0}%, gap {:.1}%, drift {:.1}, squeezed {}, last {:.1} h{}",
        r.drivers,
        r.drivers - r.arrived,
        r.minutes,
        r.empty_minutes,
        both(Way::Car, Way::CarPassenger),
        both(Way::Motorcycle, Way::MotorcyclePassenger),
        r.chose,
        r.gap,
        r.drift,
        r.squeezed,
        r.last_arrival as f64 / 3.6e6,
        if r.stable { ", stable" } else { "" }
    )
}

pub fn round_report(r: &Round) -> Value {
    let tenth = |v: f64| (v * 10.0).round() / 10.0;
    json!({
        "drivers": r.drivers, "arrived": r.arrived, "minutes": tenth(r.minutes), "minutes_when_empty": tenth(r.empty_minutes),
        "shares": r.shares.map(tenth), "chose_again_percent": tenth(r.chose), "time_to_gain_percent": tenth(r.gap), "drift_points": tenth(r.drift),
        "squeezed": r.squeezed, "circles_freed": r.circles, "last_arrival_h": tenth(r.last_arrival as f64 / 3.6e6), "stable": r.stable,
    })
}

pub fn percent(part: f64, all: f64) -> f64 {
    (part / all.max(1e-9) * 1000.0).round() / 10.0
}

/// Hours in which buses were watched: 07:00-09:30, 12:00-13:00, 17:00-19:30.
const WATCHED: [(&str, u64, u64); 3] = [("am", 420, 570), ("noon", 720, 780), ("pm", 1020, 1170)];

/// Mean milliseconds on every link by car in those hours, in the order of `roads::links`.
fn write_times(path: &str, known: &Profile, links: usize) -> Result<(), String> {
    let mean = |l, from: u64, until: u64| {
        // In the middle of each quarter of an hour.
        let all: Vec<Ms> = (from..until).step_by(15).map(|m| known.time(Mode::Car, l, m * 60_000 + 450_000)).collect();
        all.iter().sum::<Ms>() / all.len() as Ms
    };
    let all: serde_json::Map<String, Value> =
        WATCHED.iter().map(|&(name, a, b)| (name.into(), (0..links).map(|l| mean(l, a, b)).collect())).collect();
    std::fs::write(path, Value::from(all).to_string()).map_err(|e| format!("{path}: {e}"))
}

pub fn run(args: &[String]) -> Result<(), String> {
    let [zones_path, roads_path, modes_path, options @ ..] = args else {
        return Err(
            "usage: city-cli day ZONES.json ROADS.json MODES.json [--seed N] [--sample N] [--learn ROUNDS [--close ROAD@FROM-UNTIL]] [--signal SECONDS] [--capacity PERCENT] [--road-times FILE] [--trips FILE] [--metro-od FILE] [--metro-hours FILE] [--lite FILE] [--try FILE,FILE] [--scenarios FILE,FILE [--days N]] [--out DIR]"
                .into(),
        );
    };
    let (file, _, mut town) = people::read(zones_path)?;
    let mut g = Guesses { at_work_percent: file.at_work_percent, ..Guesses::default() };
    let (mut seed, mut trips_path, mut od_path, mut hours_path, mut prices) = (1, None, None, None, Prices::default());
    let mut rules = Rules::default();
    let mut learning: Option<Learning> = None;
    let mut close = None;
    let mut wear = roads::Wear::default();
    let mut times_path = None;
    let (mut lite_path, mut tried) = (None, Vec::<scenario::Scenario>::new());
    let (mut scenarios, mut days, mut out) = (Vec::new(), 24, String::from("data/cache/scenarios"));
    for pair in options.chunks(2) {
        let [name, value] = pair else { return Err(format!("{}: needs a value", pair[0])) };
        let number = || value.parse::<f64>().map_err(|_| format!("{name}: {value} is not a number"));
        match name.as_str() {
            "--seed" => seed = number()? as u64,
            "--sample" => g.sample = number()? as u64,
            "--learn" => learning = Some(Learning { most: number()? as usize, ..learning.unwrap_or_default() }),
            "--close" => close = Some(value.clone()),
            "--newest" => learning = Some(Learning { newest: number()? as u64, ..learning.unwrap_or_default() }),
            "--signal" => wear.signal_s = number()? as u64,
            "--capacity" => wear.capacity_percent = number()? as u64,
            "--road-times" => times_path = Some(value.clone()),
            "--scenarios" => scenarios = value.split(',').map(scenario::read).collect::<Result<_, _>>()?,
            "--days" => days = (number()? as usize).max(4),
            "--out" => out = value.clone(),
            "--lite" => lite_path = Some(value.clone()),
            "--try" => tried = value.split(',').map(scenario::read).collect::<Result<_, _>>()?,
            "--trips" => trips_path = Some(value.clone()),
            "--metro-od" => od_path = Some(value.clone()),
            "--metro-hours" => hours_path = Some(value.clone()),
            "--value-of-time" => prices.value_of_time = number()? as u32,
            "--scale" => prices.taste.scale = number()?,
            "--passenger" => prices.taste.passenger = number()?,
            "--wait" => rules.wait = number()? as u32,
            "--walk" => rules.walk = number()? as u32,
            "--change-s" => rules.change_s = number()? as u32,
            _ => return Err(format!("unknown option {name}")),
        }
    }
    let whole_city = !scenarios.is_empty() || !tried.is_empty() || lite_path.is_some();
    if whole_city && (learning.is_none() || close.is_some()) {
        return Err("--scenarios, --lite and --try need --learn, and no --close".into());
    }
    let clock = std::time::Instant::now();
    let step = |what: &str| eprintln!("{:>6.1} s  {what}", clock.elapsed().as_secs_f64());
    let network = roads::read(roads_path)?;
    let text = std::fs::read_to_string(modes_path).map_err(|e| format!("{modes_path}: {e}"))?;
    let modes: Modes = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if modes.zones.len() != town.zones.len() {
        return Err("the zones of the two files differ".into());
    }
    let points: Vec<Spot> = network.points.iter().map(|p| spot(p.0, p.1)).collect();
    town.spots = points.clone();
    let who = populate(&town, &g, seed)?;
    let part = |v: &[u64]| v.iter().map(|n| (n + g.sample / 2) / g.sample).collect::<Vec<u64>>();
    let owned = Owned { cars: part(&modes.cars), motorcycles: part(&modes.motorcycles) };
    let things = equip(&who, &owned, prices.value_of_time, seed);
    step("people and what they own");

    // The city.
    let drive = Network::new(network.points.len(), roads::links(&network, wear)?)?;
    let closures = close.map_or(Ok(Vec::new()), |c| roads::closing(&network, &c))?;
    let walk = Network::new(network.points.len(), roads::footways(&network)?)?;
    let middle = (0..points.len()).min_by_key(|&i| metres(points[i], spot(121.517, 25.047))).ok_or("no points")?;
    let guides = {
        let made = shared(
            3,
            || (),
            |i, ()| match i {
                0 => Guide::new(&drive, Mode::Car, middle, 24),
                1 => Guide::new(&drive, Mode::Motorcycle, middle, 24),
                _ => Guide::new(&walk, Mode::Car, middle, 24),
            },
        );
        <[Guide; 3]>::try_from(made).map_err(|_| "guides")?
    };
    let ground = Ground { points: &points, walk: &walk, guides: &guides, modes: &modes, more_stops: &[] };
    let city = with_lines(&ground, &modes.transit.patterns, rules, prices)?;
    step("roads, metro and buses");

    // Journeys, in tours from home to home.
    let mut journeys = Vec::new();
    let mut tours: Vec<(usize, std::ops::Range<usize>)> = Vec::new();
    for (i, c) in who.iter().enumerate() {
        let mut begin = journeys.len();
        for w in c.day.windows(2) {
            let to_be_there = w[0].kind == Kind::Home;
            let at = if to_be_there { w[1].from } else { w[0].until };
            journeys.push(Journey { person: i, from: w[0].point, to: w[1].point, at, to_be_there });
            if w[1].kind == Kind::Home {
                tours.push((i, begin..journeys.len()));
                begin = journeys.len();
            }
        }
    }
    let mut cost: Vec<Costs> = look(&city, &journeys, &who, &things, true, &|_| true).into_iter().flatten().collect();
    step("what every way would take");

    // The choice.
    let cities = ["臺北市", "新北市"];
    let wanted = cities.map(|c| {
        let s = &modes.surveys[c];
        [s.walk, s.bike, s.metro, s.bus, s.motorcycle, s.car]
    });
    let mut choices: Vec<Tour> = tours
        .iter()
        .map(|(i, legs)| {
            let c = &who[*i];
            let resident = c.home < modes.zones.len();
            let group = usize::from(!resident || !modes.zones[c.home].starts_with(cities[0]));
            let legs = legs.clone().map(|j| {
                let far = metres(city.points[journeys[j].from], city.points[journeys[j].to]) >= 500;
                // The survey asks people of 15 and over.
                Leg { options: cost[j].options, surveyed: far && resident && c.age.is_some_and(|a| a >= 3) }
            });
            Tour { group, legs: legs.collect() }
        })
        .collect();
    let (weights, expected) = tune(&choices, &wanted, &prices.taste, 40);
    let mut random = Random(seed ^ 0x5eed_0dd5);
    let mut way = vec![Way::Walk; journeys.len()];
    for ((_, legs), tour) in tours.iter().zip(&choices) {
        for (j, w) in legs.clone().zip(choose(tour, &weights[tour.group], &prices.taste, &mut random)) {
            way[j] = w;
        }
    }
    step("everybody has chosen");

    let mut leaves: Vec<Option<u32>> = vec![None; journeys.len()];
    let (mut rounds, mut after, mut without) = (Vec::new(), Vec::new(), Vec::new());
    if let Some(how) = &learning {
        let start = |j: usize, c: &Costs| {
            let x = &journeys[j];
            let before = if x.to_be_there { c.seconds[way[j] as usize] } else { 0 };
            Ms::from((x.at * 60).saturating_sub(before)) * 1000
        };
        let traffic = in_taipei(g.sample);
        let drivers = way.iter().enumerate().filter_map(|(j, w)| {
            let mode = if *w == Way::Car { Mode::Car } else { Mode::Motorcycle };
            let x = &journeys[j];
            let go = Driver { mode, from: x.from, to: x.to, start_s: (start(j, &cost[j]) / 1000) as u32 };
            matches!(w, Way::Car | Way::Motorcycle).then_some((j, go))
        });
        let (who_drives, drivers): (Vec<usize>, Vec<Driver>) = drivers.unzip();
        let mut roads = vec![Vec::new(); journeys.len()];
        for (j, r) in who_drives.into_iter().zip(spread_out(&drive, &city.guides[..2], &drivers, traffic)) {
            roads[j] = r.unwrap_or_default();
        }
        // Tours keep the order of the journeys.
        let mut plans = Plans {
            start: cost.iter().enumerate().map(|(j, c)| start(j, c)).collect(),
            expected: cost.iter().map(|c| c.drives.map(|d| d.map(|d| d.1))).collect(),
            way: way.clone(),
            roads,
        };
        let stages: Vec<Stage> = journeys
            .iter()
            .zip(&cost)
            .map(|(x, c)| Stage {
                from: x.from,
                to: x.to,
                at: Ms::from(x.at) * 60_000,
                to_be_there: x.to_be_there,
                drives: c.drives.map(|d| d.map(|d| d.0)),
            })
            .collect();
        step("first roads");
        let mut last = None;
        let mut repeat = |choices: &mut [Tour], plans: &mut Plans, closures: &[Closure], how: &Learning, past: Option<&Past>| {
            let place = Place { net: &drive, guides: [&city.guides[0], &city.guides[1]], traffic, closures };
            learn(&place, choices, &stages, &weights, &prices.taste, plans, how, past, &|_| false, |r, plans, arrived| {
                if whole_city {
                    let mut day = scenario::Day::new(journeys.len());
                    day.see(plans, arrived, &journeys, &cost, &stages);
                    last = Some(day);
                }
                step(&in_words(r))
            })
        };
        let past;
        (rounds, past) = repeat(&mut choices, &mut plans, &[], how, None)?;
        if let Some(path) = &times_path {
            write_times(path, &past.profile, drive.links().len())?;
        }
        if !closures.is_empty() {
            step("the roads close, and nobody was told");
            let (mut same_choices, mut same_plans) = (choices.clone(), plans.clone());
            after = repeat(&mut choices, &mut plans, &closures, how, Some(&past))?.0;
            step("as many more days with nothing closed, to compare");
            let as_long = Learning { least: after.len(), most: after.len(), ..*how };
            without = repeat(&mut same_choices, &mut same_plans, &[], &as_long, Some(&past))?.0;
        }
        if let Some(day) = last {
            let usual = scenario::Usual {
                ground,
                file: &network,
                net: &drive,
                traffic,
                rules,
                prices,
                who: &who,
                things: &things,
                journeys: &journeys,
                cost: &cost,
                stages: &stages,
                weights: &weights,
                choices: &choices,
                plans: &plans,
                past: &past,
                day: &day,
                how: *how,
                sample: g.sample,
                seed,
            };
            if let Some(path) = &lite_path {
                lite::write(&usual, &city, path)?;
                step("the town for the quick guess");
            }
            for s in &tried {
                let path = format!("{out}/{}.try.json", s.id);
                let found = lite::expect(&usual, s)?.to_string();
                let made = std::fs::create_dir_all(&out).and_then(|()| std::fs::write(&path, found));
                made.map_err(|e| format!("{path}: {e}"))?;
                step(&format!("tried {}", s.id));
            }
            if !scenarios.is_empty() {
                scenario::run(&usual, &scenarios, days, &out, &step)?;
            }
        }
        way = plans.way;
        for (c, leg) in cost.iter_mut().zip(choices.iter().flat_map(|t| &t.legs)) {
            c.options = leg.options;
        }
        for (j, (c, expected)) in cost.iter_mut().zip(&plans.expected).enumerate() {
            for (drive, ms) in c.drives.iter().zip(expected) {
                if let (Some((d, _)), Some(ms)) = (drive, ms) {
                    c.seconds[d.way as usize] = ((ms + d.park) / 1000) as u32;
                }
            }
            if matches!(way[j], Way::Car | Way::Motorcycle) {
                leaves[j] = Some((plans.start[j] / 1000) as u32);
            }
        }
    }

    let start_s = |j: usize| {
        let x = &journeys[j];
        if let Some(s) = leaves[j] {
            return s;
        }
        if x.to_be_there {
            (x.at * 60).saturating_sub(cost[j].seconds[way[j] as usize])
        } else {
            x.at * 60
        }
    };
    let mut count = [0u64; WAYS];
    let mut km = [0u64; WAYS];
    for (j, w) in way.iter().enumerate() {
        count[*w as usize] += 1;
        km[*w as usize] += u64::from(metres(city.points[journeys[j].from], city.points[journeys[j].to]));
    }
    let all_ways = [
        Way::Walk,
        Way::Bike,
        Way::Transit,
        Way::BusOnly,
        Way::BikeAndMetro,
        Way::Car,
        Way::CarPassenger,
        Way::Motorcycle,
        Way::MotorcyclePassenger,
    ];
    let by_way: serde_json::Map<String, Value> = all_ways
        .iter()
        .map(|&w| {
            let n = count[w as usize];
            let mean = km[w as usize] as f64 / 1000.0 / n.max(1) as f64;
            (format!("{w:?}"), json!({"trips": n * g.sample, "mean_straight_km": (mean * 10.0).round() / 10.0}))
        })
        .collect();

    // How long people from New Taipei expect to travel to work or school, against what they told the survey.
    let mut commute = [0u64; 7];
    for (j, x) in journeys.iter().enumerate() {
        let c = &who[x.person];
        let first = j == 0 || journeys[j - 1].person != x.person;
        let studies_or_works = matches!(c.day[1].kind, Kind::Work | Kind::School);
        if first
            && studies_or_works
            && c.home < modes.zones.len()
            && modes.zones[c.home].starts_with(cities[1])
            && c.age >= Some(3)
        {
            commute[(cost[j].seconds[way[j] as usize] as usize / 600).min(6)] += 1;
        }
    }
    let of_all = commute.iter().sum::<u64>() as f64;

    let report = json!({
        "citizens": who.len(), "each_stands_for": g.sample, "trips": journeys.len(),
        "with_car": things.iter().filter(|b| b.car).count(), "with_motorcycle": things.iter().filter(|b| b.motorcycle).count(),
        "ways": by_way,
        "rounds": rounds.iter().map(round_report).collect::<Vec<_>>(),
        // The first of these is the day of the surprise, the last one what people have settled on.
        "rounds_with_closure": after.iter().map(round_report).collect::<Vec<_>>(),
        "same_rounds_without_closure": without.iter().map(round_report).collect::<Vec<_>>(),
        "shares_fitted_to_surveys": cities.iter().enumerate().map(|(k, c)| {
            let sum: f64 = wanted[k].iter().sum();
            let row = |v: &dyn Fn(usize) -> f64| ["walk", "bike", "metro", "bus", "motorcycle", "car"].iter().enumerate()
                .map(|(i, n)| (n.to_string(), json!(v(i)))).collect::<serde_json::Map<_, _>>();
            (c.to_string(), json!({
                "survey": row(&|i| percent(wanted[k][i], sum)), "model": row(&|i| percent(expected[k][i], 1.0)),
                "weights": row(&|i| (weights[k][i] * 1000.0).round() / 1000.0),
            }))
        }).collect::<serde_json::Map<_, _>>(),
        "commute_minutes_new_taipei": {
            "survey": modes.surveys[cities[1]].commute_minutes, "model": commute.map(|n| percent(n as f64, of_all)),
        },
        "bikes": bikes(&city, &modes, &cost, &way, &start_s, g.sample, seed),
        "metro": metro(&modes, &cost, &way, g.sample, od_path.as_deref())?,
    });
    step("bikes");
    if let Some(path) = hours_path {
        let mut left = std::collections::BTreeMap::new();
        for (j, x) in journeys.iter().enumerate() {
            let Some((_, station)) = by_metro(&cost[j], way[j]) else { continue };
            let there = start_s(j) + cost[j].seconds[way[j] as usize];
            let walk = city.on_foot(metres(city.transit.spots[station as usize], city.points[x.to]));
            *left.entry((station, exit_hour(there, walk))).or_insert(0) += g.sample;
        }
        let write = || -> std::io::Result<()> {
            let mut f = std::io::BufWriter::new(std::fs::File::create(&path)?);
            writeln!(f, "station,hour,left")?;
            for ((s, hour), n) in &left {
                writeln!(f, "{},{hour},{n}", modes.transit.metro_stations[*s as usize])?;
            }
            f.flush()
        };
        write().map_err(|e| format!("{path}: {e}"))?;
    }
    if let Some(path) = trips_path {
        let write = || -> std::io::Result<()> {
            let mut f = std::io::BufWriter::new(std::fs::File::create(&path)?);
            writeln!(f, "citizen,way,from_point,to_point,start_s,expected_s")?;
            for (j, x) in journeys.iter().enumerate() {
                let expected = cost[j].seconds[way[j] as usize];
                writeln!(f, "{},{:?},{},{},{},{expected}", x.person, way[j], x.from, x.to, start_s(j))?;
            }
            f.flush()
        };
        write().map_err(|e| format!("{path}: {e}"))?;
        step("trips written");
    }
    println!("{}", serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?);
    Ok(())
}

fn bikes(
    city: &City,
    modes: &Modes,
    cost: &[Costs],
    way: &[Way],
    start_s: &dyn Fn(usize) -> u32,
    sample: u64,
    seed: u64,
) -> Value {
    let mut near = Vec::new();
    let stations: Vec<Station> = city
        .bikes
        .iter()
        .enumerate()
        .map(|(i, b)| {
            city.bike_grid.near(city.bike_spots[i], 1_500, &mut near);
            near.sort_unstable_by_key(|n| (n.1, n.0));
            let others = near.iter().filter(|n| n.0 != i).map(|&(s, d)| (s, city.on_foot(d))).collect();
            Station { docks: b.3, bikes: b.4, others }
        })
        .collect();
    // One citizen stands for several riders, who set out within a quarter of an hour.
    let mut random = Random(seed ^ 0xb1ce);
    let mut rides = Vec::new();
    for (j, w) in way.iter().enumerate() {
        let c = &cost[j];
        let (ride, before) = match w {
            Way::Bike => (c.bike[0], 0),
            Way::BikeAndMetro => (c.bike[1], c.bike_after),
            _ => continue,
        };
        let Some((from, to, ride)) = ride else { continue };
        for _ in 0..sample {
            let start = (start_s(j) + before + random.below(900) as u32).saturating_sub(450);
            rides.push(BikeRide { start, ride, from, to });
        }
    }
    let out = borrow(&stations, &rides);
    // Only rides from stations in Taipei are published.
    let taipei: Vec<&BikeRide> = rides.iter().filter(|r| city.bikes[r.from].5 == "TPE").collect();
    let mut by_hour = vec![0u64; 24];
    let mut by_half_km = vec![0u64; 13];
    for r in &taipei {
        by_hour[(r.start as usize / 3600) % 24] += 1;
        by_half_km[(metres(city.bike_spots[r.from], city.bike_spots[r.to]) as usize / 500).min(12)] += 1;
    }
    let made = taipei.len() as u64;
    // Half the summed difference between two distributions, in percent.
    let apart = |a: &[u64], b: &[u64]| {
        let (sa, sb) = (a.iter().sum::<u64>() as f64, b.iter().sum::<u64>() as f64);
        percent(a.iter().zip(b).map(|(x, y)| (*x as f64 / sa.max(1.0) - *y as f64 / sb).abs()).sum::<f64>() / 2.0, 1.0)
    };
    let real = &modes.rides.validate;
    json!({
        "rides": rides.len(), "from_taipei": made, "real_from_taipei": real.rides, "real_in_the_other_weeks": modes.rides.calibrate.rides,
        "wrong_hour_percent": apart(&by_hour, &real.by_hour), "wrong_distance_percent": apart(&by_half_km, &real.by_half_km),
        "by_hour": by_hour, "by_half_km": by_half_km,
        "no_bike": out.no_bike, "from_another_station": out.elsewhere, "returned_elsewhere": out.returned_elsewhere,
        "waits_for_a_dock": out.waits, "left_far_away": out.far_away,
        "bikes_before_and_after": [stations.iter().map(|s| u64::from(s.bikes)).sum::<u64>(), out.bikes_at_end.iter().map(|b| u64::from(*b)).sum::<u64>()],
    })
}

/// First and last metro station of a journey.
pub fn by_metro(c: &Costs, w: Way) -> Option<(u16, u16)> {
    match w {
        Way::Transit => c.metro[0],
        Way::BikeAndMetro => c.metro[1],
        _ => None,
    }
}

/// Nobody walks longer than this from the last station; who is farther away takes a bus (A64).
const LONGEST_FROM_STATION_S: u32 = 1_200;

/// The hour somebody leaves the last station, from when they are there and how long they walk (A64).
fn exit_hour(there_s: u32, walk_s: u32) -> u32 {
    there_s.saturating_sub(walk_s.min(LONGEST_FROM_STATION_S)) / 3600
}

fn metro(modes: &Modes, cost: &[Costs], way: &[Way], sample: u64, path: Option<&str>) -> Result<Value, String> {
    let mut pairs = std::collections::BTreeMap::new();
    for (c, w) in cost.iter().zip(way) {
        if let Some(pair) = by_metro(c, *w) {
            *pairs.entry(pair).or_insert(0) += sample;
        }
    }
    if let Some(path) = path {
        let write = || -> std::io::Result<()> {
            let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
            writeln!(f, "origin,destination,trips")?;
            for ((a, b), n) in &pairs {
                let name = |s: u16| &modes.transit.metro_stations[s as usize];
                writeln!(f, "{},{},{n}", name(*a), name(*b))?;
            }
            f.flush()
        };
        write().map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(json!({"trips": pairs.values().sum::<u64>()}))
}

#[cfg(test)]
mod tests {
    use super::exit_hour;

    #[test]
    fn the_gate_is_left_before_the_walk() {
        assert_eq!(exit_hour(9 * 3600 + 300, 299), 9);
        assert_eq!(exit_hour(9 * 3600 + 300, 301), 8);
        // Who is two hours on foot from the station took a bus.
        assert_eq!(exit_hour(9 * 3600 + 1_200, 7_200), 9);
        assert_eq!(exit_hour(9 * 3600 + 1_199, 7_200), 8);
        assert_eq!(exit_hour(25 * 3600, 0), 25, "after midnight");
        assert_eq!(exit_hour(60, 300), 0);
    }
}
