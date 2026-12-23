//! Turns data/city/metro/network.json into trains and platforms.

use std::collections::BTreeMap;

use city_core::{LineId, Ms, PlatformId, Rail, Route, StationId, Train, Walk};
use serde::Deserialize;

const MINUTE: Ms = 60_000;
const DAY_END: Ms = 1440 * MINUTE;

/// Values without data behind them; see docs/ASSUMPTIONS.md.
#[derive(Clone, Copy)]
pub struct Guesses {
    /// A14: between a gate and a platform.
    pub gate: Ms,
    /// A14: extra travel time people accept to avoid one change.
    pub change_cost: Ms,
    /// Percent of the published train capacity.
    pub capacity_percent: usize,
    /// A14: where in the published headway range trains run, 0 for the shortest.
    pub headway_percent: Ms,
}

#[derive(Deserialize)]
pub struct File {
    pub lines: BTreeMap<String, String>,
    pub stations: BTreeMap<String, serde_json::Value>,
    services: Vec<Service>,
    transfers: Vec<Transfer>,
}

#[derive(Deserialize)]
struct Service {
    id: String,
    line: String,
    platform: String,
    follows: Option<String>,
    capacity: usize,
    stops: Vec<String>,
    run_s: Vec<Ms>,
    dwell_s: Vec<Ms>,
    weekday: Vec<Band>,
}

#[derive(Deserialize)]
struct Transfer {
    from: String,
    to: String,
    minutes: Ms,
}

#[derive(Deserialize)]
struct Band {
    from_min: Ms,
    to_min: Ms,
    low_min: Ms,
    high_min: Ms,
}

pub struct Metro {
    pub rail: Rail,
    pub lines: Vec<String>,
    pub stations: Vec<String>,
}

impl Metro {
    pub fn line(&self, id: &str) -> Option<LineId> {
        self.lines.iter().position(|l| l == id)
    }

    pub fn station(&self, name: &str) -> Option<StationId> {
        self.stations.iter().position(|s| s == name)
    }
}

/// Time between trains at time `t`, `percent` of the way through the published range; None when the service does not run.
fn headway(bands: &[Band], percent: Ms, t: Ms) -> Option<Ms> {
    let b = bands.iter().find(|b| b.from_min * MINUTE <= t && t < b.to_min * MINUTE)?;
    Some(b.low_min * MINUTE + (b.high_min - b.low_min) * MINUTE * percent / 100)
}

fn departures(bands: &[Band], percent: Ms) -> Vec<Ms> {
    let mut out = Vec::new();
    let Some(mut t) = bands.iter().map(|b| b.from_min * MINUTE).min() else { return out };
    while let Some(gap) = headway(bands, percent, t) {
        out.push(t);
        t += gap;
    }
    // Lines that run to the end of the day send their last train then (A15).
    if t >= DAY_END && bands.iter().any(|b| b.to_min * MINUTE == DAY_END) {
        out.push(DAY_END);
    }
    out
}

/// Time from the start of a train to its departure from stop `i`.
fn lag(run: &[Ms], dwell: &[Ms], i: usize) -> Ms {
    run[..i].iter().chain(&dwell[..=i]).sum()
}

