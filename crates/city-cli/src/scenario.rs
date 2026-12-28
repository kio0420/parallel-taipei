//! What-if days: reads the files in scenarios/, changes the city they start from, and compares
//! everybody's day with the same day in the city as it was. See docs/MODEL.md.

use city_core::{Closure, Ms, Network, Search};
use city_people::{Citizen, Kind, Role};
use city_trips::{
    learn, metres, weight, Belongings, Learning, Option_, Past, Place, Plans, Random, Rules, Stage, Taste, Tour, Way, Weights,
    NONE,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::day::{by_metro, in_words, look, with_lines, Costs, Ground, Journey, Line, Lines, Prices};
use crate::roads;

/// People this much later than planned are still on time (A66).
const ON_TIME_S: u32 = 300;
/// Lost when somebody finds the line closed and has to think again (A65).
const SURPRISE_S: u32 = 300;
/// Who would be later than this gives up, as in the metro on its own (A28).
const TOO_LATE_S: u32 = 3_600;
/// Walking longer than this is not counted as a way to go.
const HOPELESS_S: u32 = 3 * 3600;
/// The last days that are averaged.
const LAST: usize = 8;
/// Citizens shown as dots.
const SHOWN: usize = 2_500;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    /// Nobody was told; or it rains, which everybody sees in the morning.
    FirstDay,
    /// People have known for many days.
    Adapted,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    RailClosure {
        line: String,
        from: String,
        to: String,
    },
    StationClosure {
        station: String,
        from: String,
        to: String,
    },
    RoadClosure {
        road: String,
        from: String,
        to: String,
    },
    Rain {
        outside_feels_percent: u32,
        wet_minutes: u32,
        road_speed_percent: u64,
        road_capacity_percent: u64,
    },
    BusService {
        route: String,
        times: u32,
    },
    BusLane {
        route: String,
    },
    StayHome {
        percent_of_workers: u64,
    },
    StartLater {
        percent_of_workers: u64,
        minutes: u32,
    },
    EverybodyDrives {},
    MotorcyclesToTransit {},
    /// A new line out and back. Places as longitude and latitude; seconds between stops by time of day.
    NewBus {
        stops: Vec<(f64, f64)>,
        headway_min: u32,
        out: Vec<Vec<u32>>,
        back: Vec<Vec<u32>>,
    },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub id: String,
    #[serde(rename = "name")]
    _name: String,
    #[serde(rename = "group")]
    _group: String,
    #[serde(rename = "trust")]
    _trust: String,
    base: String,
    pub event: Event,
    pub responses: Vec<Response>,
    #[serde(rename = "notes")]
    _notes: Vec<String>,
}

pub fn read(path: &str) -> Result<Scenario, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let s: Scenario = serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
    if s.base != "weekday_v1" {
        return Err(format!("{path}: there is no other day than weekday_v1"));
    }
    let odd = match s.event {
        Event::Rain { .. } => s.responses != [Response::FirstDay],
        Event::RailClosure { .. } | Event::StationClosure { .. } | Event::RoadClosure { .. } => s.responses.is_empty(),
        _ => s.responses != [Response::Adapted],
    };
    if odd {
        return Err(format!("{path}: this kind of change has no such response"));
    }
    Ok(s)
}

/// The ordinary day everything starts from.
pub struct Usual<'a> {
    pub ground: Ground<'a>,
    pub file: &'a roads::File,
    pub net: &'a Network,
    pub traffic: city_core::Traffic,
    pub rules: Rules,
    pub prices: Prices,
    pub who: &'a [Citizen],
    pub things: &'a [Belongings],
    pub journeys: &'a [Journey],
    pub cost: &'a [Costs],
    pub stages: &'a [Stage],
    pub weights: &'a [Weights],
    pub choices: &'a [Tour],
    pub plans: &'a Plans,
    pub past: &'a Past,
    pub day: &'a Day,
    pub how: Learning,
    pub sample: u64,
    pub seed: u64,
}

/// What became of every journey, over one or more days.
#[derive(Clone)]
pub struct Day {
    days: u32,
    /// Sums over the days.
    seconds: Vec<u32>,
    done: Vec<u8>,
    /// Days on which there was no way but hours of walking.
    afoot: Vec<u8>,
    on_time: Vec<u8>,
    wait: Vec<u32>,
    rides: Vec<u8>,
    /// Days by metro or bus.
    boarded: Vec<u8>,
    drove: u64,
    /// The last day.
    pub start: Vec<u32>,
    pub end: Vec<Option<u32>>,
    pub way: Vec<Way>,
    /// Did not take place.
    off: Vec<bool>,
}

fn wheel(way: Way) -> Option<usize> {
    match way {
        Way::Car | Way::CarPassenger => Some(0),
        Way::Motorcycle | Way::MotorcyclePassenger => Some(1),
        _ => None,
    }
}

fn waits(c: &Costs, way: Way) -> (u16, u8) {
    match way {
        Way::Transit => c.waits[0],
        Way::BusOnly => c.waits[1],
        Way::BikeAndMetro => c.waits[2],
        _ => (0, 0),
    }
}

impl Day {
    pub fn new(journeys: usize) -> Day {
        Day {
            days: 0,
            seconds: vec![0; journeys],
            done: vec![0; journeys],
            afoot: vec![0; journeys],
            on_time: vec![0; journeys],
            wait: vec![0; journeys],
            rides: vec![0; journeys],
            boarded: vec![0; journeys],
            drove: 0,
            start: vec![0; journeys],
            end: vec![None; journeys],
            way: vec![Way::Walk; journeys],
            off: vec![false; journeys],
        }
    }

    /// Adds a day: when everybody set out and arrived.
    pub fn see(&mut self, plans: &Plans, arrived: &[Option<Ms>], journeys: &[Journey], cost: &[Costs], stages: &[Stage]) {
        self.days += 1;
        for (j, x) in journeys.iter().enumerate() {
            if self.off[j] {
                continue;
            }
            let way = plans.way[j];
            let drives = matches!(way, Way::Car | Way::Motorcycle);
            let (start, end) = if drives && x.from == x.to {
                (x.at * 60, Some(x.at * 60))
            } else if drives {
                let park = wheel(way).and_then(|m| stages[j].drives[m]).map_or(0, |d| d.park);
                self.drove += 1;
                ((plans.start[j] / 1000) as u32, arrived[j].map(|t| ((t + park) / 1000) as u32))
            } else {
                let taken = wheel(way).and_then(|m| Some((plans.expected[j][m]? + stages[j].drives[m]?.park) / 1000));
                let takes = taken.map_or(cost[j].seconds[way as usize], |s| s as u32);
                let start = if x.to_be_there { (x.at * 60).saturating_sub(takes) } else { x.at * 60 };
                (start, Some(start + takes))
            };
            self.put(j, x, way, start, end, waits(&cost[j], way));
        }
    }

    fn put(&mut self, j: usize, x: &Journey, way: Way, start: u32, end: Option<u32>, (wait, rides): (u16, u8)) {
        // Nobody would do it: the model knows no other way, such as the train from another city.
        let hopeless = way == Way::Walk && end.is_some_and(|e| e.saturating_sub(start) > HOPELESS_S);
        self.afoot[j] += u8::from(hopeless);
        let end = end.filter(|_| !hopeless);
        (self.way[j], self.start[j], self.end[j]) = (way, start, end);
        if let Some(end) = end {
            self.seconds[j] += end.saturating_sub(start);
            self.done[j] += 1;
            self.on_time[j] += u8::from(x.to_be_there && end <= x.at * 60 + ON_TIME_S);
            self.wait[j] += u32::from(wait);
            self.rides[j] += rides;
            self.boarded[j] += u8::from(rides > 0);
        }
    }

