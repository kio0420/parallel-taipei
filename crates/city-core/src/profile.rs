//! How long every link took at every time of a simulated day.

use crate::{Closure, Kind, LinkId, Mode, Ms, Network, Record, Trip};

const BIN: Ms = 900_000;
const BINS: usize = 120;

fn cell(l: LinkId, at: Ms) -> usize {
    l * BINS + ((at / BIN) as usize).min(BINS - 1)
}

/// Watches a simulation and adds up the time on each link, by quarter of an hour of entering.
pub struct Watch {
    /// Cars and motorcycles: tenths of a second, vehicles.
    sums: [Vec<(u32, u32)>; 2],
    /// When each vehicle entered the link it is on.
    since: Vec<Ms>,
}

impl Watch {
    pub fn new(net: &Network, vehicles: usize) -> Watch {
        let empty = || vec![(0, 0); net.links().len() * BINS];
        Watch { sums: [empty(), empty()], since: vec![0; vehicles] }
    }

    pub fn see(&mut self, r: &Record, trips: &[Trip]) {
        match r.kind {
            Kind::Enter(_) => self.since[r.vehicle] = r.time,
            Kind::Leave(l) => {
                let since = self.since[r.vehicle];
                let sum = &mut self.sums[usize::from(trips[r.vehicle].mode == Mode::Motorcycle)][cell(l, since)];
                *sum = (sum.0.saturating_add(((r.time - since) / 100) as u32), sum.1 + 1);
            }
            _ => {}
        }
    }

    /// Mean times, those of an empty road where nobody came.
    pub fn profile(self, net: &Network, closures: &[Closure]) -> Profile {
        let mut times = self.sums.map(|sums| {
            let mut times = Vec::with_capacity(sums.len());
            for (link, sums) in net.links().iter().zip(sums.chunks(BINS)) {
                let empty = link.free_flow() as u32;
                let mut before = 0u32;
                for &(sum, n) in sums {
                    let mean = (u64::from(sum) * 100).checked_div(u64::from(n)).unwrap_or(0) as u32;
                    // Who enters later cannot get out sooner, so a jam wears off at most this fast.
                    before = mean.max(empty).max(before.saturating_sub(BIN as u32));
                    times.push(before);
                }
            }
            times
        });
        for c in closures {
            for b in (c.from / BIN) as usize..(c.until.div_ceil(BIN) as usize).min(BINS) {
                for t in &mut times {
                    t[c.link * BINS + b] = CLOSED;
                }
            }
        }
        Profile { times }
    }
}

const CLOSED: u32 = u32::MAX;

/// What each link takes, by time of day, for cars and for motorcycles.
#[derive(Clone)]
pub struct Profile {
    times: [Vec<u32>; 2],
}

impl Profile {
    /// Mixes in what people knew before: `percent` of the new day and the rest of `before`.
    pub fn blend(&mut self, before: &Profile, percent: u64) {
        for (new, old) in self.times.iter_mut().zip(&before.times) {
            for (n, o) in new.iter_mut().zip(old) {
                if *n != CLOSED && *o != CLOSED {
                    *n = ((u64::from(*n) * percent + u64::from(*o) * (100 - percent)) / 100) as u32;
                }
            }
        }
    }

    /// Time on the link for who enters it at `at`; `Ms::MAX` when closed. Between the middles of two
    /// quarters of an hour it changes evenly, so that nobody gains by entering later.
    pub fn time(&self, mode: Mode, l: LinkId, at: Ms) -> Ms {
        let times = &self.times[usize::from(mode == Mode::Motorcycle)];
        let here = times[cell(l, at)];
        if here == CLOSED {
            return Ms::MAX;
        }
        let shifted = at.saturating_sub(BIN / 2);
        let (a, b) = (times[cell(l, shifted)], times[cell(l, shifted + BIN)]);
        let part = shifted % BIN;
        // Next to a closed time there is nothing to change evenly to.
        let (a, b) = (if a == CLOSED { here } else { a }, if b == CLOSED { here } else { b });
        if at < BIN / 2 {
            return Ms::from(here);
        }
        (Ms::from(a) * (BIN - part) + Ms::from(b) * part) / BIN
    }

    /// Time for a whole way, entered at `start`. None when a link on it is closed by then.
    pub fn along(&self, mode: Mode, way: &[LinkId], start: Ms) -> Option<Ms> {
        way.iter().try_fold(0, |t: Ms, &l| t.checked_add(self.time(mode, l, start + t)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Link;

    const MINUTE: Ms = 60_000;

    /// One link of 100.05 s; a car enters at 0:20 and needs an hour, a motorcycle at 0:20 and is quick.
    fn seen(closures: &[Closure]) -> Profile {
        let link = Link {
            from: 0,
            to: 1,
            length_mm: 1_000_500,
            speed_mm_s: 10_000,
            per_hour: 600,
            lanes: 1,
            cars: true,
            motorcycles: true,
        };
        let net = Network::new(2, vec![link]).unwrap();
        let trips = [Mode::Car, Mode::Motorcycle].map(|mode| Trip { depart: 0, mode, origin: 0, dest: 0 });
        let mut watch = Watch::new(&net, 2);
        for (vehicle, kind, time) in [
            (0, Kind::Enter(0), 20 * MINUTE),
            (1, Kind::Enter(0), 20 * MINUTE),
            (1, Kind::Leave(0), 20 * MINUTE + 100_050),
            (0, Kind::Leave(0), 80 * MINUTE),
        ] {
            watch.see(&Record { time, vehicle, kind }, &trips);
        }
        watch.profile(&net, closures)
    }

    #[test]
    fn a_jam_is_remembered_and_wears_off() {
        let p = seen(&[]);
        let car = |minute: Ms| p.time(Mode::Car, 0, minute * MINUTE);
        // In the middle of each quarter of an hour.
        assert_eq!(car(7), 100_050);
        assert_eq!(p.time(Mode::Car, 0, 22 * MINUTE + 30_000), 60 * MINUTE);
        assert_eq!(p.time(Mode::Car, 0, 37 * MINUTE + 30_000), 45 * MINUTE, "the road is still full");
        assert_eq!(p.time(Mode::Car, 0, 30 * MINUTE), 52 * MINUTE + 30_000, "half way between");
        assert_eq!(car(200), 100_050);
        for m in 23..200 {
            assert!(car(m) <= car(m + 1) + MINUTE, "leaving a minute later must not get out sooner, at {m}");
        }
        // The motorcycle passed; and nothing is ever quicker than an empty road.
        assert_eq!(p.time(Mode::Motorcycle, 0, 22 * MINUTE + 30_000), 100_050);
    }

    #[test]
    fn new_days_are_mixed_with_old_ones_and_closed_stays_closed() {
        let mut p = seen(&[]);
        let quiet = Profile { times: [vec![100_050; BINS], vec![100_050; BINS]] };
        p.blend(&quiet, 30);
        assert_eq!(p.time(Mode::Car, 0, 22 * MINUTE + 30_000), (3_600_000 * 30 + 100_050 * 70) / 100);
        let mut shut = seen(&[Closure { link: 0, from: 60 * MINUTE, until: 90 * MINUTE }]);
        shut.blend(&quiet, 30);
        assert_eq!(shut.time(Mode::Car, 0, 70 * MINUTE), Ms::MAX);
        assert_eq!(shut.along(Mode::Car, &[0, 0], 59 * MINUTE), None);
        assert!(shut.along(Mode::Motorcycle, &[0, 0], 100 * MINUTE).is_some());
    }
}
