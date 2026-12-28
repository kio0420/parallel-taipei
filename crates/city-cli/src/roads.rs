//! Loads the road network of `pipeline/roads/road_network.py` and drives random trips on it.
//! The trips only show that the network works; real ones come from `city-cli day`.

use city_core::{simulate, Closure, Kind, Link, Mode, Network, Traffic, Trip};
use serde::Deserialize;
use serde_json::json;

use crate::Random;

/// Lanes, km/h, who may use it: 1 cars, 2 motorcycles, 3 both.
type Side = (u64, u64, u8);

#[derive(Deserialize)]
#[serde(untagged)]
enum MaybeSide {
    Open(Side),
    Closed(u8),
}

/// From, to, length in 10 cm, class, name, bridge and tunnel, along, against, shape.
type Road = (usize, usize, u64, usize, i64, u8, MaybeSide, MaybeSide, Vec<i64>);

#[derive(Deserialize)]
pub struct File {
    /// Name, and vehicles per lane and hour.
    classes: Vec<(String, u64)>,
    #[serde(default)]
    names: Vec<String>,
    pub points: Vec<(f64, f64, u8)>,
    roads: Vec<Road>,
}

/// What the map does not say about roads.
#[derive(Clone, Copy, Debug)]
pub struct Wear {
    /// Mean seconds lost at a traffic signal, waiting and starting again. Also at night.
    pub signal_s: u64,
    /// Percent of the vehicles per hour of the road class.
    pub capacity_percent: u64,
}

/// Fitted to bus times between stops, see docs/VALIDATION.md (T15).
impl Default for Wear {
    fn default() -> Self {
        Wear { signal_s: 20, capacity_percent: 125 }
    }
}

/// Roads a new bus may take: from expressways without tolls down to lanes with a name, but not alleys (A72).
const FOR_BUSES: [&str; 9] = [
    "trunk",
    "trunk_link",
    "primary",
    "primary_link",
    "secondary",
    "secondary_link",
    "tertiary",
    "tertiary_link",
    "unclassified",
];

/// For each of `links`, whether it is on such a road.
pub fn for_buses(file: &File) -> Vec<bool> {
    let open = |side: &MaybeSide| matches!(side, MaybeSide::Open(_));
    let each = |r: &Road| {
        let good = file.classes.get(r.3).is_some_and(|c| FOR_BUSES.contains(&c.0.as_str()));
        std::iter::repeat_n(good, usize::from(open(&r.6)) + usize::from(open(&r.7)))
    };
    file.roads.iter().flat_map(each).collect()
}

/// A junction of wide roads is several points on the map, with signals at each. The short links
/// between them belong to the same stop.
const INSIDE_JUNCTION_MM: u64 = 40_000;

/// One link for each direction in which somebody may drive, in the order of the file.
pub fn links(file: &File, wear: Wear) -> Result<Vec<Link>, String> {
    let mut out = Vec::new();
    for (a, b, length, class, _, _, along, against, _) in &file.roads {
        let per_lane = file.classes.get(*class).ok_or(format!("no class {class}"))?.1;
        for (from, to, side) in [(*a, *b, along), (*b, *a, against)] {
            if let MaybeSide::Open((lanes, kmh, who)) = *side {
                let length_mm = length * 100;
                let signal = length_mm >= INSIDE_JUNCTION_MM && file.points.get(to).is_some_and(|p| p.2 > 0);
                // The delay is spread over the link: length / (length / speed + delay).
                let delay = if signal { wear.signal_s } else { 0 };
                let speed = kmh * 1_000_000;
                out.push(Link {
                    from,
                    to,
                    length_mm,
                    speed_mm_s: (length_mm * speed).div_ceil(length_mm * 3600 + delay * speed).max(1),
                    per_hour: (per_lane * lanes * wear.capacity_percent / 100).max(1),
                    lanes,
                    cars: who & 1 > 0,
                    motorcycles: who & 2 > 0,
                });
            } else if matches!(*side, MaybeSide::Closed(n) if n != 0) {
                return Err(format!("road {a}-{b}: cannot read a direction"));
            }
        }
    }
    Ok(out)
}

/// Closes every link of a road, for example `忠孝橋@07:00-22:00`.
pub fn closing(file: &File, what: &str) -> Result<Vec<Closure>, String> {
    let bad = || format!("{what}: expected ROAD@HH:MM-HH:MM");
    let minutes = |t: &str| {
        let (h, m) = t.split_once(':')?;
        let (h, m) = (h.parse::<u64>().ok()?, m.parse::<u64>().ok()?);
        (h < 48 && m < 60).then_some(h * 60 + m)
    };
    let (name, times) = what.split_once('@').ok_or_else(bad)?;
    let (from, until) = times.split_once('-').and_then(|(a, b)| Some((minutes(a)?, minutes(b)?))).ok_or_else(bad)?;
    let number = file.names.iter().position(|n| n == name).ok_or(format!("no road called {name}"))? as i64;
    if from >= until {
        return Err(bad());
    }
    let mut out = Vec::new();
    let mut link = 0;
    for road in &file.roads {
        for side in [&road.6, &road.7] {
            if matches!(side, MaybeSide::Open(_)) {
                if road.4 == number {
                    out.push(Closure { link, from: from * 60_000, until: until * 60_000 });
                }
                link += 1;
            }
        }
    }
    Ok(out)
}

