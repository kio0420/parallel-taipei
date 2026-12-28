//! The town as one list of whole numbers, small when compressed: every column on its own, and
//! columns that go up as steps.

use city_trips::Pattern;

use crate::{Cell, Parts, Town};

/// Changes whenever the order below does.
const KIND: i32 = 1_905;

#[derive(Default)]
struct Out(Vec<i32>);

impl Out {
    fn one(&mut self, v: usize) {
        self.0.push(v as i32);
    }

    fn list(&mut self, v: impl Iterator<Item = i64>) {
        let at = self.0.len();
        self.0.push(0);
        self.0.extend(v.map(|x| x as i32));
        self.0[at] = (self.0.len() - at - 1) as i32;
    }

    fn steps(&mut self, v: impl Iterator<Item = i64>) {
        let mut last = 0;
        self.list(v.map(|x| x - std::mem::replace(&mut last, x)));
    }
}

struct In<'a>(&'a [i32]);

impl In<'_> {
    fn one(&mut self) -> Result<usize, String> {
        let (v, rest) = self.0.split_first().ok_or("the file ends too soon")?;
        self.0 = rest;
        usize::try_from(*v).map_err(|_| "a negative number".to_string())
    }

    fn list(&mut self) -> Result<Vec<i32>, String> {
        let n = self.one()?;
        if n > self.0.len() {
            return Err("the file ends too soon".into());
        }
        let (v, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(v.to_vec())
    }

    fn steps(&mut self) -> Result<Vec<i32>, String> {
        let mut sum = 0i32;
        Ok(self.list()?.into_iter().map(|d| (sum = sum.wrapping_add(d), sum).1).collect())
    }

    fn sizes(&mut self) -> Result<Vec<u32>, String> {
        self.list()?.into_iter().map(|v| u32::try_from(v).map_err(|_| "a negative number".to_string())).collect()
    }
}

const SHARE: f64 = 1000.0;
const MINUTE: f64 = 10.0;

type Column = (fn(&Cell) -> f64, f64);

const COLUMNS: [Column; 9] = [
    (|c| c.journeys, 1.0),
    (|c| c.bound, SHARE),
    (|c| c.swing, SHARE),
    (|c| c.metro, SHARE),
    (|c| c.bus, SHARE),
    (|c| c.pays, SHARE),
    (|c| c.felt, MINUTE),
    (|c| c.level_bus, MINUTE),
    (|c| c.level_metro, MINUTE),
];

