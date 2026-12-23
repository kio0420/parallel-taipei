use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::Ms;

pub type NodeId = usize;
pub type LinkId = usize;

/// Road length one stopped car takes up (docs/ASSUMPTIONS.md, A5).
pub const CAR_SPACE_MM: u64 = 7_500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Car,
    Motorcycle,
}

#[derive(Clone, Debug)]
pub struct Link {
    pub from: NodeId,
    pub to: NodeId,
    pub length_mm: u64,
    pub speed_mm_s: u64,
    /// Most vehicles that can leave in an hour, all lanes together.
    pub per_hour: u64,
    pub lanes: u64,
    pub cars: bool,
    pub motorcycles: bool,
}

impl Link {
    pub fn allows(&self, mode: Mode) -> bool {
        match mode {
            Mode::Car => self.cars,
            Mode::Motorcycle => self.motorcycles,
        }
    }

    // Times round up, so rounding never makes a road faster or wider than its data.
    pub fn free_flow(&self) -> Ms {
        (self.length_mm * 1000).div_ceil(self.speed_mm_s)
    }

    /// Shortest time between two vehicles leaving.
    pub fn headway(&self) -> Ms {
        3_600_000_u64.div_ceil(self.per_hour)
    }

    /// Most vehicles that fit.
    pub fn storage(&self) -> usize {
        (self.length_mm * self.lanes).div_ceil(CAR_SPACE_MM) as usize
    }
}

#[derive(Clone, Debug)]
pub struct Network {
    links: Vec<Link>,
    leaving: Vec<Vec<LinkId>>,
}

impl Network {
    pub fn new(nodes: usize, links: Vec<Link>) -> Result<Self, String> {
        let mut leaving = vec![Vec::new(); nodes];
        for (id, l) in links.iter().enumerate() {
            if l.from >= nodes || l.to >= nodes {
                return Err(format!("link {id} uses a node that does not exist"));
            }
            if l.length_mm == 0 || l.speed_mm_s == 0 || l.per_hour == 0 || l.lanes == 0 {
                return Err(format!("link {id} has a zero length, speed, capacity or lane count"));
            }
            leaving[l.from].push(id);
        }
        Ok(Self { links, leaving })
    }

    pub fn links(&self) -> &[Link] {
        &self.links
    }

    /// Fastest way at free-flow speed from the end of `after` to the end of `dest`, without
    /// `after` itself. None when there is no way for this mode. Equal times: lowest link id.
    pub(crate) fn route(&self, after: LinkId, dest: LinkId, mode: Mode, open: impl Fn(LinkId) -> bool) -> Option<Vec<LinkId>> {
        let usable = |l: LinkId| self.links[l].allows(mode) && open(l);
        if !usable(dest) {
            return None;
        }
        let (start, goal) = (self.links[after].to, self.links[dest].from);
        let mut best = vec![(Ms::MAX, None); self.leaving.len()];
        best[start] = (0, None);
        let mut heap = BinaryHeap::from([Reverse((0, start))]);
        while let Some(Reverse((cost, node))) = heap.pop() {
            if node == goal {
                break;
            }
            if cost > best[node].0 {
                continue;
            }
            for &l in self.leaving[node].iter().filter(|&&l| usable(l)) {
                let next = (cost + self.links[l].free_flow(), Some(l));
                let to = self.links[l].to;
                if next.0 < best[to].0 {
                    best[to] = next;
                    heap.push(Reverse((next.0, to)));
                }
            }
        }
        if best[goal].0 == Ms::MAX {
            return None;
        }
        let mut path = vec![dest];
        let mut node = goal;
        while let Some(l) = best[node].1 {
            path.push(l);
            node = self.links[l].from;
        }
        path.reverse();
        Some(path)
    }
}