/// `sample`: one simulated passenger stands for this many people, so trains shrink as much.
pub fn build(file: &File, guesses: Guesses, sample: usize) -> Result<Metro, String> {
    let lines: Vec<String> = file.lines.keys().cloned().collect();
    let stations: Vec<String> = file.stations.keys().cloned().collect();
    let mut platforms: BTreeMap<(StationId, &str), PlatformId> = BTreeMap::new();
    let mut station_of = Vec::new();
    let mut routes = Vec::new();
    let mut trains = Vec::new();
    for s in &file.services {
        let mut stops = Vec::new();
        for name in &s.stops {
            let station = stations.iter().position(|x| x == name).ok_or(format!("unknown station {name}"))?;
            stops.push(*platforms.entry((station, &s.platform)).or_insert_with(|| {
                station_of.push(station);
                station_of.len() - 1
            }));
        }
        let line = lines.iter().position(|l| *l == s.line).ok_or(format!("unknown line {}", s.line))?;
        let leader = match &s.follows {
            Some(id) => Some(file.services.iter().find(|x| x.id == *id).ok_or(format!("unknown service {id}"))?),
            None => None,
        };
        for back in [false, true] {
            let turn = |v: &[Ms]| if back { v.iter().rev().copied().collect() } else { v.to_vec() };
            let (run, dwell): (Vec<Ms>, Vec<Ms>) = (turn(&s.run_s), turn(&s.dwell_s));
            let (run, dwell): (Vec<Ms>, Vec<Ms>) =
                (run.iter().map(|t| t * 1000).collect(), dwell.iter().map(|t| t * 1000).collect());
            let starts = match leader {
                None => departures(&s.weekday, guesses.headway_percent),
                Some(lead) => {
                    let (l_run, l_dwell): (Vec<Ms>, Vec<Ms>) = (turn(&lead.run_s), turn(&lead.dwell_s));
                    let named = |v: &[String]| -> Vec<String> {
                        if back {
                            v.iter().rev().cloned().collect()
                        } else {
                            v.to_vec()
                        }
                    };
                    let (mine, theirs) = (named(&s.stops), named(&lead.stops));
                    let meet = |v: &[String], w: &[String]| {
                        v.iter().position(|x| w.contains(x)).ok_or(format!("{} never meets its leader", s.id))
                    };
                    let (i, j) = (meet(&mine, &theirs)?, meet(&theirs, &mine)?);
                    let (before, theirs) = (lag(&run, &dwell, i), 1000 * lag(&l_run, &l_dwell, j));
                    let halfway =
                        |t: Ms| Some((t + theirs + headway(&s.weekday, guesses.headway_percent, t)? / 2).saturating_sub(before));
                    departures(&lead.weekday, guesses.headway_percent).into_iter().filter_map(halfway).collect()
                }
            };
            trains.extend(starts.into_iter().map(|start| Train { route: routes.len(), start }));
            let mut stops = stops.clone();
            if back {
                stops.reverse();
            }
            let capacity = (s.capacity * guesses.capacity_percent / 100 / sample).max(1);
            routes.push(Route { line, stops, run, dwell, capacity });
        }
    }
    let at = |name: &str| -> Vec<PlatformId> {
        platforms.iter().filter(|((s, _), _)| stations[*s] == name).map(|(_, &p)| p).collect()
    };
    let mut walks = Vec::new();
    for t in &file.transfers {
        let (from, to) = (at(&t.from), at(&t.to));
        let time = t.minutes * MINUTE;
        if t.from == t.to && from.len() == 1 {
            walks.push(Walk { from: from[0], to: from[0], time });
        }
        for &a in &from {
            walks.extend(to.iter().filter(|&&b| a < b || (a > b && t.from != t.to)).map(|&b| Walk { from: a, to: b, time }));
        }
    }
    let rail = Rail::new(station_of, guesses.gate, guesses.change_cost, &walks, routes, trains)?;
    Ok(Metro { rail, lines, stations })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOY: &str = r#"{
        "lines": {"A": "", "B": ""},
        "stations": {"p": {}, "q": {}, "r": {}, "s": {}},
        "services": [
            {"id": "A-1", "line": "A", "platform": "A", "follows": null, "capacity": 200, "stops": ["p", "q", "r"],
             "run_s": [60, 120], "dwell_s": [0, 30, 0], "weekday": [{"from_min": 360, "to_min": 1440, "low_min": 8, "high_min": 10}]},
            {"id": "A-2", "line": "A", "platform": "A", "follows": "A-1", "capacity": 200, "stops": ["q", "r"],
             "run_s": [120], "dwell_s": [0, 0], "weekday": [{"from_min": 420, "to_min": 540, "low_min": 8, "high_min": 10}]},
            {"id": "B-1", "line": "B", "platform": "B", "follows": null, "capacity": 100, "stops": ["r", "s"],
             "run_s": [60], "dwell_s": [0, 0], "weekday": [{"from_min": 360, "to_min": 370, "low_min": 5, "high_min": 5}]}
        ],
        "transfers": [{"from": "r", "to": "r", "minutes": 3}]
    }"#;

    fn metro(sample: usize) -> Metro {
        let guesses = Guesses { gate: MINUTE, change_cost: MINUTE, capacity_percent: 100, headway_percent: 50 };
        build(&serde_json::from_str(TOY).unwrap(), guesses, sample).unwrap()
    }

    #[test]
    fn short_turns_run_halfway_between_the_long_trains() {
        let m = metro(1);
        let rail = &m.rail;
        for back in [0, 1] {
            // Departures from the first stop both services share: q going out, r coming back.
            let shared = |t: usize, route: usize| rail.departure(t, usize::from(route == 0));
            let times = |route: usize| -> Vec<Ms> {
                (0..rail.trains().len()).filter(|&t| rail.trains()[t].route == route).map(|t| shared(t, route)).collect()
            };
            let (long, short) = (times(back), times(2 + back));
            assert!(short.len() > 10);
            for t in short {
                let before = long.iter().filter(|&&l| l < t).max().unwrap();
                assert_eq!(t - before, 9 * MINUTE / 2);
            }
        }
    }

    #[test]
    fn the_last_train_leaves_at_the_end_of_the_day_only_on_lines_that_run_until_then() {
        let m = metro(1);
        let last = |route| m.rail.trains().iter().filter(|t| t.route == route).map(|t| t.start).max().unwrap();
        assert_eq!((last(0), last(4)), (DAY_END, 365 * MINUTE));
    }

    #[test]
    fn a_sample_shrinks_the_trains_and_changing_lines_works() {
        let m = metro(10);
        assert_eq!((m.rail.routes()[0].capacity, m.rail.routes()[4].capacity), (20, 10));
        let (p, s) = (m.station("p").unwrap(), m.station("s").unwrap());
        // Gate, half of 9 min, ride 1 + 0:30 + 2, change 3, half of 5 min, ride 1, gate.
        let want = (60 + 270 + 210 + 180 + 150 + 60 + 60) * 1000;
        // Whole-number frequencies are off by a few hundredths of a second.
        assert!(m.rail.expected(s, 360 * MINUTE)[p].unwrap().abs_diff(want) < 100);
    }
}
