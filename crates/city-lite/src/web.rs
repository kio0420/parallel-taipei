//! The door for the browser: plain functions over memory that the page fills and reads. No glue code
//! is generated, so the page needs no tool besides cargo.
#![allow(unsafe_code)]

use std::cell::RefCell;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::{guess, plan, Town};

#[derive(Default)]
struct Desk {
    /// What the page wrote, and what it may read.
    paper: Vec<u8>,
    town: Option<Town>,
}

thread_local! {
    static DESK: RefCell<Desk> = RefCell::default();
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    /// Metres east and north.
    stops: Vec<(i32, i32)>,
    headway_s: u32,
    /// Only the road and the times, without the riders.
    #[serde(default)]
    road_only: bool,
}

// The prefix keeps the names below apart from functions of the C library, such as `open`, outside the browser.

/// Room for `size` bytes, for a town or a question.
#[no_mangle]
pub extern "C" fn lite_room(size: usize) -> *mut u8 {
    DESK.with_borrow_mut(|d| {
        d.paper = vec![0; size];
        d.paper.as_mut_ptr()
    })
}

/// Where the answer begins. Only valid until the next call.
#[no_mangle]
pub extern "C" fn lite_answer() -> *const u8 {
    DESK.with_borrow(|d| d.paper.as_ptr())
}

fn reply(d: &mut Desk, v: Result<Value, String>) -> usize {
    d.paper = v.unwrap_or_else(|e| json!({ "error": e })).to_string().into_bytes();
    d.paper.len()
}

/// Takes the town from the room. Returns the length of the answer.
#[no_mangle]
pub extern "C" fn lite_open() -> usize {
    DESK.with_borrow_mut(|d| {
        let town = Town::unpack(&d.paper);
        let v = town.map(|t| {
            // Every road once, whichever way: from and to, metres east and north.
            let mut roads = Vec::new();
            for (a, w) in t.first.windows(2).enumerate() {
                for r in &t.roads[w[0] as usize..w[1] as usize] {
                    let b = r.0 as usize;
                    let both_ways = t.roads[t.first[b] as usize..t.first[b + 1] as usize].iter().any(|r| r.0 as usize == a);
                    if a < b || !both_ways {
                        roads.extend([t.nodes[a].0, t.nodes[a].1, t.nodes[b].0, t.nodes[b].1]);
                    }
                }
            }
            let v = json!({"zones": t.zones.len(), "periods": t.periods, "each_stands_for": t.each, "roads": roads});
            d.town = Some(t);
            v
        });
        reply(d, v)
    })
}

/// Takes a question from the room. Returns the length of the answer.
#[no_mangle]
pub extern "C" fn lite_ask() -> usize {
    DESK.with_borrow_mut(|d| {
        let v = respond(d.town.as_ref(), &d.paper);
        reply(d, v)
    })
}

fn respond(town: Option<&Town>, question: &[u8]) -> Result<Value, String> {
    let town = town.ok_or("no town yet")?;
    let q: Question = serde_json::from_slice(question).map_err(|e| e.to_string())?;
    describe(town, &q.stops, q.headway_s, q.road_only)
}

/// Everything about a line, for the page and for `city-cli lite`.
pub fn describe(town: &Town, stops: &[(i32, i32)], headway_s: u32, road_only: bool) -> Result<Value, String> {
    if !(120..=7_200).contains(&headway_s) {
        return Err("a bus comes every 2 to 120 minutes".into());
    }
    let p = plan(town, stops)?;
    let times = town.periods.len();
    let whole = |v: &[f64]| v.iter().map(|x| x.round()).collect::<Vec<_>>();
    let by_time =
        |legs: &[crate::Leg]| (0..times).map(|t| legs.iter().map(|l| l.seconds[t]).collect::<Vec<_>>()).collect::<Vec<_>>();
    let road = |legs: &[crate::Leg]| {
        let mut all: Vec<_> = legs.iter().flat_map(|l| l.road.iter().map(|&n| town.nodes[n as usize])).collect();
        all.dedup();
        all
    };
    let long = |legs: &[crate::Leg]| legs.iter().map(|l| l.metres).sum::<u32>();
    let mut v = json!({
        "metres": [long(&p.out), long(&p.back)],
        "minutes": (0..times).map(|t| p.times(t).map(|s| s.div_ceil(60))).collect::<Vec<_>>(),
        "seconds": [by_time(&p.out), by_time(&p.back)],
        "buses": p.buses(headway_s), "covered_percent": p.covered, "routes": p.routes,
        "road": [road(&p.out), road(&p.back)],
    });
    if !road_only {
        let g = guess(town, &p, headway_s);
        v["riders"] = json!(g.riders.round());
        v["by_period"] = json!(whole(&g.by_period));
        v["instead"] = json!(whole(&g.instead));
        v["boarding"] = json!(whole(&g.boarding));
        v["fullest"] = json!(whole(&g.fullest));
    }
    Ok(v)
}
