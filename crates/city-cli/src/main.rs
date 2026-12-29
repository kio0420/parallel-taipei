//! Runs one weekday of the metro.
//!
//!     zcat data/city/metro/od_calibration.csv.gz | cargo run --release -p city-cli -- metro data/city/metro/network.json
//!
//! `city-cli roads NETWORK.json TRIPS SEED` drives random trips on the road network instead;
//! `city-cli people ZONES.json` makes the synthetic people and their plans for the day.
//!
//! Options: --seed N, --sample N (one passenger stands for N people), --gate-s N, --change-s N,
//! --capacity-percent N, --headway-percent N (0: shortest published, 100: longest), --close LINE_OR_STATION HH:MM HH:MM, --station-hours FILE, --legs FILE, --replay FILE (for the web page)
//!
//! With --streets FILE from pipeline/transit/bus_streets.py, people whose trip a closure spoils
//! also look at buses and walking: --bus-room N, --per-person-s N, --bother-min N, --extra-min N,
//! --patience-min N, --told-after-min N (people learn of a closed line this much later),
//! --people FILE (one line per spoiled trip), --everybody FILE (one line per trip, with and without the closure)

mod day;
mod drive;
mod lite;
mod network;
mod people;
mod replay;
mod roads;
mod scenario;
mod streets;

use std::io::{BufRead, Write};

use city_core::{simulate_rail, Closed, Ms, Passenger, PlatformId, Rail, RailClosure, Step};
use network::{build, Guesses, Metro};
use serde_json::json;

const HOUR: Ms = 3_600_000;
const MINUTE: Ms = 60_000;
const QUARTER: Ms = 15 * MINUTE;

struct Options {
    network: String,
    seed: u64,
    sample: usize,
    guesses: Guesses,
    close: Vec<(String, Ms, Ms)>,
    station_hours: Option<String>,
    legs: Option<String>,
    replay: Option<String>,
    streets: Option<String>,
    detour: streets::Guesses,
    told_after: Ms,
    people: Option<String>,
    everybody: Option<String>,
}

fn clock(text: &str) -> Result<Ms, String> {
    let bad = || format!("{text}: write a time as HH:MM");
    let (h, m) = text.split_once(':').ok_or_else(bad)?;
    Ok(h.parse::<Ms>().map_err(|_| bad())? * HOUR + m.parse::<Ms>().map_err(|_| bad())? * MINUTE)
}

fn options() -> Result<Options, String> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("metro") {
        return Err("usage: city-cli metro NETWORK.json [options] < od.csv".into());
    }
    let network = args.next().ok_or("which network file?")?;
    let guesses = Guesses { gate: 2 * MINUTE, change_cost: 2 * MINUTE, capacity_percent: 100, headway_percent: 50 };
    let mut o = Options {
        network,
        seed: 1,
        sample: 1,
        guesses,
        close: Vec::new(),
        station_hours: None,
        legs: None,
        replay: None,
        streets: None,
        detour: streets::Guesses::default(),
        told_after: 0,
        people: None,
        everybody: None,
    };
    while let Some(name) = args.next() {
        let mut next = || args.next().ok_or(format!("{name} needs a value"));
        let number = |v: String| v.parse::<u64>().map_err(|_| format!("{v} is not a whole number"));
        match name.as_str() {
            "--seed" => o.seed = number(next()?)?,
            "--sample" => o.sample = number(next()?)?.max(1) as usize,
            "--gate-s" => o.guesses.gate = number(next()?)? * 1000,
            "--change-s" => o.guesses.change_cost = number(next()?)? * 1000,
            "--capacity-percent" => o.guesses.capacity_percent = number(next()?)? as usize,
            "--headway-percent" => o.guesses.headway_percent = number(next()?)?.min(100),
            "--close" => o.close.push((next()?, clock(&next()?)?, clock(&next()?)?)),
            "--replay" => o.replay = Some(next()?),
            "--legs" => o.legs = Some(next()?),
            "--streets" => o.streets = Some(next()?),
            "--people" => o.people = Some(next()?),
            "--everybody" => o.everybody = Some(next()?),
            "--bus-room" => o.detour.room = number(next()?)? as usize,
            "--per-person-s" => o.detour.per_person = number(next()?)? * 1000,
            "--bother-min" => o.detour.bother = number(next()?)? * MINUTE,
            "--extra-min" => o.detour.extra = number(next()?)? * MINUTE,
            "--patience-min" => o.detour.patience = number(next()?)? * MINUTE,
            "--told-after-min" => o.told_after = number(next()?)? * MINUTE,
            "--station-hours" => o.station_hours = Some(next()?),
            _ => return Err(format!("unknown option {name}")),
        }
    }
    Ok(o)
}