    /// Forgets the journey and puts another in its place. Only for a single day.
    fn instead(&mut self, j: usize, x: &Journey, way: Way, start: u32, end: Option<u32>, waits: (u16, u8)) {
        (self.seconds[j], self.done[j], self.afoot[j], self.on_time[j]) = (0, 0, 0, 0);
        (self.wait[j], self.rides[j], self.boarded[j]) = (0, 0, 0);
        self.put(j, x, way, start, end, waits);
    }

    fn minutes(&self, j: usize) -> Option<f64> {
        (self.done[j] > 0).then(|| f64::from(self.seconds[j]) / 60.0 / f64::from(self.done[j]))
    }
}

/// Takes a station out of a line: trains pass without stopping.
fn passing(line: &Line, station: usize) -> Option<Line> {
    let mut l = line.clone();
    while let Some(i) = l.stops.iter().position(|&s| s == station) {
        l.stops.remove(i);
        for seconds in &mut l.seconds {
            if i == 0 || i == seconds.len() {
                seconds.remove(i.min(seconds.len() - 1));
            } else {
                seconds[i - 1] += seconds.remove(i);
            }
        }
        if l.stops.len() < 2 {
            return None;
        }
    }
    Some(l)
}

/// Minutes from `07:30`.
fn minute(text: &str) -> Result<u32, String> {
    Ok((crate::clock(text)? / 60_000) as u32)
}

/// Links a bus line drives along, by leg; None where the way found is no sensible one for a bus.
fn streets(u: &Usual, line: &Line, lines: &Lines) -> Vec<Option<Vec<usize>>> {
    let points = u.ground.points;
    let near: Vec<usize> = line
        .stops
        .iter()
        .map(|&s| {
            let at = crate::day::spot(lines.stops[s].0, lines.stops[s].1);
            (0..points.len()).min_by_key(|&p| metres(points[p], at)).unwrap_or(0)
        })
        .collect();
    let mut search = Search::new(u.net);
    near.windows(2)
        .map(|w| {
            let free = |l: usize, _| u.net.links()[l].free_flow();
            let way = search.fastest(u.net, &u.ground.guides[0], w[0], w[1], free)?.1;
            let long: u64 = way.iter().map(|&l| u.net.links()[l].length_mm / 1000).sum();
            (long <= u64::from(metres(points[w[0]], points[w[1]])) * 2 + 200).then_some(way)
        })
        .collect()
}

const LANES_TO_SPARE: u64 = 3;

/// One lane of the wide roads along a bus route is for buses only. Returns the links, and the lines
/// with buses there as fast all day as at the best time of day watched (A69).
fn bus_lane(u: &Usual, route: &str, all: &mut [Line]) -> Result<Vec<usize>, String> {
    let mut taken = Vec::new();
    for line in all.iter_mut().filter(|l| l.route == route) {
        for (leg, way) in streets(u, line, &u.ground.modes.transit).into_iter().enumerate() {
            let Some(way) = way else { continue };
            let long = |l: &usize| u.net.links()[*l].length_mm;
            let wide: Vec<usize> = way.iter().copied().filter(|&l| u.net.links()[l].lanes >= LANES_TO_SPARE).collect();
            if wide.iter().map(long).sum::<u64>() * 2 >= way.iter().map(long).sum::<u64>() {
                let best = line.seconds.iter().map(|s| s[leg]).min().unwrap_or(0);
                line.seconds.iter_mut().for_each(|s| s[leg] = best);
                taken.extend(wide);
            }
        }
    }
    taken.sort_unstable();
    taken.dedup();
    if taken.is_empty() {
        return Err(format!("no road of route {route} has a lane to spare"));
    }
    Ok(taken)
}

/// The lines of the city and a new one, whose stops come after all others.
pub fn with_new_bus(lines: &Lines, event: &Event) -> Result<Vec<Line>, String> {
    let Event::NewBus { stops, headway_min, out, back } = event else { return Err("not a new bus".into()) };
    let times = lines.patterns.first().map_or(0, |l| l.headway.len());
    let fits = |s: &[Vec<u32>]| s.len() == times && s.iter().all(|s| s.len() + 1 == stops.len() && s.iter().all(|v| *v > 0));
    if stops.len() < 2 || *headway_min == 0 || !fits(out) || !fits(back) {
        return Err("the new bus has no headway, or its times do not fit its stops".into());
    }
    let first = lines.stops.len();
    let there: Vec<usize> = (first..first + stops.len()).collect();
    let line = |stops: Vec<usize>, seconds: &Vec<Vec<u32>>| Line {
        line: String::new(),
        route: NEW_ROUTE.into(),
        stops,
        seconds: seconds.clone(),
        headway: vec![headway_min * 60; times],
    };
    let mut all = lines.patterns.clone();
    all.push(line(there.clone(), out));
    all.push(line(there.into_iter().rev().collect(), back));
    Ok(all)
}

/// No route in the data is called this.
const NEW_ROUTE: &str = "（新路線）";

pub const LOOSE: [Way; 5] = [Way::Walk, Way::Bike, Way::Transit, Way::BusOnly, Way::BikeAndMetro];

/// Takes over what journeys without a vehicle cost now. True when anything is different.
fn renew(old: &mut Costs, new: &Costs) -> bool {
    let mut other = false;
    for w in LOOSE.map(|w| w as usize) {
        other |= old.options[w] != new.options[w] || old.seconds[w] != new.seconds[w];
        (old.options[w], old.seconds[w]) = (new.options[w], new.seconds[w]);
    }
    (old.waits, old.metro, old.bike, old.bike_after) = (new.waits, new.metro, new.bike, new.bike_after);
    other
}

/// Takes over better buses. The ways of before are all still there, but only two with rides are kept:
/// the fastest of all and the fastest with buses only. Were a bus to push the metro off that list, there would
/// be less to choose from, and better buses would send people into their cars. So the most popular way with
/// the metro stays, and the fastest without it. True when anything is different.
pub fn renew_with_better_buses(old: &mut Costs, new: &Costs, w: &Weights, t: &Taste) -> bool {
    let (best, only, bike) = (Way::Transit as usize, Way::BusOnly as usize, Way::BikeAndMetro as usize);
    let of = |c: &Costs| {
        [(c.options[best], c.seconds[best], c.waits[0], c.metro[0]), (c.options[only], c.seconds[only], c.waits[1], None)]
    };
    let before = of(old);
    // Those of before first: they stay when there is nothing better.
    let ways = || before.into_iter().chain(of(new)).filter(|x| x.0.minutes.is_finite());
    let worth = |way: Way, o: &Option_| weight(way, o, w, t);
    let by_metro =
        ways().filter(|x| x.0.metro).reduce(|a, b| if worth(Way::Transit, &b.0) > worth(Way::Transit, &a.0) { b } else { a });
    let by_bus = ways().filter(|x| !x.0.metro).reduce(|a, b| if b.0.minutes < a.0.minutes { b } else { a });
    let nothing = (NONE, 0, (0, 0), None);
    let after = [by_metro.or(by_bus).unwrap_or(nothing), by_metro.and(by_bus).unwrap_or(nothing)];
    let mut other = false;
    for (slot, (i, x)) in [best, only].into_iter().zip(after).enumerate() {
        other |= x.0.minutes.is_finite() && !before.iter().any(|b| (b.0, b.1) == (x.0, x.1));
        (old.options[i], old.seconds[i], old.waits[slot]) = (x.0, x.1, x.2);
    }
    old.metro[0] = after[0].3;
    if worth(Way::BikeAndMetro, &new.options[bike]) > worth(Way::BikeAndMetro, &old.options[bike]) {
        other = true;
        (old.options[bike], old.seconds[bike], old.waits[2]) = (new.options[bike], new.seconds[bike], new.waits[2]);
        (old.metro[1], old.bike[1], old.bike_after) = (new.metro[1], new.bike[1], new.bike_after);
    }
    other
}

