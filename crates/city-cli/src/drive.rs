//! `city-cli drive`: all cars and motorcycles of the day on the roads at once.

use city_core::{simulate_routes, Guide, Kind as Mark, LinkId, Mode, Network, Search, Traffic, Trip};
use city_trips::metres;
use serde_json::json;

use crate::day::spot;
use crate::roads;

struct Driver {
    mode: Mode,
    from: usize,
    to: usize,
    start_s: u32,
}

/// Does `work` for every item on a few threads and returns the results in order.
pub fn shared<T: Send, S>(items: usize, tools: impl Fn() -> S + Sync, work: impl Fn(usize, &mut S) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut parts: Vec<(usize, T)> = std::thread::scope(|s| {
        let run = || {
            let mut t = tools();
            let mut out = Vec::new();
            loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= items {
                    return out;
                }
                out.push((i, work(i, &mut t)));
            }
        };
        let all: Vec<_> = (0..threads).map(|_| s.spawn(run)).collect();
        all.into_iter().flat_map(|h| h.join().expect("a worker failed")).collect()
    });
    parts.sort_by_key(|p| p.0);
    parts.into_iter().map(|p| p.1).collect()
}

/// Rounds in which drivers pick their road; each round sees the traffic of those before.
const ROUNDS: usize = 10;

/// A road for every driver. If all took the shortest one, a few streets would get many times the
/// vehicles they can carry. So drivers choose in groups, and roads get slower as they fill up:
/// 15% at capacity, and with the fourth power beyond (the usual BPR curve).
fn spread_out(net: &Network, guides: &[Guide], drivers: &[Driver], traffic: Traffic) -> Vec<Option<Vec<LinkId>>> {
    const PART: usize = 500;
    const HOURS: usize = 30;
    let links = net.links();
    // Cars an hour, a motorcycle counting for less, by link and hour.
    let mut volume = vec![0u32; links.len() * HOURS];
    let mut out: Vec<Option<Vec<LinkId>>> = vec![None; drivers.len()];
    for round in 0..ROUNDS {
        let slow: Vec<u32> = (0..volume.len())
            .map(|i| {
                let l = &links[i / HOURS];
                let full = f64::from(volume[i]) / 100.0 / l.per_hour as f64;
                (l.free_flow() as f64 * (1.0 + 0.15 * (full * full * full * full).min(200.0))) as u32
            })
            .collect();
        let mine: Vec<usize> = (round..drivers.len()).step_by(ROUNDS).collect();
        let found = shared(
            mine.len().div_ceil(PART),
            || Search::new(net),
            |i, search| {
                let part = mine[i * PART..].iter().take(PART);
                part.map(|&d| {
                    let x = &drivers[d];
                    let hour = (x.start_s as usize / 3600).min(HOURS - 1);
                    let time = |l: LinkId| u64::from(slow[l * HOURS + hour]);
                    search.fastest(net, &guides[usize::from(x.mode == Mode::Motorcycle)], x.from, x.to, time).map(|w| w.1)
                })
                .collect::<Vec<_>>()
            },
        );
        for (&d, way) in mine.iter().zip(found.into_iter().flatten()) {
            let share = traffic.scale * if drivers[d].mode == Mode::Car { 100 } else { traffic.motorcycle_flow_percent };
            let start = u64::from(drivers[d].start_s) * 1000;
            let hour = (start as usize / 3_600_000).min(HOURS - 1);
            let mut at = start;
            for &l in way.iter().flatten() {
                volume[l * HOURS + (at as usize / 3_600_000).min(HOURS - 1)] += share as u32;
                at += u64::from(slow[l * HOURS + hour]);
            }
            out[d] = way;
        }
    }
    out
}