/// SplitMix64: small, and the same on every machine.
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % n
    }
}

/// People per (exit hour, origin, destination) become passengers with a time of entering. The
/// data only has the hour of leaving, so the expected trip time is taken off a random time in it.
fn passengers(metro: &Metro, input: impl BufRead, o: &Options) -> Result<Vec<Passenger>, String> {
    let mut random = Random(o.seed);
    let one = 100 * o.sample as u64;
    // Carrying the remainder from row to row keeps the totals right after rounding.
    let mut carry = random.below(one);
    let mut known = std::collections::HashMap::new();
    let mut out = Vec::new();
    for (n, line) in input.lines().enumerate() {
        let line = line.map_err(|e| e.to_string())?;
        if n == 0 {
            if line != "exit_hour,origin,destination,riders,estimated" {
                return Err("unexpected columns".into());
            }
            continue;
        }
        let bad = || format!("line {}: cannot read {line}", n + 1);
        let f: Vec<&str> = line.split(',').collect();
        let [hour, a, b, riders, _] = f[..] else { return Err(bad()) };
        let hour: Ms = hour.parse().map_err(|_| bad())?;
        let (whole, part) = riders.split_once('.').unwrap_or((riders, ""));
        let hundredths: u64 = format!("{whole}{part:0<2}").parse().map_err(|_| bad())?;
        let (origin, dest) = (metro.station(a).ok_or_else(bad)?, metro.station(b).ok_or_else(bad)?);
        carry += hundredths;
        while carry >= one {
            carry -= one;
            let exit = hour * HOUR + random.below(HOUR);
            // Late at night the last useful train left some time ago: look further back.
            let trip = (2..16).find_map(|k| {
                let at = exit.saturating_sub(k * QUARTER) / QUARTER;
                known.entry((dest, at)).or_insert_with(|| metro.rail.expected(dest, at * QUARTER))[origin]
            });
            let trip = trip.ok_or(format!("no way from {a} to {b} in hour {hour}"))?;
            out.push(Passenger { enter: exit - trip.min(exit), origin, dest });
        }
    }
    out.sort_by_key(|p| p.enter);
    Ok(out)
}

/// No route of the metro calls twice at one platform.
fn stop_of(rail: &Rail, t: usize, p: PlatformId) -> usize {
    rail.routes()[rail.trains()[t].route].stops.iter().position(|&q| q == p).expect("the train calls there")
}

fn percentile(sorted: &[Ms], percent: usize) -> f64 {
    let at = sorted.len().saturating_sub(1) * percent / 100;
    sorted.get(at).map_or(0.0, |&t| t as f64 / 1000.0)
}

fn mean(v: &[Ms]) -> f64 {
    v.iter().sum::<Ms>() as f64 / v.len().max(1) as f64 / 1000.0
}

