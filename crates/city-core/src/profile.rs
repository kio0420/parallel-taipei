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