/// `city-cli drive ROADS.json TRIPS.csv`: the cars and motorcycles of `city-cli day` on the roads.
pub fn run(args: &[String]) -> Result<(), String> {
    let [roads_path, trips_path, options @ ..] = args else {
        return Err(
            "usage: city-cli drive ROADS.json TRIPS.csv [--sample N] [--motorcycle-space %] [--motorcycle-flow %] [--filter-m N]"
                .into(),
        );
    };
    let mut traffic = Traffic {
        scale: 10,
        motorcycle_space_percent: 25,
        motorcycle_flow_percent: 25,
        filter_mm: 50_000,
        squeeze: Some(10_000),
        credit_percent: 100,
    };
    for pair in options.chunks(2) {
        let [name, value] = pair else { return Err(format!("{}: needs a value", pair[0])) };
        let number = value.parse::<u64>().map_err(|_| format!("{name}: {value} is not a whole number"))?;
        match name.as_str() {
            "--sample" => traffic.scale = number,
            "--motorcycle-space" => traffic.motorcycle_space_percent = number,
            "--motorcycle-flow" => traffic.motorcycle_flow_percent = number,
            "--credit" => traffic.credit_percent = number,
            "--squeeze-s" => traffic.squeeze = Some(number * 1000).filter(|&t| t > 0),
            "--filter-m" => traffic.filter_mm = number * 1000,
            _ => return Err(format!("unknown option {name}")),
        }
    }
    let clock = std::time::Instant::now();
    let step = |what: &str| eprintln!("{:>6.1} s  {what}", clock.elapsed().as_secs_f64());
    let network = roads::read(roads_path)?;
    let net = Network::new(network.points.len(), roads::links(&network)?)?;
    let text = std::fs::read_to_string(trips_path).map_err(|e| format!("{trips_path}: {e}"))?;
    let mut drivers = Vec::new();
    for (n, line) in text.lines().enumerate().skip(1) {
        let bad = || format!("{trips_path}, line {}: cannot read {line}", n + 1);
        let f: Vec<&str> = line.split(',').collect();
        let [_, way, from, to, start, _] = f[..] else { return Err(bad()) };
        let mode = match way {
            "Car" => Mode::Car,
            "Motorcycle" => Mode::Motorcycle,
            _ => continue,
        };
        let point = |t: &str| t.parse::<usize>().ok().filter(|&p| p < net.nodes()).ok_or_else(bad);
        drivers.push(Driver { mode, from: point(from)?, to: point(to)?, start_s: start.parse().map_err(|_| bad())? });
    }
    let middle =
        (0..net.nodes()).min_by_key(|&i| metres(spot(network.points[i].0, network.points[i].1), (0, 0))).ok_or("no points")?;
    let guides = shared(2, || (), |i, ()| Guide::new(&net, [Mode::Car, Mode::Motorcycle][i], middle, 24));
    step("roads");
    let ways = spread_out(&net, &guides, &drivers, traffic);
    step("everybody has a way");
    let links = net.links();
    let no_way = ways.iter().filter(|w| w.is_none()).count();
    let (drivers, ways): (Vec<_>, Vec<Vec<LinkId>>) =
        drivers.into_iter().zip(ways).filter_map(|(d, w)| w.filter(|w| !w.is_empty()).map(|w| (d, w))).unzip();
    let free: Vec<u64> = ways.iter().map(|w| w.iter().map(|&l| links[l].free_flow()).sum()).collect();
    let trips: Vec<Trip> = drivers
        .iter()
        .zip(&ways)
        .map(|(d, w)| Trip { depart: u64::from(d.start_s) * 1000, mode: d.mode, origin: w[0], dest: w[w.len() - 1] })
        .collect();
    let routes = ways.into_iter().map(|w| w[1..].to_vec()).collect();
    // Hour of setting out: trips, empty-road time, real time, for cars and motorcycles.
    let mut hours = vec![[(0u64, 0u64, 0u64); 2]; 30];
    let mut entered = 0u64;
    let mut last = 0;
    let mut wrong_kind = 0u64;
    let (circles, squeezed) = simulate_routes(&net, &trips, Some(routes), &[], traffic, &mut |r| match r.kind {
        Mark::Enter(l) => {
            entered += 1;
            wrong_kind += u64::from(!links[l].allows(trips[r.vehicle].mode));
        }
        Mark::Arrive => {
            let t = &trips[r.vehicle];
            let h = &mut hours[(t.depart as usize / 3_600_000).min(29)][usize::from(t.mode == Mode::Motorcycle)];
            *h = (h.0 + 1, h.1 + free[r.vehicle], h.2 + r.time - t.depart);
            last = r.time;
        }
        _ => {}
    })?;
    let ratio = |k: usize, of: &dyn Fn(usize) -> bool| {
        let sum = hours.iter().enumerate().filter(|(h, _)| of(*h)).fold((0, 0), |s, (_, x)| (s.0 + x[k].1, s.1 + x[k].2));
        (sum.1 as f64 / sum.0.max(1) as f64 * 100.0).round() / 100.0
    };
    let arrived: u64 = hours.iter().map(|h| h[0].0 + h[1].0).sum();
    let report = json!({
        "cars": drivers.iter().filter(|d| d.mode == Mode::Car).count(),
        "motorcycles": drivers.iter().filter(|d| d.mode == Mode::Motorcycle).count(),
        "arrived": arrived, "no_way": no_way, "roads_driven": entered, "on_roads_closed_to_them": wrong_kind, "circles_freed": circles, "squeezed": squeezed,
        "last_arrival_h": (last as f64 / 360_000.0).round() / 10.0,
        "time_compared_with_empty_roads": {
            "cars": {"7_to_9": ratio(0, &|h| (7..9).contains(&h)), "10_to_16": ratio(0, &|h| (10..16).contains(&h)), "17_to_19": ratio(0, &|h| (17..19).contains(&h))},
            "motorcycles": {"7_to_9": ratio(1, &|h| (7..9).contains(&h)), "10_to_16": ratio(1, &|h| (10..16).contains(&h)), "17_to_19": ratio(1, &|h| (17..19).contains(&h))},
        },
    });
    step("driven");
    println!("{}", serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?);
    Ok(())
}