/// The changed city.
struct Changed {
    cost: Vec<Costs>,
    journeys: Vec<Journey>,
    stages: Vec<Stage>,
    choices: Vec<Tour>,
    /// Tours that choose again on the first day.
    forced: Vec<bool>,
    off: Vec<bool>,
    net: Option<Network>,
    closures: Vec<Closure>,
}

/// Journeys whose metro and bus part lies mostly between two times, going by its middle (A65).
fn within(u: &Usual, j: usize, from: u32, to: u32) -> bool {
    let end = u.day.end[j].unwrap_or(u.day.start[j]);
    (from * 60..to * 60).contains(&((u.day.start[j] + end) / 2))
}

fn change(u: &Usual, event: &Event) -> Result<Changed, String> {
    let mut c = nothing(u);
    // What people expect of the roads was learned; the rest of the options is in `cost`.
    for (cost, leg) in c.cost.iter_mut().zip(u.choices.iter().flat_map(|t| &t.legs)) {
        cost.options = leg.options;
    }
    let mut first = Vec::with_capacity(u.choices.len());
    let mut legs = 0;
    for t in u.choices {
        first.push(legs);
        legs += t.legs.len();
    }
    let tour_of = {
        let mut of = vec![0; legs];
        for (i, t) in u.choices.iter().enumerate() {
            of[first[i]..first[i] + t.legs.len()].fill(i);
        }
        of
    };
    let lines = &u.ground.modes.transit.patterns;
    // Works out again what journeys without a vehicle take, for those that `matter`.
    let take =
        |c: &mut Changed, ground: &Ground, lines: &[Line], rules: Rules, prices: Prices, matters: &dyn Fn(usize) -> bool| {
            let better = matches!(event, Event::BusService { .. } | Event::BusLane { .. } | Event::NewBus { .. });
            let new = look(&with_lines(ground, lines, rules, prices)?, &c.journeys, u.who, u.things, false, matters);
            for (j, new) in new.iter().enumerate().filter(|(j, _)| matters(*j)) {
                let new = new.as_ref().ok_or("a journey was left out")?;
                let other = if better {
                    let w = &u.weights[u.choices[tour_of[j]].group];
                    renew_with_better_buses(&mut c.cost[j], new, w, &u.prices.taste)
                } else {
                    renew(&mut c.cost[j], new)
                };
                if other {
                    c.forced[tour_of[j]] = true;
                }
            }
            Ok::<_, String>(())
        };
    let whole = |from: &str, to: &str| {
        let (from, to) = (minute(from)?, minute(to)?);
        Ok::<_, String>(move |j: usize| within(u, j, from, to))
    };
    let workers = |percent: u64, salt: u64| {
        let mut random = Random(u.seed ^ salt);
        let part = u.who.iter().map(|p| random.below(100) < percent && p.role == Role::Worker);
        part.collect::<Vec<bool>>()
    };
    match event {
        Event::RailClosure { line, from, to } => {
            let left: Vec<Line> = lines.iter().filter(|l| l.line != *line).cloned().collect();
            if left.len() == lines.len() {
                return Err(format!("no line called {line}"));
            }
            take(&mut c, &u.ground, &left, u.rules, u.prices, &whole(from, to)?)?;
        }
        Event::StationClosure { station, from, to } => {
            let names = &u.ground.modes.transit.metro_stations;
            let s = names.iter().position(|n| n == station).ok_or(format!("no station called {station}"))?;
            let left: Vec<Line> = lines.iter().filter_map(|l| passing(l, s)).collect();
            take(&mut c, &u.ground, &left, u.rules, u.prices, &whole(from, to)?)?;
        }
        Event::RoadClosure { road, from, to } => c.closures = roads::closing(u.file, &format!("{road}@{from}-{to}"))?,
        Event::Rain { outside_feels_percent: feels, wet_minutes: wet, road_speed_percent, road_capacity_percent } => {
            let rules = Rules { walk: u.rules.walk * feels / 100, ..u.rules };
            let mut prices = u.prices;
            (prices.cycling, prices.wet) = (*feels, *wet);
            take(&mut c, &u.ground, lines, rules, prices, &|_| true)?;
            let mut links = u.net.links().to_vec();
            for l in &mut links {
                l.speed_mm_s = (l.speed_mm_s * road_speed_percent / 100).max(1);
                l.per_hour = (l.per_hour * road_capacity_percent / 100).max(1);
            }
            c.net = Some(Network::new(u.net.nodes(), links)?);
            // On a motorcycle the usual minutes on the road feel longer too.
            for j in 0..legs {
                if let (Some(d), Some(ms)) = (&mut c.stages[j].drives[1], u.plans.expected[j][1]) {
                    d.extra += ms as f64 / 60_000.0 * (f64::from(*feels) / 100.0 - 1.0) + f64::from(*wet);
                }
            }
            c.forced.fill(true);
        }
        Event::BusService { route, times } => {
            let mut all = lines.clone();
            let mut some = 0;
            for l in all.iter_mut().filter(|l| l.route == *route) {
                l.headway.iter_mut().for_each(|h| *h /= times.max(&1));
                some += 1;
            }
            if some == 0 {
                return Err(format!("no bus route called {route}"));
            }
            take(&mut c, &u.ground, &all, u.rules, u.prices, &|_| true)?;
        }
        Event::NewBus { stops, .. } => {
            let all = with_new_bus(&u.ground.modes.transit, event)?;
            let ground = Ground { more_stops: stops, ..u.ground };
            take(&mut c, &ground, &all, u.rules, u.prices, &|_| true)?;
        }
        Event::BusLane { route } => {
            let mut all = lines.clone();
            let taken = bus_lane(u, route, &mut all)?;
            let mut links = u.net.links().to_vec();
            let km = taken.iter().map(|&l| links[l].length_mm).sum::<u64>() as f64 / 1e6;
            eprintln!("         {} links, {km:.1} km of lane", taken.len());
            for l in taken {
                links[l].per_hour = links[l].per_hour * (links[l].lanes - 1) / links[l].lanes;
                links[l].lanes -= 1;
            }
            c.net = Some(Network::new(u.net.nodes(), links)?);
            take(&mut c, &u.ground, &all, u.rules, u.prices, &|_| true)?;
        }
        Event::StayHome { percent_of_workers } => {
            let stay = workers(*percent_of_workers, 0x57a7_0fff);
            let mut leg = 0;
            for (i, t) in c.choices.iter_mut().enumerate() {
                let all = leg..leg + t.legs.len();
                leg = all.end;
                let person = &u.who[u.journeys[all.start].person];
                // The way to work, and what is done on the way home.
                let works = person
                    .day
                    .iter()
                    .filter(|a| a.kind == Kind::Work)
                    .any(|a| u.journeys[all.clone()].iter().any(|x| x.to == a.point && x.at == a.from));
                if !stay[u.journeys[all.start].person] || !works {
                    continue;
                }
                for (j, l) in all.zip(&mut t.legs) {
                    l.options = [NONE; city_trips::WAYS];
                    l.options[Way::Walk as usize] = Option_ { minutes: 0.0, metro: false, bus: false };
                    c.cost[j].options = l.options;
                    c.stages[j].drives = [None; 2];
                    c.off[j] = true;
                }
                c.forced[i] = true;
            }
        }
        Event::StartLater { percent_of_workers, minutes } => {
            let later = workers(*percent_of_workers, 0x57a7_7000);
            for (j, x) in c.journeys.iter_mut().enumerate().filter(|(_, x)| later[x.person]) {
                x.at += minutes;
                c.stages[j].at += Ms::from(*minutes) * 60_000;
                c.forced[tour_of[j]] = true;
            }
            take(&mut c, &u.ground, lines, u.rules, u.prices, &|j| later[u.journeys[j].person])?;
        }
        Event::EverybodyDrives {} => {
            // Who is of age gets a car, the others are taken along.
            let grown = |p: &Citizen| p.age.is_none_or(|a| a >= 4);
            let things: Vec<Belongings> =
                u.who.iter().zip(u.things).map(|(p, b)| Belongings { car: grown(p), car_at_home: true, ..*b }).collect();
            let city = with_lines(&u.ground, lines, u.rules, u.prices)?;
            let new = look(&city, u.journeys, u.who, &things, true, &|_| true);
            for (j, new) in new.iter().enumerate() {
                let Some(new) = new else { continue };
                let x = &u.journeys[j];
                let Some((drive, _)) = new.drives[0] else {
                    if x.from == x.to {
                        // Next door: no reason to leave the car at home for the rest of the tour.
                        let way = if grown(&u.who[x.person]) { Way::Car } else { Way::CarPassenger };
                        c.cost[j].options = [NONE; city_trips::WAYS];
                        c.cost[j].options[way as usize] = Option_ { minutes: 0.0, metro: false, bus: false };
                    }
                    continue;
                };
                let known = c.cost[j].options[drive.way as usize];
                c.cost[j].options = [NONE; city_trips::WAYS];
                c.cost[j].options[drive.way as usize] =
                    if known.minutes.is_finite() { known } else { new.options[drive.way as usize] };
                c.cost[j].seconds[drive.way as usize] = new.seconds[drive.way as usize];
                c.stages[j].drives = [Some(drive), None];
            }
            c.forced.fill(true);
        }
        Event::MotorcyclesToTransit {} => {
            for (i, t) in u.choices.iter().enumerate() {
                let all = first[i]..first[i] + t.legs.len();
                // Nobody else takes one instead.
                for j in all.clone() {
                    let ways = [Way::Motorcycle, Way::MotorcyclePassenger].map(|w| w as usize);
                    ways.into_iter().for_each(|w| c.cost[j].options[w] = NONE);
                    c.stages[j].drives[1] = None;
                }
                if wheel(u.plans.way[all.start]) != Some(1) {
                    continue;
                }
                for j in all {
                    let cost = &mut c.cost[j];
                    let o = &mut cost.options;
                    let transit = [Way::Transit, Way::BusOnly, Way::BikeAndMetro].map(|w| w as usize);
                    let some = transit.iter().any(|&w| o[w].minutes.is_finite());
                    for (w, o) in o.iter_mut().enumerate() {
                        if !(transit.contains(&w) || (!some && w == Way::Walk as usize)) {
                            *o = NONE;
                        }
                    }
                    if !some && !o[0].minutes.is_finite() {
                        // Too far to walk, and no line goes there: however long it takes.
                        let far = metres(u.ground.points[u.journeys[j].from], u.ground.points[u.journeys[j].to]);
                        cost.seconds[0] = far * u.rules.walk_s_per_km / 1000;
                        o[0] = Option_ { minutes: cost.seconds[0] as f32 / 30.0, metro: false, bus: false };
                    }
                    c.stages[j].drives = [None; 2];
                }
                c.forced[i] = true;
            }
        }
    }
    for (l, cost) in c.choices.iter_mut().flat_map(|t| &mut t.legs).zip(&c.cost) {
        l.options = cost.options;
    }
    Ok(c)
}

