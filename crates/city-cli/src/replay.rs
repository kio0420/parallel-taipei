//! What the browser needs to play the day: every train with its riders, how many people wait
//! at each station every minute, and the full story of a few passengers.

use city_core::{Ms, Passenger, RailRecord, Step};
use serde_json::{json, Value};

use crate::network::Metro;

const MINUTE: Ms = 60_000;
/// 05:00 to 26:00.
const FIRST: usize = 300;
const LAST: usize = 1560;

pub struct Recorder {
    /// Minutes already written.
    minutes: usize,
    waiting_now: Vec<usize>,
    inside_now: usize,
    aboard_now: usize,
    waiting: Vec<Vec<usize>>,
    inside: Vec<usize>,
    aboard: Vec<usize>,
    /// Where each passenger is waiting, if they are.
    place: Vec<Option<usize>>,
    entered: Vec<bool>,
    /// Followed passengers: index and steps.
    followed: Vec<(usize, Vec<Value>)>,
    story: Vec<Option<usize>>,
}

impl Recorder {
    pub fn new(metro: &Metro, people: &[Passenger], follow: usize) -> Recorder {
        // Evenly spread over the day, as passengers are sorted by the time they enter.
        let every = (people.len() / follow.max(1)).max(1);
        let chosen: Vec<usize> =
            (every / 2..people.len()).step_by(every).filter(|&i| people[i].origin != people[i].dest).collect();
        let mut story = vec![None; people.len()];
        chosen.iter().enumerate().for_each(|(k, &i)| story[i] = Some(k));
        Recorder {
            minutes: 0,
            waiting_now: vec![0; metro.stations.len()],
            inside_now: 0,
            aboard_now: 0,
            waiting: vec![Vec::new(); metro.stations.len()],
            inside: Vec::new(),
            aboard: Vec::new(),
            place: vec![None; people.len()],
            entered: vec![false; people.len()],
            followed: chosen.into_iter().map(|i| (i, Vec::new())).collect(),
            story,
        }
    }

    /// Writes down the state at every full minute before `time`.
    fn catch_up(&mut self, time: Ms) {
        while ((FIRST + self.minutes) as Ms) * MINUTE < time && FIRST + self.minutes <= LAST {
            self.minutes += 1;
            self.inside.push(self.inside_now);
            self.aboard.push(self.aboard_now);
            self.waiting.iter_mut().zip(&self.waiting_now).for_each(|(w, &n)| w.push(n));
        }
    }

    pub fn record(&mut self, metro: &Metro, r: &RailRecord) {
        self.catch_up(r.time);
        let who = r.passenger;
        let station = |p: usize| metro.rail.station_of(p);
        if !matches!(r.step, Step::Wait(_) | Step::LeftBehind(_)) {
            if let Some(s) = self.place[who].take() {
                self.waiting_now[s] -= 1;
            }
        }
        let (kind, about) = match r.step {
            Step::Disturbed(_) | Step::Hold(_) => return,
            Step::Enter(s) => {
                self.entered[who] = true;
                self.inside_now += 1;
                ("enter", s)
            }
            Step::Wait(p) => {
                self.place[who] = Some(station(p));
                self.waiting_now[station(p)] += 1;
                ("wait", station(p))
            }
            Step::Change(p) => ("change", station(p)),
            Step::Board(t) => {
                self.aboard_now += 1;
                ("board", t)
            }
            Step::LeftBehind(t) => ("full", t),
            Step::Alight(p) => {
                self.aboard_now -= 1;
                ("alight", station(p))
            }
            Step::Exit(s) | Step::GiveUp(s) => {
                self.inside_now -= usize::from(self.entered[who]);
                (if matches!(r.step, Step::Exit(_)) { "exit" } else { "giveup" }, s)
            }
        };
        if let Some(k) = self.story[who] {
            self.followed[k].1.push(json!([r.time / 1000, kind, about]));
        }
    }

    pub fn finish(
        mut self,
        metro: &Metro,
        people: &[Passenger],
        legs: &[Vec<usize>],
        names: &serde_json::Map<String, Value>,
    ) -> Value {
        self.catch_up(Ms::MAX);
        let rail = &metro.rail;
        let routes: Vec<Value> = rail
            .routes()
            .iter()
            .map(|r| {
                let mut at = 0;
                let mut arrive = Vec::new();
                for (i, dwell) in r.dwell.iter().enumerate() {
                    arrive.push(at / 1000);
                    at += dwell + r.run.get(i).unwrap_or(&0);
                }
                let dwell: Vec<Ms> = r.dwell.iter().map(|d| d / 1000).collect();
                let stops: Vec<usize> = r.stops.iter().map(|&p| rail.station_of(p)).collect();
                json!({"line": r.line, "capacity": r.capacity, "stops": stops, "arrive": arrive, "dwell": dwell})
            })
            .collect();
        let trains: Vec<Value> = rail.trains().iter().zip(legs).map(|(t, l)| json!([t.route, t.start / 1000, l])).collect();
        // Differences from minute to minute are mostly zero and compress well.
        let steps = |v: &[usize]| -> Vec<i64> {
            let mut before = 0;
            v.iter().map(|&n| n as i64 - std::mem::replace(&mut before, n as i64)).collect()
        };
        let stories: Vec<Value> =
            self.followed.iter().map(|(i, s)| json!({"from": people[*i].origin, "to": people[*i].dest, "steps": s})).collect();
        json!({
            "format": 1,
            "first_minute": FIRST,
            "lines": metro.lines.iter().map(|l| json!({"id": l, "name": names[l]})).collect::<Vec<_>>(),
            "routes": routes,
            "trains": trains,
            "waiting_steps": self.waiting.iter().map(|w| steps(w)).collect::<Vec<_>>(),
            "inside": self.inside,
            "aboard": self.aboard,
            "passengers": stories,
        })
    }
}
