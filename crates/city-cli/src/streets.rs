//! Buses and walking next to the metro, from `pipeline/transit/bus_streets.py`, and what became
//! of everybody whose trip a closure spoiled.

use std::io::Write;

use city_core::{Ms, Passenger, Rail, RailRecord, Route, Spot, Step, Streets, Train};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::network::Metro;
use crate::{mean, percentile, round};

const S: Ms = 1000;
const MINUTE: Ms = 60 * S;

/// Values without data behind them; see A25 to A29 in docs/ASSUMPTIONS.md.
#[derive(Clone, Copy)]
pub struct Guesses {
    /// Room for diverted passengers on every bus, next to the usual ones.
    pub room: usize,
    pub per_person: Ms,
    pub bother: Ms,
    pub extra: Ms,
    pub patience: Ms,
}

impl Default for Guesses {
    fn default() -> Guesses {
        Guesses { room: 30, per_person: 2 * S, bother: 10 * MINUTE, extra: 60 * MINUTE, patience: 30 * MINUTE }
    }
}

#[derive(Deserialize)]
pub struct File {
    rest_s: Ms,
    places: Vec<String>,
    station_to_place: Vec<(String, usize, Ms)>,
    place_to_place: Vec<(usize, usize, Ms)>,
    station_to_station: Vec<(String, String, Ms)>,
    routes: Vec<Line>,
    /// Route, start in seconds, and which bus it was before, or -1.
    buses: Vec<(usize, Ms, i64)>,
}

#[derive(Deserialize)]
struct Line {
    stops: Vec<usize>,
    run_s: Vec<Ms>,
    dwell_s: Vec<Ms>,
}

/// Puts the streets into the metro. Bus stops are named after the stations of the metro.
pub fn add(metro: Metro, file: File, g: Guesses, sample: usize) -> Result<Metro, String> {
    let at = |name: &str| metro.station(name).map(Spot::Station).ok_or(format!("unknown station {name}"));
    let mut walks = Vec::new();
    for (a, b, t) in &file.station_to_place {
        walks.push((at(a)?, Spot::Place(*b), t * S));
    }
    for (a, b, t) in &file.station_to_station {
        walks.push((at(a)?, at(b)?, t * S));
    }
    walks.extend(file.place_to_place.iter().map(|&(a, b, t)| (Spot::Place(a), Spot::Place(b), t * S)));
    let scale = |v: &[Ms]| v.iter().map(|t| t * S).collect::<Vec<Ms>>();
    let capacity = (g.room / sample).max(1);
    let line = metro.lines.len();
    let route = |r: &Line| Route { line, stops: r.stops.clone(), run: scale(&r.run_s), dwell: scale(&r.dwell_s), capacity };
    let turn = |(i, b): (usize, &(usize, Ms, i64))| usize::try_from(b.2).ok().map(|before| (before, i, file.rest_s * S));
    let streets = Streets {
        places: file.places.len(),
        walks,
        routes: file.routes.iter().map(route).collect(),
        buses: file.buses.iter().map(|&(route, start, _)| Train { route, start: start * S }).collect(),
        turns: file.buses.iter().enumerate().filter_map(turn).collect(),
        // One simulated passenger stands for several who all take their time.
        per_person: g.per_person * sample as Ms,
        bother: g.bother,
        extra: g.extra,
        patience: g.patience,
    };
    let Metro { rail, lines, mut stations } = metro;
    stations.extend(file.places.iter().map(|p| format!("{p} (stop)")));
    Ok(Metro { rail: rail.with_streets(streets)?, lines, stations })
}

#[derive(Clone, Default)]
struct Story {
    spoiled: Option<(Ms, usize)>,
    held_since: Option<Ms>,
    held: Ms,
    trains: usize,
    buses: usize,
    full_buses: usize,
    /// When and where it ended, and whether at the destination.
    end: Option<(Ms, usize, bool)>,
}

pub struct Follow {
    stories: Vec<Story>,
}

impl Follow {
    pub fn new(people: usize) -> Follow {
        Follow { stories: vec![Story::default(); people] }
    }

    pub fn record(&mut self, rail: &Rail, r: &RailRecord) {
        let s = &mut self.stories[r.passenger];
        let is_bus = |t: usize| rail.is_bus(rail.trains()[t].route);
        if let Some(since) = s.held_since.take() {
            s.held += r.time - since;
        }
        match r.step {
            Step::Disturbed(at) => s.spoiled = Some((r.time, at)),
            Step::Hold(_) => s.held_since = Some(r.time),
            Step::Board(t) if s.spoiled.is_some() => {
                if is_bus(t) {
                    s.buses += 1;
                } else {
                    s.trains += 1;
                }
            }
            Step::LeftBehind(t) if is_bus(t) => s.full_buses += 1,
            Step::Exit(at) => s.end = Some((r.time, at, true)),
            Step::GiveUp(at) => s.end = Some((r.time, at, false)),
            _ => {}
        }
    }