/// Nobody was told that trains do not run: who counts on them finds out on the way and takes whatever
/// is best without a vehicle, or gives up. Drivers notice nothing.
fn stranded(u: &Usual, c: &Changed) -> Day {
    let mut day = u.day.clone();
    let mut leg = 0;
    for t in u.choices {
        let mut stuck = false;
        for j in leg..leg + t.legs.len() {
            let (x, way) = (&u.journeys[j], u.day.way[j]);
            if stuck {
                // Never got to where this starts.
                day.instead(j, x, way, u.day.start[j], None, (0, 0));
                (day.off[j], day.end[j]) = (true, None);
                continue;
            }
            let on_it = matches!(way, Way::Transit | Way::BusOnly | Way::BikeAndMetro);
            let same = u.cost[j].seconds[way as usize] == c.cost[j].seconds[way as usize]
                && t.legs[j - leg].options[way as usize] == c.cost[j].options[way as usize];
            if !on_it || same {
                continue;
            }
            let options = &c.cost[j].options;
            let best = LOOSE.into_iter().filter(|w| options[*w as usize].minutes.is_finite());
            let best = best.min_by(|a, b| options[*a as usize].minutes.total_cmp(&options[*b as usize].minutes));
            let start = u.day.start[j];
            let usual = u.day.end[j].unwrap_or(start);
            let end = best.map(|w| start + c.cost[j].seconds[w as usize] + SURPRISE_S).filter(|&e| e <= usual + TOO_LATE_S);
            day.instead(j, x, best.unwrap_or(way), start, end, best.map_or((0, 0), |w| waits(&c.cost[j], w)));
            stuck = end.is_none();
        }
        leg += t.legs.len();
    }
    day
}

/// The city as it was, to repeat for as many days.
fn nothing(u: &Usual) -> Changed {
    Changed {
        cost: u.cost.to_vec(),
        journeys: u.journeys.to_vec(),
        stages: u.stages.to_vec(),
        choices: u.choices.to_vec(),
        forced: vec![false; u.choices.len()],
        off: vec![false; u.journeys.len()],
        net: None,
        closures: Vec::new(),
    }
}

/// Repeats the changed day; the last days are averaged.
fn repeat(u: &Usual, c: &Changed, days: usize, average: usize, step: &dyn Fn(&str)) -> Result<Day, String> {
    let net = c.net.as_ref().unwrap_or(u.net);
    let place = Place { net, guides: [&u.ground.guides[0], &u.ground.guides[1]], traffic: u.traffic, closures: &c.closures };
    let how = Learning { least: days, most: days, ..u.how };
    let (mut choices, mut plans) = (c.choices.clone(), u.plans.clone());
    let mut day = Day::new(c.journeys.len());
    day.off.clone_from(&c.off);
    let mut n = 0;
    let forced = |i: usize| c.forced[i];
    learn(
        &place,
        &mut choices,
        &c.stages,
        u.weights,
        &u.prices.taste,
        &mut plans,
        &how,
        Some(u.past),
        &forced,
        |r, plans, arrived| {
            n += 1;
            if n + average > days {
                day.see(plans, arrived, &c.journeys, &c.cost, &c.stages);
            }
            step(&in_words(r));
        },
    )?;
    Ok(day)
}

const AGES: [&str; 6] = ["6–17", "18–24", "25–44", "45–64", "65+", "?"];

fn age_band(p: &Citizen) -> usize {
    match p.age {
        None => 5,
        Some(a) if a <= 3 => 0,
        Some(a) if a <= 5 => 1,
        Some(a) if a <= 7 => 2,
        Some(a) if a <= 9 => 3,
        Some(_) => 4,
    }
}

const KINDS: [&str; 5] = ["walk", "bike", "transit", "car", "motorcycle"];

fn kind(way: Way) -> usize {
    match way {
        Way::Walk => 0,
        Way::Bike => 1,
        Way::Transit | Way::BusOnly | Way::BikeAndMetro => 2,
        Way::Car | Way::CarPassenger => 3,
        Way::Motorcycle | Way::MotorcyclePassenger => 4,
    }
}

/// Five minutes each, from 04:00 to 30:00.
const SLOTS: usize = 312;
const SLOT_S: u32 = 300;
const DAWN_S: u32 = 4 * 3600;

fn on_the_way(day: &Day, sample: u64, counts: &dyn Fn(usize) -> bool) -> Vec<u64> {
    let mut change = vec![0i64; SLOTS + 1];
    let slot = |t: u32| (t.saturating_sub(DAWN_S).div_ceil(SLOT_S) as usize).min(SLOTS);
    for (start, end) in day.start.iter().zip(&day.end).enumerate().filter(|(j, _)| counts(*j)).map(|x| x.1) {
        if let Some(end) = end {
            change[slot(*start)] += 1;
            change[slot(*end)] -= 1;
        }
    }
    let mut now = 0;
    change[..SLOTS].iter().map(|c| (now += c, now as u64 * sample).1).collect()
}

