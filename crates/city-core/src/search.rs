//! Fast search for the quickest way in a large network: A* with landmarks.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::{LinkId, Mode, Ms, Network, NodeId};

const FAR: u32 = u32::MAX;

/// Times to and from a few far-apart points. By the triangle inequality they tell how far any two
/// points are at least, as long as no link gets faster than in the empty network.
pub struct Guide {
    /// Links open to the mode, by the node they leave.
    first: Vec<u32>,
    arcs: Vec<Arc>,
    /// For each node, for each landmark: time from the landmark, and to it.
    times: Vec<[u32; 2]>,
    landmarks: usize,
}

/// Working memory of one searcher, to be used again and again.
pub struct Search {
    best: Vec<(u32, u32, LinkId)>,
    round: u32,
    heap: BinaryHeap<Reverse<(u32, u32, NodeId)>>,
}

/// Landmarks used in one search: the few that tell most about its two ends.
const USED: usize = 4;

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

/// One usable link, packed together for speed.
struct Arc {
    to: u32,
    time: u32,
    metres: u32,
    link: u32,
}

impl Guide {
    /// Each landmark is the point farthest from those before it, starting from `near`.
    pub fn new(net: &Network, mode: Mode, near: NodeId, landmarks: usize) -> Guide {
        let nodes = net.nodes();
        let mut closest = spread(net, near, mode, false);
        let mut found = Vec::new();
        for _ in 0..landmarks.max(1) {
            let far = |n: &NodeId| if closest[*n] == FAR { 0 } else { closest[*n] };
            let Some(at) = (0..nodes).max_by_key(|n| (far(n), Reverse(*n))) else { break };
            let from = spread(net, at, mode, false);
            for (c, f) in closest.iter_mut().zip(&from) {
                *c = (*c).min(*f);
            }
            found.push((from, spread(net, at, mode, true)));
        }
        let times = (0..nodes).flat_map(|n| found.iter().map(move |f| [f.0[n], f.1[n]])).collect();
        let (mut first, mut arcs) = (vec![0], Vec::new());
        for n in 0..nodes {
            for &l in net.out_of(n) {
                let link = &net.links()[l];
                if link.allows(mode) {
                    let (time, metres) = (link.free_flow() as u32, (link.length_mm / 1000) as u32);
                    arcs.push(Arc { to: link.to as u32, time, metres, link: l as u32 });
                }
            }
            first.push(arcs.len() as u32);
        }
        Guide { first, arcs, times, landmarks: found.len() }
    }

    fn arcs_of(&self, node: NodeId) -> &[Arc] {
        &self.arcs[self.first[node] as usize..self.first[node + 1] as usize]
    }

    /// Quickest way over empty roads from one node to each of `to`: (ms, metres), or None.
    pub fn times_to(&self, start: NodeId, to: &[NodeId]) -> Vec<Option<(u32, u32)>> {
        let mut best = vec![(FAR, 0u32); self.first.len() - 1];
        let mut wanted = vec![false; best.len()];
        let mut left = 0;
        for &t in to {
            left += usize::from(!std::mem::replace(&mut wanted[t], true));
        }
        best[start] = (0, 0);
        let mut heap = BinaryHeap::from([Reverse((0u32, start as u32))]);
        while let Some(Reverse((t, node))) = heap.pop() {
            let here = best[node as usize];
            if t > here.0 {
                continue;
            }
            if std::mem::take(&mut wanted[node as usize]) {
                left -= 1;
                if left == 0 {
                    break;
                }
            }
            for arc in self.arcs_of(node as usize) {
                let then = t + arc.time;
                let there = &mut best[arc.to as usize];
                if then < there.0 {
                    *there = (then, here.1 + arc.metres);
                    heap.push(Reverse((then, arc.to)));
                }
            }
        }
        to.iter().map(|&t| Some(best[t]).filter(|b| b.0 != FAR)).collect()
    }

    fn at_least(&self, a: NodeId, b: NodeId, landmark: usize) -> u32 {
        let (a, b) = (self.times[a * self.landmarks + landmark], self.times[b * self.landmarks + landmark]);
        let after = if a[0] != FAR && b[0] != FAR { b[0].saturating_sub(a[0]) } else { 0 };
        let before = if a[1] != FAR && b[1] != FAR { a[1].saturating_sub(b[1]) } else { 0 };
        after.max(before)
    }

    /// The landmarks with the highest bounds between two nodes.
    fn best(&self, a: NodeId, b: NodeId) -> [usize; USED] {
        let mut order: Vec<usize> = (0..self.landmarks).collect();
        order.sort_by_key(|&k| Reverse(self.at_least(a, b, k)));
        std::array::from_fn(|i| order[i.min(order.len() - 1)])
    }
}

impl Search {
    pub fn new(net: &Network) -> Search {
        Search { best: vec![(FAR, 0, 0); net.nodes()], round: 0, heap: BinaryHeap::new() }
    }

    /// Quickest way from node to node and the time it takes. `time` tells what a link takes for
    /// somebody who enters it so long after the start, `Ms::MAX` if closed. It must not be less than in the empty network. None when there is no way.
    pub fn fastest(
        &mut self,
        net: &Network,
        guide: &Guide,
        from: NodeId,
        to: NodeId,
        time: impl Fn(LinkId, Ms) -> Ms,
    ) -> Option<(Ms, Vec<LinkId>)> {
        self.round += 1;
        self.heap.clear();
        self.best[from] = (0, self.round, usize::MAX);
        let landmarks = guide.best(from, to);
        let left = |node| landmarks.iter().map(|&k| guide.at_least(node, to, k)).max().unwrap_or(0);
        self.heap.push(Reverse((left(from), 0, from)));
        while let Some(Reverse((_, t, node))) = self.heap.pop() {
            if node == to {
                break;
            }
            if t > self.best[node].0 {
                continue;
            }
            for arc in guide.arcs_of(node) {
                let Ok(then) = u32::try_from(time(arc.link as usize, Ms::from(t)).saturating_add(Ms::from(t))) else { continue };
                let next = arc.to as usize;
                let seen = &mut self.best[next];
                if seen.1 != self.round || then < seen.0 {
                    *seen = (then, self.round, arc.link as usize);
                    self.heap.push(Reverse((then.saturating_add(left(next)), then, next)));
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