    /// One line per trip: how long it takes on a usual day (`normal`) and on this one. No time: not arrived.
    pub fn compare(&self, normal: &Follow, metro: &Metro, people: &[Passenger], out: &mut impl Write) -> std::io::Result<()> {
        writeln!(out, "set_out_s,from,to,usual_s,takes_s,spoiled")?;
        for ((p, was), is) in people.iter().zip(&normal.stories).zip(&self.stories) {
            let takes = |s: &Story| s.end.filter(|e| e.2).map_or(String::new(), |e| ((e.0 - p.enter) / S).to_string());
            let (from, to) = (&metro.stations[p.origin], &metro.stations[p.dest]);
            writeln!(out, "{},{from},{to},{},{},{}", p.enter / S, takes(was), takes(is), u8::from(is.spoiled.is_some()))?;
        }
        out.flush()
    }

    /// Summary against the same people on the same day without the closure (`normal`), and one
    /// line per spoiled trip to `people_file`.
    pub fn finish(
        &self,
        normal: &Follow,
        metro: &Metro,
        people: &[Passenger],
        sample: usize,
        people_file: Option<&str>,
    ) -> Result<Value, String> {
        let mut out = match people_file {
            Some(path) => Some(std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?)),
            None => None,
        };
        let mut write = |line: String| match &mut out {
            Some(f) => writeln!(f, "{line}").map_err(|e| e.to_string()),
            None => Ok(()),
        };
        write(
            "passenger,set_out_s,from,to,spoiled_s,spoiled_at,outcome,held_s,trains,buses,full_buses,ended_s,ended_at,late_s"
                .into(),
        )?;
        let names = ["metro", "bus", "bus_and_metro", "on_foot", "gave_up"];
        let mut outcome = [0; 5];
        let (mut late, mut others_late) = (Vec::new(), Vec::new());
        let (mut held, mut held_then_went, mut full_then_gave_up, mut unfinished) = (0, 0, 0, 0);
        for (i, s) in self.stories.iter().enumerate() {
            let usual = normal.stories[i].end.filter(|e| e.2).map(|e| e.0);
            let Some((end, at, arrived)) = s.end else {
                unfinished += 1;
                continue;
            };
            let later = usual.filter(|_| arrived).map(|u| end as i64 - u as i64);
            let Some((time, place)) = s.spoiled else {
                others_late.extend(later.map(|l| l.max(0) as Ms));
                continue;
            };
            let kind = match (arrived, s.buses > 0, s.trains > 0) {
                (false, ..) => 4,
                (_, true, true) => 2,
                (_, true, false) => 1,
                (_, false, true) => 0,
                (_, false, false) => 3,
            };
            outcome[kind] += sample;
            late.extend(later.map(|l| l.max(0) as Ms));
            held += usize::from(s.held > 0) * sample;
            held_then_went += usize::from(s.held > 0 && arrived) * sample;
            full_then_gave_up += usize::from(s.full_buses > 0 && !arrived) * sample;
            let p = people[i];
            write(format!(
                "{i},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                p.enter / S,
                metro.stations[p.origin],
                metro.stations[p.dest],
                time / S,
                metro.stations[place],
                names[kind],
                s.held / S,
                s.trains,
                s.buses,
                s.full_buses,
                end / S,
                metro.stations[at],
                later.map_or(String::new(), |l| (l / S as i64).to_string()),
            ))?;
        }
        late.sort_unstable();
        others_late.sort_unstable();
        let minutes = |v: &[Ms]| json!({"mean": round(mean(v) / 60.0), "median": round(percentile(v, 50) / 60.0), "p90": round(percentile(v, 90) / 60.0)});
        Ok(json!({
            "people": outcome.iter().sum::<usize>(),
            "outcome": names.iter().zip(outcome).map(|(n, c)| (n.to_string(), json!(c))).collect::<serde_json::Map<_, _>>(),
            "held": held,
            "held_then_went": held_then_went,
            "met_full_buses_then_gave_up": full_then_gave_up,
            "late_min": minutes(&late),
            "everybody_else_late_min": minutes(&others_late),
            "unaccounted_for": unfinished * sample,
        }))
    }
}