pub fn read(path: &str) -> Result<File, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// Where people may walk: both ways along every road that is not for fast traffic only. Every
/// vehicle type is let in, so that the same search works; speeds are those of a walker.
/// There is no data on pavements, footpaths or roads closed to people on foot (A50).
pub fn footways(file: &File) -> Result<Vec<Link>, String> {
    const FAST: [&str; 4] = ["motorway", "motorway_link", "trunk", "trunk_link"];
    let mut out = Vec::new();
    for (a, b, length, class, ..) in &file.roads {
        if FAST.contains(&file.classes.get(*class).ok_or(format!("no class {class}"))?.0.as_str()) {
            continue;
        }
        for (from, to) in [(*a, *b), (*b, *a)] {
            let length_mm = length * 100;
            out.push(Link { from, to, length_mm, speed_mm_s: 1_200, per_hour: 1, lanes: 1, cars: true, motorcycles: true });
        }
    }
    Ok(out)
}

/// `city-cli roads NETWORK.json TRIPS SEED`: random trips spread over one hour.
pub fn run(args: &[String]) -> Result<(), String> {
    let [path, trips, seed] = args else { return Err("usage: city-cli roads NETWORK.json TRIPS SEED".into()) };
    let number = |v: &String| v.parse::<u64>().map_err(|_| format!("{v} is not a whole number"));
    let file = read(path)?;
    let links = links(&file, Wear::default())?;
    let net = Network::new(file.points.len(), links)?;
    let mut random = Random(number(seed)?);
    let mut some = |mode: Mode| loop {
        let l = random.below(net.links().len() as u64) as usize;
        if net.links()[l].allows(mode) {
            return (l, random.below(3_600_000));
        }
    };
    let all: Vec<Trip> = (0..number(trips)?)
        .map(|i| {
            let mode = if i % 2 == 0 { Mode::Car } else { Mode::Motorcycle };
            let ((origin, depart), (dest, _)) = (some(mode), some(mode));
            Trip { depart, mode, origin, dest }
        })
        .collect();
    let out = simulate(&net, &all, &[], Traffic::default())?;
    let count = |kind: Kind| out.records.iter().filter(|r| r.kind == kind).count();
    let time: u64 = out.records.iter().filter(|r| r.kind == Kind::Arrive).map(|r| r.time - all[r.vehicle].depart).sum();
    let report = json!({
        "points": file.points.len(),
        "links": net.links().len(),
        "trips": all.len(),
        "arrived": count(Kind::Arrive),
        "no_way": count(Kind::NoRoute),
        "mean_trip_min": time / 60_000 / (count(Kind::Arrive) as u64).max(1),
        "circles_freed": out.circles_freed,
    });
    println!("{}", serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?);
    if count(Kind::Arrive) < all.len() {
        return Err("somebody could not get there, so the network is not in one piece".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signals_cost_time_but_only_once_at_a_wide_junction() {
        let file: File = serde_json::from_str(
            r#"{"classes": [["primary", 1500]], "points": [[121.5, 25.0, 0], [121.6, 25.0, 1], [121.7, 25.0, 1]],
                "roads": [[0, 1, 5000, 0, -1, 0, [2, 36, 3], [2, 36, 3], []], [1, 2, 200, 0, -1, 0, [2, 36, 3], 0, []]]}"#,
        )
        .unwrap();
        let took = |signal_s| {
            let all = links(&file, Wear { signal_s, capacity_percent: 80 }).unwrap();
            all.iter().map(|l| ((l.free_flow() + 500) / 1000, l.per_hour)).collect::<Vec<_>>()
        };
        assert_eq!(took(0), [(50, 2400), (50, 2400), (2, 2400)]);
        assert_eq!(took(15), [(65, 2400), (50, 2400), (2, 2400)], "towards the signal, not away from it");
    }

    #[test]
    fn people_walk_both_ways_but_never_on_fast_roads() {
        let file: File = serde_json::from_str(
            r#"{"classes": [["motorway", 2000], ["trunk_link", 1500], ["residential", 600]], "names": ["橋"], "points": [[121.5, 25.0, 0], [121.6, 25.0, 0]],
                "roads": [[0, 1, 500, 0, -1, 0, [2, 90, 1], 0, []], [0, 1, 400, 1, -1, 0, [1, 40, 1], 0, []], [0, 1, 300, 2, 0, 0, [1, 30, 3], 0, []]]}"#,
        )
        .unwrap();
        let got: Vec<_> = footways(&file).unwrap().iter().map(|l| (l.from, l.to, l.length_mm)).collect();
        assert_eq!(got, [(0, 1, 30_000), (1, 0, 30_000)]);
        assert_eq!(links(&file, Wear::default()).unwrap().len(), 3, "vehicles may only go along, not against");
        let closed = closing(&file, "橋@07:30-22:00").unwrap();
        assert_eq!(closed.iter().map(|c| (c.link, c.from, c.until)).collect::<Vec<_>>(), [(2, 27_000_000, 79_200_000)]);
        for bad in ["橋", "河@07:00-08:00", "橋@08:00-07:00", "橋@7-8"] {
            assert!(closing(&file, bad).is_err(), "{bad}");
        }
    }
}