fn round(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn run() -> Result<(), String> {
    let o = options()?;
    if o.streets.is_none() && (o.people.is_some() || o.everybody.is_some()) || o.streets.is_some() && o.replay.is_some() {
        return Err("--people and --everybody need --streets, and --replay does not show the streets yet".into());
    }
    let text = std::fs::read_to_string(&o.network).map_err(|e| format!("{}: {e}", o.network))?;
    let file: network::File = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let mut metro = build(&file, o.guesses, o.sample)?;
    let mut closures = Vec::new();
    for (name, from, until) in &o.close {
        let line = metro.line(name).map(Closed::Line);
        let what = line.or_else(|| metro.station(name).map(Closed::Station)).ok_or(format!("no line or station {name}"))?;
        closures.push(RailClosure { what, from: *from, until: *until, told: from + o.told_after });
    }
    let people = passengers(&metro, std::io::stdin().lock(), &o)?;

    let stations = metro.stations.len();
    let mut follow = None;
    if let Some(path) = &o.streets {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        metro = streets::add(metro, serde_json::from_str(&text).map_err(|e| e.to_string())?, o.detour, o.sample)?;
        // The same people on the same day with nothing closed.
        let mut normal = streets::Follow::new(people.len());
        simulate_rail(&metro.rail, &people, &[], |r| normal.record(&metro.rail, &r))?;
        follow = Some((normal, streets::Follow::new(people.len())));
    }
    let metro = metro;
    let rail = &metro.rail;
    let hours = 30;
    let mut entered = vec![vec![0usize; hours]; stations];
    let mut left = vec![vec![0usize; hours]; stations];
    let mut gave_up_hour = vec![0usize; hours];
    let mut gave_up = vec![0usize; metro.stations.len()];
    let mut load = vec![0usize; rail.trains().len()];
    let mut fullest = load.clone();
    let route_of = |t: usize| &rail.routes()[rail.trains()[t].route];
    let mut legs: Vec<Vec<usize>> = (0..load.len()).map(|t| vec![0; route_of(t).run.len()]).collect();
    let mut boarded_at = vec![0; people.len()];
    // Buses count as one more line.
    let line_names: Vec<&str> = metro.lines.iter().map(String::as_str).chain(o.streets.as_ref().map(|_| "bus")).collect();
    let mut left_behind = vec![0usize; line_names.len()];
    let mut boarded = left_behind.clone();
    let mut since = vec![0; people.len()];
    let mut riding = vec![0; people.len()];
    let mut since_platform = vec![0; people.len()];
    let (mut waits, mut trips, mut changes) = (Vec::new(), Vec::new(), 0usize);
    let mut ever_left_behind = vec![false; people.len()];
    let line_of = |t: usize| route_of(t).line;
    let mut recorder = o.replay.as_ref().map(|_| replay::Recorder::new(&metro, &people, 600));
    simulate_rail(rail, &people, &closures, |r| {
        if let Some(recorder) = &mut recorder {
            recorder.record(&metro, &r);
        }
        if let Some((_, closed)) = &mut follow {
            closed.record(rail, &r);
        }
        let hour = ((r.time / HOUR) as usize).min(hours - 1);
        match r.step {
            Step::Enter(s) => entered[s][hour] += 1,
            Step::Wait(p) => {
                since[r.passenger] = r.time;
                since_platform[r.passenger] = p;
            }
            Step::Change(_) => changes += 1,
            Step::Board(t) => {
                waits.push(r.time - since[r.passenger]);
                riding[r.passenger] = t;
                if !rail.is_bus(rail.trains()[t].route) {
                    boarded_at[r.passenger] = stop_of(rail, t, since_platform[r.passenger]);
                }
                load[t] += 1;
                fullest[t] = fullest[t].max(load[t]);
                boarded[line_of(t)] += 1;
            }
            Step::LeftBehind(t) => {
                left_behind[line_of(t)] += 1;
                ever_left_behind[r.passenger] = true;
            }
            Step::Alight(p) => {
                let t = riding[r.passenger];
                load[t] -= 1;
                if rail.is_bus(rail.trains()[t].route) {
                    return;
                }
                legs[t][boarded_at[r.passenger]..stop_of(rail, t, p)].iter_mut().for_each(|n| *n += 1);
            }
            Step::Exit(s) => {
                left[s][hour] += 1;
                trips.push(r.time - people[r.passenger].enter);
            }
            Step::Disturbed(_) | Step::Hold(_) => {}
            Step::GiveUp(s) => {
                gave_up[s] += 1;
                gave_up_hour[hour] += o.sample;
            }
        }
    })?;
    waits.sort_unstable();
    trips.sort_unstable();
    let per_line: Vec<_> = (0..line_names.len())
        .map(|l| {
            let mine = || (0..fullest.len()).filter(|&t| line_of(t) == l);
            let fill = |t: usize| 100.0 * fullest[t] as f64 / rail.routes()[rail.trains()[t].route].capacity as f64;
            json!({
                "line": line_names[l],
                "trains": mine().count(),
                "boardings": boarded[l] * o.sample,
                "left_behind": left_behind[l] * o.sample,
                "fullest_train_percent": round(mine().map(fill).fold(0.0, f64::max)),
            })
        })
        .collect();
    let mut worst: Vec<_> =
        gave_up.iter().enumerate().filter(|g| *g.1 > 0).map(|(s, &n)| (n * o.sample, &metro.stations[s])).collect();
    worst.sort_by(|a, b| b.cmp(a));
    worst.truncate(10);
    let mut report = json!({
        "seed": o.seed,
        "sample": o.sample,
        "people": people.len() * o.sample,
        "finished": trips.len() * o.sample,
        "gave_up": gave_up.iter().sum::<usize>() * o.sample,
        "gave_up_at": worst,
        "gave_up_by_hour": gave_up_hour,
        "changes_per_person": (changes as f64 / people.len().max(1) as f64 * 1000.0).round() / 1000.0,
        "left_behind_people": ever_left_behind.iter().filter(|x| **x).count() * o.sample,
        "wait_s": {"mean": round(mean(&waits)), "p90": percentile(&waits, 90)},
        "trip_s": {"mean": round(mean(&trips)), "median": percentile(&trips, 50), "p90": percentile(&trips, 90)},
        "lines": per_line,
    });
    if let Some((normal, closed)) = &follow {
        report["spoiled"] = closed.finish(normal, &metro, &people, o.sample, o.people.as_deref())?;
        if let Some(path) = &o.everybody {
            let mut f = std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?);
            closed.compare(normal, &metro, &people, &mut f).map_err(|e| format!("{path}: {e}"))?;
        }
    }
    if let Some(path) = &o.station_hours {
        let mut f = std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?);
        writeln!(f, "station,hour,entered,left").map_err(|e| e.to_string())?;
        for s in 0..stations {
            for h in 0..hours {
                if entered[s][h] + left[s][h] > 0 {
                    writeln!(f, "{},{h},{},{}", metro.stations[s], entered[s][h] * o.sample, left[s][h] * o.sample)
                        .map_err(|e| e.to_string())?;
                }
            }
        }
    }
    if let Some(path) = &o.legs {
        let mut f = std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?);
        writeln!(f, "line,train,leaves_s,from,to,riders,capacity").map_err(|e| e.to_string())?;
        for (t, riders) in legs.iter().enumerate().filter(|x| !rail.is_bus(rail.trains()[x.0].route)) {
            let r = route_of(t);
            let name = |i: usize| &metro.stations[rail.station_of(r.stops[i])];
            for (i, n) in riders.iter().enumerate() {
                let leaves = rail.departure(t, i) / 1000;
                let (line, cap) = (&metro.lines[r.line], r.capacity * o.sample);
                writeln!(f, "{line},{t},{leaves},{},{},{},{cap}", name(i), name(i + 1), n * o.sample)
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    if let (Some(path), Some(recorder)) = (&o.replay, recorder) {
        if o.sample != 1 {
            return Err("--replay shows real numbers of people: leave out --sample".into());
        }
        let names = file.lines.iter().map(|(id, name)| (id.clone(), json!(name))).collect();
        let mut day = recorder.finish(&metro, &people, &legs, &names);
        day["report"] = report.clone();
        let spots = file.stations.values().map(|s| json!([s["name"], s["lon"], s["lat"]])).collect::<Vec<_>>();
        day["stations"] = json!(spots);
        std::fs::write(path, day.to_string()).map_err(|e| format!("{path}: {e}"))?;
    }
    println!("{}", serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?);
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        Some("roads") => roads::run(&args[1..]),
        Some("people") => people::run(&args[1..]),
        Some("day") => day::run(&args[1..]),
        Some("drive") => drive::run(&args[1..]),
        Some("lite") => lite::run(&args[1..]),
        _ => run(),
    };
    if let Err(e) = done {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
