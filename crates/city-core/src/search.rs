//! Fast search for the quickest way in a large network: A* with landmarks.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::{LinkId, Mode, Ms, Network, NodeId};

const FAR: u32 = u32::MAX;

/// Times to and from a few far-apart points. By the triangle inequality they tell how far any two
/// points are at least, as long as no link gets faster than in the empty network.
pub struct Guide {
    mode: Mode,
    /// `[landmark * nodes + node]`: from the landmark, and to it.
    from: Vec<u32>,
    to: Vec<u32>,
    nodes: usize,
}

/// Working memory of one searcher, to be used again and again.
pub struct Search {
    best: Vec<(u32, u32, LinkId)>,
    round: u32,
    heap: BinaryHeap<Reverse<(u64, u32, NodeId)>>,
}

/// Times from one node to all others, or from all others to it.
fn spread(net: &Network, start: NodeId, mode: Mode, backwards: bool) -> Vec<u32> {
    let mut time = vec![FAR; net.nodes()];
    time[start] = 0;
    let mut heap = BinaryHeap::from([Reverse((0u32, start))]);
    while let Some(Reverse((t, node))) = heap.pop() {
        if t > time[node] {
            continue;
        }
        for &l in if backwards { net.into(node) } else { net.out_of(node) } {
            let link = &net.links()[l];
            let (other, then) = (if backwards { link.from } else { link.to }, t + link.free_flow() as u32);
            if link.allows(mode) && then < time[other] {
                time[other] = then;
                heap.push(Reverse((then, other)));
            }
        }
    }
    time
}

impl Guide {
    /// Each landmark is the point farthest from those before it, starting from `near`.
    pub fn new(net: &Network, mode: Mode, near: NodeId, landmarks: usize) -> Guide {
        let nodes = net.nodes();
        let mut guide = Guide { mode, from: Vec::new(), to: Vec::new(), nodes };
        let mut closest = spread(net, near, mode, false);
        for _ in 0..landmarks {
            let far = |n: &NodeId| if closest[*n] == FAR { 0 } else { closest[*n] };
            let Some(at) = (0..nodes).max_by_key(|n| (far(n), Reverse(*n))) else { break };
            let from = spread(net, at, mode, false);
            for (c, f) in closest.iter_mut().zip(&from) {
                *c = (*c).min(*f);
            }
            guide.from.extend(from);
            guide.to.extend(spread(net, at, mode, true));
        }
        guide
    }

    fn at_least(&self, a: NodeId, b: NodeId) -> u32 {
        let mut most = 0;
        for k in (0..self.from.len()).step_by(self.nodes) {
            let (fa, fb, ta, tb) = (self.from[k + a], self.from[k + b], self.to[k + a], self.to[k + b]);
            if fa != FAR && fb != FAR {
                most = most.max(fb.saturating_sub(fa));
            }
            if ta != FAR && tb != FAR {
                most = most.max(ta.saturating_sub(tb));
            }
        }
        most
    }
}

impl Search {
    pub fn new(net: &Network) -> Search {
        Search { best: vec![(FAR, 0, 0); net.nodes()], round: 0, heap: BinaryHeap::new() }
    }

    /// Quickest way from node to node and the time it takes, when each link takes `time` of it,
    /// which must not be less than in the empty network. None when there is no way.
    pub fn fastest(
        &mut self,
        net: &Network,
        guide: &Guide,
        from: NodeId,
        to: NodeId,
        time: impl Fn(LinkId) -> Ms,
    ) -> Option<(Ms, Vec<LinkId>)> {
        self.round += 1;
        self.heap.clear();
        self.best[from] = (0, self.round, usize::MAX);
        self.heap.push(Reverse((u64::from(guide.at_least(from, to)), 0, from)));
        while let Some(Reverse((_, t, node))) = self.heap.pop() {
            if node == to {
                break;
            }
            if t > self.best[node].0 {
                continue;
            }
            for &l in net.out_of(node) {
                let link = &net.links()[l];
                if !link.allows(guide.mode) {
                    continue;
                }
                let then = t + time(l) as u32;
                let seen = &mut self.best[link.to];
                if seen.1 != self.round || then < seen.0 {
                    *seen = (then, self.round, l);
                    self.heap.push(Reverse((u64::from(then) + u64::from(guide.at_least(link.to, to)), then, link.to)));
                }
            }
        }
        let (t, round, _) = self.best[to];
        if round != self.round {
            return None;
        }
        let mut way = Vec::new();
        let mut node = to;
        while node != from {
            let l = self.best[node].2;
            way.push(l);
            node = net.links()[l].from;
        }
        way.reverse();
        Some((Ms::from(t), way))
    }
}