/// Minutes from the reopening until as many people are on the way as usual, give or take 2% of the
/// usual peak, and stay so for half an hour. None when it is not over by 30:00.
fn recovery(usual: &[u64], now: &[u64], reopened_s: u32) -> Option<u32> {
    let near = usual.iter().max()? / 50;
    let from = (reopened_s.saturating_sub(DAWN_S) / SLOT_S) as usize;
    let calm = |i: usize| (i..i + 6).all(|k| usual.get(k).zip(now.get(k)).is_none_or(|(a, b)| a.abs_diff(*b) <= near));
    (from..SLOTS).find(|&i| calm(i)).map(|i| (i - from) as u32 * SLOT_S / 60)
}

fn tenth(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn hundredth(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// One city on its own.
fn summary(day: &Day, journeys: &[Journey], sample: u64) -> Value {
    let mut minutes: Vec<f64> = (0..journeys.len()).filter_map(|j| day.minutes(j)).collect();
    minutes.sort_by(f64::total_cmp);
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let slowest = &minutes[minutes.len() - minutes.len() / 10..];
    let sum = |f: &dyn Fn(usize) -> u64| (0..journeys.len()).map(f).sum::<u64>() as f64;
    let days = f64::from(day.days.max(1));
    let real = |n: f64| (n / days * sample as f64).round() as u64;
    let due = sum(&|j| if journeys[j].to_be_there && !day.off[j] { u64::from(day.days) } else { 0 });
    let boarded = sum(&|j| u64::from(day.boarded[j]));
    let mut kinds = [0u64; KINDS.len()];
    let mut metro_and_bus = 0;
    for j in (0..journeys.len()).filter(|&j| day.end[j].is_some()) {
        kinds[kind(day.way[j])] += sample;
        metro_and_bus += u64::from(day.way[j] == Way::BikeAndMetro) * sample;
    }
    json!({
        "trips": real(sum(&|j| u64::from(day.done[j]))),
        "mean": hundredth(mean(&minutes)),
        "median": hundredth(minutes.get(minutes.len() / 2).copied().unwrap_or(0.0)),
        "slowest_tenth": hundredth(mean(slowest)),
        "on_time_percent": hundredth(100.0 * sum(&|j| u64::from(day.on_time[j])) / due.max(1.0)),
        "wait": hundredth(sum(&|j| u64::from(day.wait[j])) / 60.0 / boarded.max(1.0)),
        "changes": hundredth(sum(&|j| u64::from(day.rides[j])) / boarded.max(1.0) - 1.0),
        "unfinished": real(sum(&|j| if day.off[j] { 0 } else { u64::from(day.days) - u64::from(day.done[j]) - u64::from(day.afoot[j]) })),
        "no_way": real(sum(&|j| u64::from(day.afoot[j]))),
        "called_off": day.off.iter().filter(|o| **o).count() as u64 * sample,
        "by_kind": KINDS.iter().zip(kinds).map(|(k, n)| (k.to_string(), json!(n))).collect::<serde_json::Map<_, _>>(),
        "of_these_bike_and_metro": metro_and_bus,
    })
}

/// Both cities, journey by journey, for those made in both.
///
/// Whether things are back to normal is told from those who usually travel by the `kinds` that were closed.
fn compare(u: &Usual, usual: &Day, now: &Day, journeys: &[Journey], reopened: Option<(u32, &[usize])>) -> Value {
    let zones = u.ground.modes.zones.len();
    // Journeys, minutes before and after, given up.
    let mut by_zone = vec![(0u64, 0.0, 0.0, 0u64); zones + 1];
    let mut by_age = vec![(0u64, 0.0, 0.0, 0u64); AGES.len()];
    let mut by_kind = vec![(0u64, 0.0, 0.0, 0u64); KINDS.len()];
    let (mut n, mut longer, mut shorter, mut hour) = (0u64, 0u64, 0u64, 0u64);
    for (j, x) in journeys.iter().enumerate() {
        let person = &u.who[x.person];
        let Some(a) = usual.minutes(j) else { continue };
        let rows = [&mut by_zone[person.home.min(zones)], &mut by_age[age_band(person)], &mut by_kind[kind(usual.way[j])]];
        match now.minutes(j) {
            Some(b) => {
                rows.into_iter().for_each(|r| (r.0, r.1, r.2) = (r.0 + 1, r.1 + a, r.2 + b));
                n += 1;
                longer += u64::from(b - a >= 5.0);
                shorter += u64::from(a - b >= 5.0);
                hour += u64::from(b - a > 60.0);
            }
            None if !now.off[j] => rows.into_iter().for_each(|r| r.3 += 1),
            None => {}
        }
    }
    let list = |rows: &[(u64, f64, f64, u64)]| {
        let one = |r: &(u64, f64, f64, u64)| {
            let n = r.0.max(1) as f64;
            json!([r.0 * u.sample, hundredth(r.1 / n), hundredth(r.2 / n), r.3 * u.sample])
        };
        rows.iter().map(one).collect::<Vec<_>>()
    };
    let all = by_age.iter().fold((0.0, 0.0), |s, r| (s.0 + r.1, s.1 + r.2));
    let everybody = |day| on_the_way(day, u.sample, &|_| true);
    let recovered = reopened.map(|(t, kinds)| {
        let hit = |day| on_the_way(day, u.sample, &|j| kinds.contains(&kind(usual.way[j])));
        recovery(&hit(usual), &hit(now), t)
    });
    let share = |k: u64| tenth(100.0 * k as f64 / n.max(1) as f64);
    json!({
        "before": summary(usual, u.journeys, u.sample), "after": summary(now, journeys, u.sample),
        "difference": hundredth((all.1 - all.0) / n.max(1) as f64),
        "longer_by_5_percent": share(longer), "shorter_by_5_percent": share(shorter), "longer_by_60": hour * u.sample,
        "zones": list(&by_zone), "ages": list(&by_age), "kinds": list(&by_kind),
        "recovery_min": recovered,
        "on_the_way": [everybody(usual), everybody(now)],
    })
}

/// Some citizens and their journeys on the last day, for the map: from, to, and for each city when, until when, how.
fn dots(u: &Usual, usual: &Day, now: &Day) -> Value {
    let points = &u.file.points;
    let place = |p: usize| [((points[p].0 - 121.0) * 1e4).round() as i64, ((points[p].1 - 24.0) * 1e4).round() as i64];
    let people = u.journeys.last().map_or(0, |x| x.person + 1);
    let every = (people / SHOWN).max(1);
    let made = |day: &Day, j: usize| {
        let end = day.end[j]?;
        Some(json!([day.start[j] / 10, (end - day.start[j]) / 10, kind(day.way[j])]))
    };
    let some = u.journeys.iter().enumerate().filter(|(_, x)| x.person % every == every / 2 && x.from != x.to);
    some.map(|(j, x)| {
        let ([a, b], [c, d]) = (place(x.from), place(x.to));
        let (before, after) = (made(usual, j), made(now, j));
        if before == after {
            json!([x.person / every, a, b, c, d, before])
        } else {
            json!([x.person / every, a, b, c, d, before, after])
        }
    })
    .collect()
}

/// Who goes through which stations, by the hour of leaving, as `city-cli metro` reads it.
fn metro_demand(u: &Usual, day: &Day, cost: &[Costs]) -> String {
    let mut n = std::collections::BTreeMap::new();
    for (j, cost) in cost.iter().enumerate() {
        if let (Some(end), Some((a, b))) = (day.end[j], by_metro(cost, day.way[j])) {
            if a != b {
                *n.entry(((end / 3600).clamp(5, 25), a, b)).or_insert(0) += u.sample;
            }
        }
    }
    let names = &u.ground.modes.transit.metro_stations;
    let mut out = String::from("exit_hour,origin,destination,riders,estimated\n");
    for ((h, a, b), n) in n {
        out += &format!("{h},{},{},{n},1\n", names[a as usize], names[b as usize]);
    }
    out
}

/// Runs the scenarios one after the other from the same ordinary day and writes a file for each.
pub fn run(u: &Usual, all: &[Scenario], days: usize, out: &str, step: &dyn Fn(&str)) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{out}: {e}"))?;
    let write =
        |name: String, text: String| std::fs::write(format!("{out}/{name}"), text).map_err(|e| format!("{out}/{name}: {e}"));
    let mut same: Option<Day> = None;
    let last = LAST.min(days / 2);
    for s in all {
        step(&format!("== {}", s.id));
        let c = change(u, &s.event)?;
        let mut found = serde_json::Map::new();
        for r in &s.responses {
            let reopened = match (&s.event, r) {
                (Event::RailClosure { to, .. } | Event::StationClosure { to, .. }, Response::FirstDay) => {
                    Some((minute(to)? * 60, &[2][..]))
                }
                (Event::RoadClosure { to, .. }, Response::FirstDay) => Some((minute(to)? * 60, &[3, 4][..])),
                _ => None,
            };
            // Closed until the end of the day: there is no reopening to look at.
            let reopened = reopened.filter(|r| r.0 < 24 * 3600);
            let (name, usual, now) = match r {
                Response::FirstDay => {
                    let now = match s.event {
                        Event::RoadClosure { .. } => repeat(u, &c, 1, 1, step)?,
                        // The first round goes as planned before the rain; the second is what is shown.
                        Event::Rain { .. } => repeat(u, &c, 2, 1, step)?,
                        _ => stranded(u, &c),
                    };
                    ("first_day", u.day, now)
                }
                Response::Adapted => {
                    if same.is_none() {
                        step("== the city as it was, for as many days");
                        let day = repeat(u, &nothing(u), days, last, step)?;
                        write("same.od.csv".into(), metro_demand(u, &day, u.cost))?;
                        same = Some(day);
                    }
                    let now = repeat(u, &c, days, last, step)?;
                    ("adapted", same.as_ref().expect("just made"), now)
                }
            };
            let mut found_now = compare(u, usual, &now, &c.journeys, reopened);
            found_now["dots"] = dots(u, usual, &now);
            write(format!("{}.{name}.od.csv", s.id), metro_demand(u, &now, &c.cost))?;
            found.insert(name.into(), found_now);
        }
        let zones = &u.ground.modes.zones;
        let report = json!({"id": s.id, "seed": u.seed, "each_stands_for": u.sample, "days": days, "zones": zones, "ages": AGES, "kinds": KINDS, "responses": found});
        write(format!("{}.json", s.id), report.to_string())?;
    }
    write("usual.od.csv".into(), metro_demand(u, u.day, u.cost))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EAST: usize = 11;

    /// Two districts of streets every 500 m, joined by two bridges, a metro line and a bus. All made up.
    fn town(folder: &std::path::Path) {
        let point = |x: usize, y: usize| y * EAST + x;
        let lonlat = |x: usize, y: usize| (121.5 + x as f64 * 500.0 / 100_900.0, 25.0 + y as f64 * 500.0 / 110_900.0);
        let points: Vec<_> =
            (0..5).flat_map(|y| (0..EAST).map(move |x| (x, y))).map(|(x, y)| (lonlat(x, y).0, lonlat(x, y).1, 0)).collect();
        let mut roads = Vec::new();
        for y in 0..5 {
            for x in 0..EAST {
                // The river lies between columns 5 and 6; rows 1 and 3 have bridges.
                if x + 1 < EAST && (x != 5 || y == 1 || y == 3) {
                    let name = if x == 5 && y == 1 { 0 } else { -1 };
                    roads.push(json!([point(x, y), point(x + 1, y), 5000, 0, name, 0, [3, 50, 3], [3, 50, 3], []]));
                }
                if y + 1 < 5 {
                    roads.push(json!([point(x, y), point(x, y + 1), 5000, 0, -1, 0, [1, 40, 3], [1, 40, 3], []]));
                }
            }
        }
        let zone = |name: &str, from: usize| {
            let at = |dx: usize, y: usize| point(from + dx, y);
            json!({
                "name": name, "people": [400, 600, 300, 300, 400, 300, 1500, 1600, 1600, 1400, 1600],
                "students": [0, 600, 300, 300, 300, 100, 0, 0, 0, 0, 0], "workers": [0, 0, 0, 0, 0, 100, 1200, 1300, 1200, 700, 100],
                "households": [40, 25, 18, 12, 5], "villages": [[3, [at(0, 0), at(1, 2), at(2, 4)]], [1, [at(3, 1), at(4, 3)]]],
                "work_to": if from == 0 { [30, 70] } else { [40, 60] }, "school_to": [[1, 1], [1, 1], [1, 1], [1, 1]],
                "schools": [[[at(1, 0), 1]], [[at(2, 0), 1]], [[at(3, 0), 1]], [[at(4, 0), 1]]],
                "work": [[at(2, 2), 3], [at(3, 2), 1]], "shop": [[at(1, 1), 1]], "leisure": [[at(4, 4), 1]], "errand": [[at(0, 3), 1]],
            })
        };
        let hours = |on: &[(usize, u64)]| (0..24).map(|h| on.iter().find(|o| o.0 == h).map_or(0, |o| o.1)).collect::<Vec<u64>>();
        let zones = json!({
            "zones": [zone("臺北市甲區", 0), zone("新北市乙區", 6)], "outside": [], "at_work_percent": 90,
            "arrive_work": hours(&[(7, 1), (8, 3)]), "leave_work": hours(&[(17, 3), (19, 1)]),
            "night": [10000, 10000], "day": [[1, 1], [1, 1]], "morning": [[1, 1], [1, 1]], "afternoon": [[1, 1], [1, 1]],
        });
        // Stations in row 2; the bus goes the same way one row farther north, over the bridge.
        let stations = [1, 4, 7, 9];
        let stops: Vec<_> = stations.iter().map(|&x| lonlat(x, 2)).chain((0..EAST).step_by(2).map(|x| lonlat(x, 3))).collect();
        let bus: Vec<usize> = (4..stops.len()).collect();
        let line = |line: &str, route: &str, stops: Vec<usize>, seconds: u32, headway: u32| json!({"line": line, "route": route, "stops": stops, "seconds": vec![vec![seconds; stops.len() - 1]; 5], "headway": vec![headway; 5]});
        let ridden = json!({"rides": 100, "by_hour": vec![4; 24], "by_half_km": vec![8; 13], "median_straight_m_per_s": 2.5});
        let survey = json!({"commute_minutes": [1, 1, 1, 1, 1, 1, 1], "metro": 150, "bus": 120, "walk": 180, "bike": 40, "motorcycle": 300, "car": 200});
        let bike = |x: usize| (format!("站{x}"), lonlat(x, 2).0, lonlat(x, 2).1, 30, 15, "TPE");
        let modes = json!({
            "periods": [[300, 420], [420, 570], [570, 1020], [1020, 1170], [1170, 1560]], "zones": ["臺北市甲區", "新北市乙區"],
            "cars": [2500, 2500], "motorcycles": [4000, 4000], "bikes": [bike(1), bike(3), bike(7), bike(9)],
            "rides": {"calibrate": ridden, "validate": ridden}, "surveys": {"臺北市": survey, "新北市": survey},
            "transit": {"stops": stops, "metro_stations": ["一", "二", "三", "四"], "transfers": [], "patterns": [
                line("M", "", vec![0, 1, 2, 3], 120, 300), line("M", "", vec![3, 2, 1, 0], 120, 300),
                line("", "1", bus.clone(), 150, 900), line("", "1", bus.into_iter().rev().collect(), 150, 900)]},
        });
        let roads = json!({"classes": [["primary", 900]], "names": ["一號橋"], "points": points, "roads": roads});
        for (name, what) in [("zones", zones), ("roads", roads), ("modes", modes)] {
            std::fs::write(folder.join(format!("{name}.json")), what.to_string()).unwrap();
        }
    }

    /// Across the bridge without a bus so far.
    fn new_bus(seconds: u32, headway_min: u32) -> Value {
        let stops: Vec<_> =
            (0..EAST).step_by(2).map(|x| (121.5 + x as f64 * 500.0 / 100_900.0, 25.0 + 500.0 / 110_900.0)).collect();
        let legs = vec![vec![seconds; stops.len() - 1]; 5];
        json!({"type": "new_bus", "stops": stops, "headway_min": headway_min, "out": legs, "back": legs})
    }

    /// Runs scenarios in the made-up town and returns their files by name.
    fn run_all(name: &str, events: &[(&str, Value, &[&str])]) -> std::collections::BTreeMap<String, String> {
        let folder = std::env::temp_dir().join(format!("parallel-taipei-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        town(&folder);
        let path = |n: &str| folder.join(n).to_str().unwrap().to_string();
        let mut files = Vec::new();
        for (id, event, responses) in events {
            let s = json!({"id": id, "name": id, "group": "", "trust": "", "base": "weekday_v1", "event": event, "responses": responses, "notes": []});
            std::fs::write(folder.join(format!("s_{id}.json")), s.to_string()).unwrap();
            files.push(path(&format!("s_{id}.json")));
        }
        let args = [path("zones.json"), path("roads.json"), path("modes.json")].into_iter();
        let options = ["--sample", "5", "--learn", "12", "--days", "6", "--scenarios", &files.join(","), "--out", &path("out")]
            .map(String::from);
        let new: Vec<_> = events.iter().filter(|e| e.1["type"] == "new_bus").map(|e| path(&format!("s_{}.json", e.0))).collect();
        let both = [("--lite", path("town.bin")), ("--try", new.join(","))].map(|(k, v)| [k.to_string(), v]);
        let both = both.into_iter().filter(|_| !new.is_empty()).flatten();
        crate::day::run(&args.chain(options).chain(both).collect::<Vec<_>>()).unwrap();
        for file in &new {
            let town = city_lite::Town::unpack(&std::fs::read(path("town.bin")).unwrap()).unwrap();
            let v = crate::lite::quick(&town, file).unwrap();
            std::fs::write(folder.join(format!("out/{}.quick.json", v["id"].as_str().unwrap())), v.to_string()).unwrap();
        }
        let made = std::fs::read_dir(folder.join("out")).unwrap().map(|f| f.unwrap().path());
        let made =
            made.map(|p| (p.file_name().unwrap().to_str().unwrap().to_string(), std::fs::read_to_string(&p).unwrap())).collect();
        std::fs::remove_dir_all(&folder).unwrap();
        made
    }

    fn number(v: &Value) -> f64 {
        v.as_f64().unwrap()
    }

    const BOTH: &[&str] = &["first_day", "adapted"];
    const LATER: &[&str] = &["adapted"];

    #[test]
    fn better_buses_never_leave_less_to_choose_from() {
        let way = |minutes, metro, bus| Option_ { minutes, metro, bus };
        let costs = |best: Option_, only: Option_| {
            let mut options = [NONE; city_trips::WAYS];
            (options[Way::Transit as usize], options[Way::BusOnly as usize]) = (best, only);
            let mut seconds = [0; city_trips::WAYS];
            for w in [Way::Transit, Way::BusOnly].map(|w| w as usize).into_iter().filter(|w| options[*w] != NONE) {
                seconds[w] = options[w].minutes as u32 * 50;
            }
            Costs { options, seconds, waits: [(0, 0); 3], metro: [None; 2], bike: [None; 2], bike_after: 0, drives: [None; 2] }
        };
        let (w, t) = ([1.0, 1.0, 2.0, 0.5, 1.0, 1.0], Taste::default());
        let now = |old: &Costs, new: &Costs| {
            let mut c = old.clone();
            let other = renew_with_better_buses(&mut c, new, &w, &t);
            (c.options[Way::Transit as usize], c.options[Way::BusOnly as usize], other)
        };
        let (metro, bus) = (way(40.0, true, false), way(45.0, false, true));
        let old = costs(metro, bus);
        assert_eq!(now(&old, &old), (metro, bus, false));
        // Faster than the metro, but the metro still runs.
        let fast = way(38.0, false, true);
        assert_eq!(now(&old, &costs(fast, NONE)), (metro, fast, true));
        // A bus to the metro is little faster, and few like to change.
        let both = way(39.0, true, true);
        assert_eq!(now(&old, &costs(both, bus)), (metro, bus, false));
        let much_faster = way(5.0, true, true);
        assert_eq!(now(&old, &costs(much_faster, bus)), (much_faster, bus, true));
        // The old bus moves to the other place on the list; that is nothing new.
        assert_eq!(now(&costs(bus, NONE), &costs(both, bus)), (both, bus, true));
        // Walking by way of the new stop is no ride.
        assert_eq!(now(&old, &costs(NONE, NONE)), (metro, bus, false));
    }

    #[test]
    fn every_kind_of_change_does_what_it_says() {
        let close = |from: &str, to: &str| json!({"type": "rail_closure", "line": "M", "from": from, "to": to});
        let made = run_all(
            "all",
            &[
                ("night", close("03:00", "03:05"), BOTH),
                ("rail", close("07:00", "10:00"), BOTH),
                ("station", json!({"type": "station_closure", "station": "三", "from": "05:00", "to": "26:00"}), BOTH),
                ("bridge", json!({"type": "road_closure", "road": "一號橋", "from": "07:00", "to": "10:00"}), BOTH),
                (
                    "rain",
                    json!({"type": "rain", "outside_feels_percent": 150, "wet_minutes": 20, "road_speed_percent": 85, "road_capacity_percent": 90}),
                    &["first_day"],
                ),
                (
                    "wet",
                    json!({"type": "rain", "outside_feels_percent": 100, "wet_minutes": 20, "road_speed_percent": 100, "road_capacity_percent": 100}),
                    &["first_day"],
                ),
                ("buses", json!({"type": "bus_service", "route": "1", "times": 3}), LATER),
                ("lane", json!({"type": "bus_lane", "route": "1"}), LATER),
                ("home", json!({"type": "stay_home", "percent_of_workers": 50}), LATER),
                ("later", json!({"type": "start_later", "percent_of_workers": 50, "minutes": 60}), LATER),
                ("cars", json!({"type": "everybody_drives"}), LATER),
                ("transit", json!({"type": "motorcycles_to_transit"}), LATER),
                ("new", new_bus(150, 4), LATER),
                ("slow", new_bus(30_000, 4), LATER),
            ],
        );
        let of = |id: &str, response: &str| {
            serde_json::from_str::<Value>(&made[&format!("{id}.json")]).unwrap()["responses"][response].clone()
        };
        let kind = |v: &Value, k: &str| number(&v["by_kind"][k]);

        for (id, responses) in [
            ("night", BOTH),
            ("rail", BOTH),
            ("station", BOTH),
            ("bridge", BOTH),
            ("rain", &["first_day"][..]),
            ("home", LATER),
            ("cars", LATER),
        ] {
            for r in responses {
                let x = of(id, r);
                let all = |v: &Value| ["trips", "unfinished", "no_way", "called_off"].iter().map(|k| number(&v[*k])).sum::<f64>();
                assert_eq!(all(&x["before"]), all(&x["after"]), "nobody vanishes: {id} {r}");
            }
        }
        for r in BOTH {
            let x = of("night", r);
            assert_eq!(x["before"], x["after"], "closed when nobody travels: {r}");
            assert_eq!((number(&x["difference"]), number(&x["longer_by_5_percent"])), (0.0, 0.0));
        }

        let rail = of("rail", "first_day");
        assert!(number(&rail["difference"]) > 0.1, "{rail}");
        assert_eq!(kind(&rail["before"], "car"), kind(&rail["after"], "car"), "who came without a car has none");
        for k in [0, 1, 3, 4] {
            assert_eq!(rail["kinds"][k][1], rail["kinds"][k][2], "only people on the line notice");
        }
        assert!(number(&rail["after"]["on_time_percent"]) < number(&rail["before"]["on_time_percent"]));
        let settled = of("rail", "adapted");
        assert!(number(&settled["after"]["on_time_percent"]) > number(&rail["after"]["on_time_percent"]), "they set out earlier");
        assert!(kind(&settled["after"], "transit") < kind(&settled["before"], "transit"));
        assert!(number(&of("station", "first_day")["difference"]) > 0.0);

        let bridge = of("bridge", "first_day");
        assert!(number(&bridge["difference"]) > 0.0 && number(&of("bridge", "adapted")["difference"]) > 0.0);
        assert_eq!(bridge["kinds"][2][1], bridge["kinds"][2][2], "the metro does not use the bridge");
        assert!(bridge["recovery_min"].is_u64());

        let rain = of("rain", "first_day");
        let outside = |v: &Value| kind(v, "walk") + kind(v, "bike") + kind(v, "motorcycle");
        assert!(outside(&rain["after"]) < 0.95 * outside(&rain["before"]));
        let wet = of("wet", "first_day");
        for k in ["bike", "motorcycle"] {
            assert!(kind(&wet["after"], k) < 0.8 * kind(&wet["before"], k), "getting wet alone keeps people off a {k}");
        }
        assert!(
            kind(&rain["after"], "motorcycle") < 0.95 * kind(&rain["before"], "motorcycle"),
            "nobody flees the rain onto a motorcycle"
        );

        let buses = of("buses", "adapted");
        assert!(number(&buses["after"]["wait"]) < number(&buses["before"]["wait"]));
        assert!(kind(&buses["after"], "transit") > kind(&buses["before"], "transit"));

        let riders = |id: &str, by: &str| {
            let v: Value = serde_json::from_str(&made[&format!("{id}.{by}.json")]).unwrap();
            number(&v["riders"])
        };
        for v in ["quick", "try"].map(|by| serde_json::from_str::<Value>(&made[&format!("new.{by}.json")]).unwrap()) {
            let cars = v.get("instead").map_or_else(|| number(&v["fewer_by_vehicle"]), |i| number(&i[0]));
            assert!(cars > 0.0, "a new bus does not make people drive: {v}");
        }
        let both = |id: &str| (riders(id, "quick"), riders(id, "try"));
        let new = of("new", "adapted");
        assert!(kind(&new["after"], "transit") > kind(&new["before"], "transit") * 1.05);
        let slow = of("slow", "adapted");
        // Those who look at it once draw their way again, so a few differ.
        let more = kind(&slow["after"], "transit") / kind(&slow["before"], "transit");
        assert!((0.98..1.02).contains(&more), "nobody takes a bus slower than walking: {more}");

        // Both models of the same bus, without the days that follow.
        let (quick, full) = both("new");
        assert!(full > 500.0 && (0.6..1.6).contains(&(quick / full)), "{quick} against {full}");
        assert_eq!(riders("slow", "try"), 0.0);

        let home = of("home", "adapted");
        let part = number(&home["after"]["called_off"]) / number(&home["before"]["trips"]);
        assert!((0.1..0.5).contains(&part), "{part}");
        assert_eq!(number(&of("later", "adapted")["after"]["called_off"]), 0.0);

        let cars = &of("cars", "adapted")["after"];
        assert_eq!(["bike", "transit", "motorcycle"].map(|k| kind(cars, k)), [0.0; 3]);
        let transit = of("transit", "adapted");
        assert_eq!(kind(&transit["after"], "motorcycle"), 0.0);
        assert!(kind(&transit["after"], "transit") > kind(&transit["before"], "transit"));
    }

    #[test]
    fn the_same_run_twice_gives_the_same_files() {
        let event = [("bridge", json!({"type": "road_closure", "road": "一號橋", "from": "07:00", "to": "10:00"}), BOTH)];
        assert_eq!(run_all("once", &event), run_all("twice", &event));
    }

    #[test]
    fn hours_of_walking_are_no_way_to_go() {
        let all = [0, 1, 2].map(|person| Journey { person, from: 0, to: 1, at: 600, to_be_there: false });
        let x = &all[0];
        let mut day = Day::new(3);
        day.days = 1;
        day.put(0, x, Way::Walk, 0, Some(HOPELESS_S), (0, 0));
        day.put(1, x, Way::Walk, 0, Some(HOPELESS_S + 1), (0, 0));
        day.put(2, x, Way::Car, 0, Some(HOPELESS_S + 1), (0, 0));
        assert_eq!([0, 1, 2].map(|j| day.minutes(j).is_some()), [true, false, true], "a long drive is a long drive");
        let one = summary(&day, &all, 10);
        assert_eq!([&one["trips"], &one["no_way"], &one["unfinished"], &one["by_kind"]["walk"]], [20, 10, 0, 10]);
        day.instead(1, x, Way::Walk, 0, Some(60), (0, 0));
        assert_eq!(summary(&day, &all, 10)["no_way"], 0);
    }

    #[test]
    fn trains_pass_a_closed_station() {
        let line = Line {
            line: "M".into(),
            route: String::new(),
            stops: vec![5, 6, 7],
            seconds: vec![vec![60, 90]],
            headway: vec![300],
        };
        let get = |s| passing(&line, s).map(|l| (l.stops, l.seconds[0].clone()));
        assert_eq!(get(6), Some((vec![5, 7], vec![150])));
        assert_eq!(get(5), Some((vec![6, 7], vec![90])));
        assert_eq!(get(7), Some((vec![5, 6], vec![60])));
        assert_eq!(get(8), Some((vec![5, 6, 7], vec![60, 90])));
        assert!(passing(&Line { stops: vec![5, 6], seconds: vec![vec![60]], ..line }, 5).is_none());
    }

    #[test]
    fn back_to_normal_means_staying_there() {
        let usual = vec![1000; SLOTS];
        let mut now = usual.clone();
        now[40..60].fill(1500);
        now[62] = 1500;
        assert_eq!(recovery(&usual, &now, DAWN_S + 50 * SLOT_S), Some(13 * 5), "one more slot is off after two good ones");
        assert_eq!(recovery(&usual, &now, DAWN_S + 70 * SLOT_S), Some(0));
        now[40..].fill(1500);
        assert_eq!(recovery(&usual, &now, DAWN_S + 50 * SLOT_S), None);
    }

    #[test]
    fn the_files_can_be_read_and_wrong_ones_are_refused() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios");
        let mut n = 0;
        for f in std::fs::read_dir(folder).unwrap() {
            let path = f.unwrap().path();
            let s = read(path.to_str().unwrap()).unwrap();
            assert_eq!(path.file_stem().unwrap().to_str(), Some(s.id.as_str()));
            n += 1;
        }
        assert_eq!(n, 10);
        assert!(
            serde_json::from_str::<Event>(r#"{"type": "rail_closure", "line": "BL", "from": "7", "to": "9", "why": 1}"#).is_err()
        );
        assert!(serde_json::from_str::<Event>(r#"{"type": "earthquake"}"#).is_err());
    }
}
