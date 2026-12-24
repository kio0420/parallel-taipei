//! Loads the road network of `pipeline/roads/road_network.py` and drives random trips on it.
//! The trips only show that the network works; real ones come with T12 and T13.

use city_core::{simulate, Kind, Link, Mode, Network, Traffic, Trip};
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
struct File {
    /// Name, and vehicles per lane and hour.
    classes: Vec<(String, u64)>,
    points: Vec<(f64, f64, u8)>,
    roads: Vec<Road>,
}

fn links(file: &File) -> Result<Vec<Link>, String> {
    let mut out = Vec::new();
    for (a, b, length, class, _, _, along, against, _) in &file.roads {
        let per_lane = file.classes.get(*class).ok_or(format!("no class {class}"))?.1;
        for (from, to, side) in [(*a, *b, along), (*b, *a, against)] {
            if let MaybeSide::Open((lanes, kmh, who)) = *side {
                out.push(Link {
                    from,
                    to,
                    length_mm: length * 100,
                    speed_mm_s: (kmh * 1_000_000).div_ceil(3600),
                    per_hour: per_lane * lanes,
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

/// `city-cli roads NETWORK.json TRIPS SEED`: random trips spread over one hour.
pub fn run(args: &[String]) -> Result<(), String> {
    let [path, trips, seed] = args else { return Err("usage: city-cli roads NETWORK.json TRIPS SEED".into()) };
    let number = |v: &String| v.parse::<u64>().map_err(|_| format!("{v} is not a whole number"));
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let file: File = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let links = links(&file)?;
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
