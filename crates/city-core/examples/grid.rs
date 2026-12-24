//! Timing only: 100,000 agents, two trips each, on the 60 by 60 grid of
//! tools/matsim-crosscheck. `cargo run --release --example grid`
use city_core::*;
use std::time::Instant;

fn main() {
    let side = 60;
    let mut links = Vec::new();
    for a in 0..side * side {
        let mut both = |b: usize| {
            for (from, to) in [(a, b), (b, a)] {
                links.push(Link {
                    from,
                    to,
                    length_mm: 300_000,
                    speed_mm_s: 10_000,
                    per_hour: 1800,
                    lanes: 1,
                    cars: true,
                    motorcycles: true,
                });
            }
        };
        if a % side + 1 < side {
            both(a + 1);
        }
        if a / side + 1 < side {
            both(a + side);
        }
    }
    let mut state = 101_u64;
    let mut below = |n: u64| {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) % n
    };
    let n = links.len() as u64;
    let mut trips = Vec::new();
    for _ in 0..100_000 {
        let (home, work) = (below(n) as usize, below(n) as usize);
        let hour = 3_600_000;
        trips.push(Trip { depart: 6 * hour + below(4 * hour), mode: Mode::Car, origin: home, dest: work });
        trips.push(Trip { depart: 16 * hour + below(4 * hour), mode: Mode::Car, origin: work, dest: home });
    }
    let net = Network::new(side * side, links).unwrap();
    let start = Instant::now();
    let out = simulate(&net, &trips, &[], Traffic::default()).unwrap();
    let last = out.records.last().unwrap().time as f64 / 3.6e6;
    println!(
        "{} trips, {} records, {:.1} s, last arrival {last:.1} h, circles freed {}",
        trips.len(),
        out.records.len(),
        start.elapsed().as_secs_f64(),
        out.circles_freed
    );
}
