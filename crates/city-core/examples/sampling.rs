//! How much delay a sample of one in ten adds or loses, compared with all vehicles, on a grid
//! with random trips. `cargo run --release -p city-core --example sampling`
use city_core::*;

fn main() {
    let side = 14;
    let mut state = 1u64;
    let mut below = |n: u64| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) % n
    };
    let mut links = Vec::new();
    for y in 0..side {
        for x in 0..side {
            let a = y * side + x;
            let near = [(x + 1 < side).then_some(a + 1), (y + 1 < side).then_some(a + side)];
            for b in near.into_iter().flatten() {
                let (length_mm, per_hour) = (60_000 + below(120_000), 600 + 100 * below(9));
                for (from, to) in [(a, b), (b, a)] {
                    links.push(Link {
                        from,
                        to,
                        length_mm,
                        speed_mm_s: 13_000,
                        per_hour,
                        lanes: 1,
                        cars: true,
                        motorcycles: true,
                    });
                }
            }
        }
    }
    let n = links.len() as u64;
    let net = Network::new(side * side, links).unwrap();
    println!("mean trip in seconds, two hours");
    println!("{:>9} {:>7} {:>7}  one in ten, by credit and squeeze time", "vehicles", "empty", "all");
    for all in [10_000, 14_000, 17_000, 20_000, 25_000, 30_000, 40_000] {
        let trips: Vec<Trip> = (0..all)
            .map(|_| Trip { depart: below(7_200_000), mode: Mode::Car, origin: below(n) as usize, dest: below(n) as usize })
            .collect();
        let mean = |trips: &[Trip], t: Traffic| {
            let out = simulate(&net, trips, &[], t).unwrap();
            let sum: u64 = out.records.iter().filter(|r| r.kind == Kind::Arrive).map(|r| r.time - trips[r.vehicle].depart).sum();
            sum / trips.len() as u64 / 1000
        };
        let t = Traffic { squeeze: Some(10_000), ..Traffic::default() };
        let some: Vec<Trip> = trips.iter().step_by(10).cloned().collect();
        let row: Vec<String> = [(0, 10), (100, 10), (100, 30), (100, 60), (100, 100), (200, 100)]
            .map(|(credit_percent, s)| {
                format!(
                    "{credit_percent}% {s} s: {}",
                    mean(&some, Traffic { scale: 10, credit_percent, squeeze: Some(s * 1000), ..t })
                )
            })
            .to_vec();
        let empty = mean(&trips[..50], t);
        println!("{all:>9} {empty:>7} {:>7}  {}", mean(&trips, t), row.join("  "));
    }
}