/// The parts as bytes, for `Town::unpack`.
pub fn pack(p: &Parts) -> Vec<u8> {
    let mut o = Out::default();
    o.0.push(KIND);
    o.one(p.each as usize);
    o.one((p.scale * 1e6).round() as usize);
    o.list(p.periods.iter().flat_map(|x| [i64::from(x.0), i64::from(x.1)]));
    for spots in [&p.stops, &p.nodes] {
        o.steps(spots.iter().map(|s| i64::from(s.0)));
        o.steps(spots.iter().map(|s| i64::from(s.1)));
    }
    o.one(p.stations);
    o.list(p.patterns.iter().map(|x| x.platform.map_or(-1, |v| v as i64)));
    o.list(p.routes.iter().map(|x| x.map_or(-1, i64::from)));
    o.list(p.patterns.iter().map(|x| x.stops.len() as i64));
    o.steps(p.patterns.iter().flat_map(|x| x.stops.iter().map(|s| *s as i64)));
    for t in 0..p.periods.len() {
        o.list(p.patterns.iter().map(|x| i64::from(x.headway[t])));
        o.list(p.patterns.iter().flat_map(|x| x.seconds[t].iter().map(|s| i64::from(*s))));
    }
    o.list(p.transfers.iter().flat_map(|x| [x.0 as i64, x.1 as i64, i64::from(x.2)]));
    o.steps(p.roads.iter().map(|r| i64::from(r.0)));
    o.list(p.roads.iter().map(|r| i64::from(r.1) - i64::from(r.0)));
    o.list(p.roads.iter().map(|r| i64::from(r.2)));
    o.list(p.roads.iter().map(|r| i64::from(r.3)));
    o.list(p.halt_s.iter().map(|v| i64::from(*v)));
    o.list(p.pace.iter().flat_map(|x| [i64::from(x.0 .0), i64::from(x.0 .1)]));
    o.list(p.pace.iter().flat_map(|x| x.1.iter().map(|v| i64::from(*v))));
    o.list(p.zones.iter().map(|z| z.len() as i64));
    o.steps(p.zones.iter().flatten().map(|s| i64::from(s.0)));
    o.steps(p.zones.iter().flatten().map(|s| i64::from(s.1)));
    o.list(p.cells.iter().map(|c| i64::from(c.period)));
    o.steps(p.cells.iter().map(|c| i64::from(c.from)));
    o.steps(p.cells.iter().map(|c| i64::from(c.to)));
    for (value, unit) in COLUMNS {
        o.list(p.cells.iter().map(|c| (value(c) * unit).round() as i64));
    }
    o.0.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// The parts from what `pack` made.
pub fn unpack(bytes: &[u8]) -> Result<Parts, String> {
    let all: Vec<i32> = bytes.as_chunks::<4>().0.iter().map(|b| i32::from_le_bytes(*b)).collect();
    let mut i = In(&all);
    if i.one()? != KIND as usize || !bytes.len().is_multiple_of(4) {
        return Err("not a town of this version".into());
    }
    let each = i.one()? as u32;
    let scale = i.one()? as f64 / 1e6;
    let periods: Vec<(u32, u32)> = i.sizes()?.as_chunks::<2>().0.iter().map(|p| (p[0], p[1])).collect();
    let mut spots = || Ok::<_, String>(i.steps()?.into_iter().zip(i.steps()?).collect::<Vec<_>>());
    let (stops, nodes) = (spots()?, spots()?);
    let stations = i.one()?;
    let platforms = i.list()?;
    let routes = i.list()?.into_iter().map(|v| u32::try_from(v).ok()).collect();
    let sizes = i.sizes()?;
    let calls = i.steps()?;
    let mut at = 0;
    let mut patterns = Vec::with_capacity(sizes.len());
    for (&n, &platform) in sizes.iter().zip(&platforms) {
        let own = calls.get(at..at + n as usize).ok_or("a line without its stops")?;
        at += n as usize;
        let stops = own.iter().map(|&s| s as usize).collect();
        patterns.push(Pattern { platform: usize::try_from(platform).ok(), stops, seconds: Vec::new(), headway: Vec::new() });
    }
    for _ in &periods {
        let headway = i.sizes()?;
        let seconds = i.sizes()?;
        let mut at = 0;
        for (p, h) in patterns.iter_mut().zip(headway) {
            let n = p.stops.len().saturating_sub(1);
            p.headway.push(h);
            p.seconds.push(seconds.get(at..at + n).ok_or("a line without its times")?.to_vec());
            at += n;
        }
    }
    let transfers = i.sizes()?.as_chunks::<3>().0.iter().map(|t| (t[0] as usize, t[1] as usize, t[2])).collect();
    let from = i.steps()?;
    let ahead = i.list()?;
    let (metres, tenths) = (i.sizes()?, i.sizes()?);
    if from.len() != ahead.len() || from.len() != metres.len() || from.len() != tenths.len() {
        return Err("roads of different lengths".into());
    }
    let roads = (0..from.len()).map(|r| (from[r] as u32, (from[r] + ahead[r]) as u32, metres[r], tenths[r])).collect();
    let halt_s = i.sizes()?;
    let places = i.list()?;
    let paces = i.sizes()?;
    let pace =
        places.as_chunks::<2>().0.iter().zip(paces.chunks_exact(periods.len().max(1))).map(|(p, v)| ((p[0], p[1]), v.to_vec()));
    let pace = pace.collect();
    let sizes = i.sizes()?;
    let mut places = i.steps()?.into_iter().zip(i.steps()?);
    let zones: Vec<Vec<_>> = sizes.iter().map(|&n| places.by_ref().take(n as usize).collect()).collect();
    let (periods_of, from, to) = (i.sizes()?, i.steps()?, i.steps()?);
    if from.len() != to.len() || from.len() != periods_of.len() {
        return Err("columns of different lengths".into());
    }
    let mut cells: Vec<Cell> = (0..from.len())
        .map(|k| Cell { period: periods_of[k], from: from[k] as u32, to: to[k] as u32, ..Cell::default() })
        .collect();
    for (k, (_, unit)) in COLUMNS.iter().enumerate() {
        let column = i.list()?;
        if column.len() != cells.len() {
            return Err("columns of different lengths".into());
        }
        for (c, v) in cells.iter_mut().zip(column) {
            let v = f64::from(v) / unit;
            *[
                &mut c.journeys,
                &mut c.bound,
                &mut c.swing,
                &mut c.metro,
                &mut c.bus,
                &mut c.pays,
                &mut c.felt,
                &mut c.level_bus,
                &mut c.level_metro,
            ][k] = v;
        }
    }
    Ok(Parts { each, periods, stops, stations, patterns, transfers, routes, nodes, roads, halt_s, pace, zones, cells, scale })
}

impl Town {
    pub fn unpack(bytes: &[u8]) -> Result<Town, String> {
        Town::new(unpack(bytes)?)
    }
}
