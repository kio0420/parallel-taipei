//! Synthetic people with a plan for one weekday. Nobody here is real: they are drawn from totals
//! per district, carry no name or address, and their homes are random points on village streets.
//!
//! Whole numbers only. The same town and seed always give the same people.

/// Age groups; see `ages` in data/city/population/zones.json.gz.
pub const GROUPS: usize = 11;
/// First group that counts as grown up (18 and over).
const GROWN: usize = 4;
/// Groups at elementary, junior and senior school; older students go to college.
const PUPILS: [usize; 3] = [1, 2, 3];
const COLLEGE: usize = 3;

/// Minutes from midnight.
pub type Minute = u32;
const HOUR: Minute = 60;
pub const DAY_START: Minute = 4 * HOUR;
pub const DAY_END: Minute = 26 * HOUR;
/// `leave_work` counts people leaving metro stations; they left work about this much earlier.
const EXIT_AFTER_WORK: Minute = 25;

/// A place and how much it draws: jobs, shops, pupils.
pub type Weighted = (usize, u64);

#[derive(Clone, Debug, Default)]
pub struct Zone {
    pub people: [u64; GROUPS],
    pub students: [u64; GROUPS],
    pub workers: [u64; GROUPS],
    /// Households of 1, 2, … people.
    pub households: Vec<u64>,
    /// People, and the road points one may live at.
    pub villages: Vec<(u64, Vec<usize>)>,
    /// Workers going to each zone; the outside places come after the zones.
    pub work_to: Vec<u64>,
    /// The same for elementary, junior, senior and college.
    pub school_to: [Vec<u64>; 4],
    pub schools: [Vec<Weighted>; 4],
    pub work: Vec<Weighted>,
    pub shop: Vec<Weighted>,
    pub leisure: Vec<Weighted>,
    pub errand: Vec<Weighted>,
}

/// A neighbour whose people come in to work.
#[derive(Clone, Debug, Default)]
pub struct Outside {
    pub commuters: u64,
    pub work_to: Vec<u64>,
    pub points: Vec<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Town {
    pub zones: Vec<Zone>,
    pub outside: Vec<Outside>,
    /// Metres east and north of every road point.
    pub spots: Vec<(i32, i32)>,
    /// Weight of each hour of the day.
    pub arrive_work: Vec<u64>,
    pub leave_work: Vec<u64>,
}

#[derive(Clone, Copy, Debug)]
pub struct Guesses {
    /// One citizen stands for this many people.
    pub sample: u64,
    pub at_work_percent: u64,
    /// Outings per 1000 trips to work.
    pub shop: u64,
    pub errand: u64,
    pub leisure: u64,
    /// How much likelier somebody without work or school today is to go out for these.
    pub idle_weight: u64,
    /// A shop this much farther from home draws half as many. Errands go twice as far, leisure four times.
    pub halving_m: u64,
}

impl Default for Guesses {
    fn default() -> Self {
        // 14.3 and 16.8 trips per 44.2 to work are Taipei's survey of 2024; the rest are guesses.
        Guesses { sample: 10, at_work_percent: 90, shop: 324, errand: 380, leisure: 226, idle_weight: 3, halving_m: 500 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Home,
    Work,
    School,
    Shop,
    /// Errands and care: bank, doctor, visiting, bringing children.
    Errand,
    Leisure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Activity {
    pub kind: Kind,
    pub zone: usize,
    /// Road point.
    pub point: usize,
    /// When the person wants to be there, and to leave. Travel has to fit in between.
    pub from: Minute,
    pub until: Minute,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Neither,
    Student,
    Worker,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Citizen {
    /// Zone of the home; outside places are numbered after the zones.
    pub home: usize,
    pub household: u32,
    /// None for commuters from outside, whose age no source tells.
    pub age: Option<u8>,
    pub role: Role,
    /// Starts and ends at home.
    pub day: Vec<Activity>,
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % n
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i as u64 + 1) as usize);
        }
    }

    /// `n` draws from the weights, spread evenly so that each gets its share give or take one.
    fn spread(&mut self, n: usize, weights: impl Iterator<Item = u64> + Clone) -> Vec<usize> {
        let total: u128 = weights.clone().map(u128::from).sum();
        if n == 0 || total == 0 {
            return Vec::new();
        }
        let start = u128::from(self.below(1 << 32));
        let mut out = Vec::with_capacity(n);
        let mut passed = 0u128;
        for (i, w) in weights.enumerate() {
            passed += u128::from(w);
            // Draw k sits at (k + start / 2^32) / n of the total.
            while out.len() < n && ((out.len() as u128) << 32) + start < (passed * n as u128 * (1 << 32)).div_ceil(total) {
                out.push(i);
            }
        }
        self.shuffle(&mut out);
        out
    }

    fn one(&mut self, places: &[Weighted]) -> Option<usize> {
        let total: u64 = places.iter().map(|p| p.1).sum();
        let mut left = self.below(total.max(1));
        places
            .iter()
            .find(|p| {
                let hit = left < p.1;
                left = left.saturating_sub(p.1);
                hit
            })
            .map(|p| p.0)
    }

    /// A minute within an hour drawn by weight.
    fn clock(&mut self, hours: &[u64]) -> Minute {
        let hours: Vec<Weighted> = hours.iter().copied().enumerate().collect();
        self.one(&hours).unwrap_or(9) as Minute * HOUR + self.below(60) as Minute
    }

    fn between(&mut self, a: Minute, b: Minute) -> Minute {
        a + self.below(u64::from(b - a) + 1) as Minute
    }
}

/// `n / sample` of people, rounded up or down at random so that totals stay right on average.
fn thin(random: &mut Random, n: u64, sample: u64) -> usize {
    ((n + random.below(sample)) / sample) as usize
}

fn check(town: &Town, g: &Guesses) -> Result<(), String> {
    let all = town.zones.len() + town.outside.len();
    if g.sample == 0 || g.halving_m == 0 || g.at_work_percent > 100 {
        return Err("bad guesses".into());
    }
    let used = town.zones.iter().flat_map(|z| {
        let lived = z.villages.iter().flat_map(|v| v.1.iter().copied());
        let gone_to = [&z.work, &z.shop, &z.leisure, &z.errand].into_iter().chain(&z.schools);
        lived.chain(gone_to.flat_map(|p| p.iter().map(|w| w.0)))
    });
    if used.chain(town.outside.iter().flat_map(|o| o.points.iter().copied())).any(|p| p >= town.spots.len()) {
        return Err("a place that is not a road point".into());
    }
    for (i, z) in town.zones.iter().enumerate() {
        let bad = |what: &str| Err(format!("zone {i}: {what}"));
        if (0..GROUPS).any(|a| z.students[a] + z.workers[a] > z.people[a]) {
            return bad("more students and workers than people");
        }
        if z.work_to.len() != all || z.school_to.iter().any(|t| t.len() != town.zones.len()) {
            return bad("destinations do not fit the zones");
        }
        if z.people.iter().sum::<u64>() > 0 && !z.villages.iter().any(|v| v.0 > 0) {
            return bad("nowhere to live");
        }
        if z.villages.iter().any(|v| v.0 > 0 && v.1.is_empty())
            || (z.people.iter().sum::<u64>() > 0 && z.households.iter().sum::<u64>() == 0)
        {
            return bad("a village without streets, or no households");
        }
        if [&z.work, &z.shop, &z.leisure, &z.errand].iter().any(|p| p.iter().map(|w| w.1).sum::<u64>() == 0) {
            return bad("no places to go to");
        }
        for level in 0..4 {
            let pupils: u64 = town.zones.iter().map(|o| o.school_to[level][i]).sum();
            if pupils > 0 && z.schools[level].iter().map(|w| w.1).sum::<u64>() == 0 {
                return bad("pupils but no school");
            }
        }
    }
    if town.outside.iter().any(|o| o.work_to.len() != all || (o.commuters > 0 && o.points.is_empty())) {
        return Err("an outside place without points or destinations".into());
    }
    Ok(())
}

/// Household number of each person, given who is grown up. Everybody under 18 lives with an adult.
fn households(random: &mut Random, sizes: &[u64], grown: &[bool]) -> Vec<u32> {
    let people = grown.len();
    let adults = grown.iter().filter(|&&g| g).count();
    // By people rather than by household, so that sizes keep their share after thinning.
    let by_people: Vec<u64> = sizes.iter().enumerate().map(|(i, n)| n * (i as u64 + 1)).collect();
    let mut free = Vec::new();
    let mut waiting = vec![0usize; sizes.len()];
    for s in random.spread(people, by_people.iter().copied()) {
        waiting[s] += 1;
        if waiting[s] == s + 1 {
            free.push(s + 1);
            waiting[s] = 0;
        }
    }
    // What does not fill a household of its size forms smaller ones.
    free.extend(waiting.into_iter().filter(|&n| n > 0));
    // Every household needs an adult: too many households means joining the last ones.
    while free.len() > adults.max(1) {
        let n = free.pop().unwrap_or(0);
        free[0] += n;
    }
    random.shuffle(&mut free);
    let mut slots: Vec<u32> = free.iter().enumerate().flat_map(|(h, &n)| std::iter::repeat_n(h as u32, n - 1)).collect();
    random.shuffle(&mut slots);
    let mut heads = 0..free.len() as u32;
    let mut out = vec![0; people];
    // One adult per household; everybody else fills the free places.
    let mut rest = Vec::new();
    for (i, &g) in grown.iter().enumerate() {
        match if g { heads.next() } else { None } {
            Some(h) => out[i] = h,
            None => rest.push(i),
        }
    }
    for (i, h) in rest.into_iter().zip(slots) {
        out[i] = h;
    }
    out
}

fn school_hours(random: &mut Random, level: usize) -> (Minute, Minute) {
    match level {
        0 => (random.between(7 * HOUR + 30, 7 * HOUR + 50), 16 * HOUR),
        1 => (random.between(7 * HOUR + 20, 7 * HOUR + 40), 17 * HOUR),
        2 => (random.between(7 * HOUR + 40, 8 * HOUR + 10), 17 * HOUR),
        _ => {
            let from = random.between(8 * HOUR, 11 * HOUR);
            (from, from + random.between(5 * HOUR, 8 * HOUR))
        }
    }
}

/// Makes the people of a town, zone by zone, and gives each a plan for the day.
pub fn populate(town: &Town, g: &Guesses, seed: u64) -> Result<Vec<Citizen>, String> {
    check(town, g)?;
    let random = &mut Random(seed);
    let mut out: Vec<Citizen> = Vec::new();
    let mut household = 0u32;
    let mut commuting = 0u64;
    for (z, zone) in town.zones.iter().enumerate() {
        // One entry per person: age, role, level of school.
        let mut people: Vec<(usize, Role)> = Vec::new();
        for age in 0..GROUPS {
            let count = thin(random, zone.people[age], g.sample);
            let neither = zone.people[age] - zone.students[age] - zone.workers[age];
            for r in random.spread(count, [neither, zone.students[age], zone.workers[age]].into_iter()) {
                people.push((age, [Role::Neither, Role::Student, Role::Worker][r]));
            }
        }
        random.shuffle(&mut people);
        let grown: Vec<bool> = people.iter().map(|p| p.0 >= GROWN).collect();
        let of = households(random, &zone.households, &grown);
        let homes = of.iter().max().map_or(0, |&h| h as usize + 1);
        let villages = random.spread(homes, zone.villages.iter().map(|v| v.0));
        let homes: Vec<usize> = villages
            .into_iter()
            .map(|v| {
                let points = &zone.villages[v].1;
                points[random.below(points.len() as u64) as usize]
            })
            .collect();

        // Destinations are dealt out per zone, so that each gets its share.
        let level = |p: &(usize, Role)| (p.1 == Role::Student).then(|| PUPILS.iter().position(|&a| a == p.0).unwrap_or(COLLEGE));
        let mut going_to_work: Vec<bool> = Vec::new();
        let working = people.iter().filter(|p| p.1 == Role::Worker).count();
        going_to_work
            .extend(random.spread(working, [100 - g.at_work_percent, g.at_work_percent].into_iter()).iter().map(|&x| x == 1));
        let commuters = going_to_work.iter().filter(|&&x| x).count();
        commuting += commuters as u64;
        let mut work_to = random.spread(commuters, zone.work_to.iter().copied()).into_iter();
        let mut going_to_work = going_to_work.into_iter();
        let mut school_to: Vec<_> = (0..4)
            .map(|l| {
                let pupils = people.iter().filter(|p| level(p) == Some(l)).count();
                random.spread(pupils, zone.school_to[l].iter().copied()).into_iter()
            })
            .collect();
        for (p, h) in people.iter().zip(of) {
            let home = Activity { kind: Kind::Home, zone: z, point: homes[h as usize], from: DAY_START, until: DAY_END };
            let away = if let Some(l) = level(p) {
                school_to[l].next().map(|to| {
                    let (from, until) = school_hours(random, l);
                    // Children go to a school near home: the nearest of three draws.
                    let draws = if l < 2 { 3 } else { 1 };
                    let drawn = (0..draws).filter_map(|_| random.one(&town.zones[to].schools[l]));
                    (Kind::School, to, drawn.min_by_key(|&s| (metres(town, home.point, s), s)), from, until)
                })
            } else if p.1 == Role::Worker && going_to_work.next() == Some(true) {
                work_to.next().map(|to| work(random, town, to))
            } else {
                None
            };
            out.push(Citizen { home: z, household: household + h, age: Some(p.0 as u8), role: p.1, day: plan(home, away)? });
        }
        household += homes.len() as u32;
    }
    outings(random, town, g, commuting, &mut out);
    for (i, o) in town.outside.iter().enumerate() {
        let count = thin(random, o.commuters, g.sample);
        for to in random.spread(count, o.work_to.iter().copied()) {
            let point = o.points[random.below(o.points.len() as u64) as usize];
            let z = town.zones.len() + i;
            let home = Activity { kind: Kind::Home, zone: z, point, from: DAY_START, until: DAY_END };
            let day = plan(home, Some(work(random, town, to)))?;
            out.push(Citizen { home: z, household, age: None, role: Role::Worker, day });
            household += 1;
        }
    }
    Ok(out)
}

type Away = (Kind, usize, Option<usize>, Minute, Minute);

fn work(random: &mut Random, town: &Town, to: usize) -> Away {
    let point = match town.zones.get(to) {
        Some(zone) => random.one(&zone.work),
        None => {
            let points = &town.outside[to - town.zones.len()].points;
            (!points.is_empty()).then(|| points[random.below(points.len() as u64) as usize])
        }
    };
    let from = random.clock(&town.arrive_work);
    // Hours are drawn on their own; a day at work lasts at least seven hours.
    let until = (0..20)
        .map(|_| random.clock(&town.leave_work).saturating_sub(EXIT_AFTER_WORK))
        .find(|&t| t >= from + 7 * HOUR)
        .unwrap_or(from + 9 * HOUR);
    (Kind::Work, to, point, from, until)
}

fn plan(home: Activity, away: Option<Away>) -> Result<Vec<Activity>, String> {
    let Some((kind, zone, point, from, until)) = away else { return Ok(vec![home]) };
    let point = point.ok_or(format!("zone {zone}: no place for {kind:?}"))?;
    Ok(vec![Activity { until: from, ..home }, Activity { kind, zone, point, from, until }, Activity { from: until, ..home }])
}

/// Shopping, errands and leisure, in number tied to the trips to work.
fn outings(random: &mut Random, town: &Town, g: &Guesses, commuting: u64, people: &mut [Citizen]) {
    // Grown-ups, and the oldest pupils, whom the survey also asks.
    let able: Vec<usize> = (0..people.len()).filter(|&i| people[i].age >= Some(3)).collect();
    let free = |c: &Citizen| c.day.len() == 1;
    let count = |per_thousand: u64| (commuting * per_thousand / 1000) as usize;
    let mut wanted: Vec<Kind> = Vec::new();
    for (kind, n) in [(Kind::Shop, g.shop), (Kind::Errand, g.errand), (Kind::Leisure, g.leisure)] {
        wanted.extend(std::iter::repeat_n(kind, count(n)));
    }
    random.shuffle(&mut wanted);
    // Where people go: opportunities in each block, halved for every so many metres from home.
    let kinds = [(Kind::Shop, 1), (Kind::Errand, 2), (Kind::Leisure, 4)];
    let blocks = kinds.map(|(kind, far)| Blocks::new(town, kind, g.halving_m * far));
    let mut pulls = std::collections::BTreeMap::new();
    let takers = random.spread(wanted.len(), able.iter().map(|&i| if free(&people[i]) { g.idle_weight } else { 1 }));
    let mut taken = vec![0u32; able.len()];
    for (kind, who) in wanted.into_iter().zip(takers) {
        let c = &mut people[able[who]];
        let which = kinds.iter().position(|k| k.0 == kind).expect("only these are wanted");
        let near = block(town.spots[c.day[0].point]);
        let weights: &Vec<Weighted> = pulls.entry((near, which)).or_insert_with(|| blocks[which].pull(near));
        let Some(there) = random.one(weights) else { continue };
        let Some(place) = random.one(&blocks[which].places[there].1) else { continue };
        let (zone, point) = blocks[which].known[place];
        let long = match kind {
            Kind::Shop => random.between(30, 90),
            Kind::Errand => random.between(30, 120),
            _ => random.between(60, 180),
        };
        let away_all_day = c.day.iter().any(|a| matches!(a.kind, Kind::Work | Kind::School));
        // Without work: any time from 9, a second outing after the first. With it: on the way home.
        let earliest = match (away_all_day, taken[who]) {
            (true, 0) => c.day[c.day.len() - 1].from + 30,
            (false, 0) => random.between(9 * HOUR, 17 * HOUR),
            _ => c.day[c.day.len() - 1].from + random.between(60, 120),
        };
        if earliest + long > 23 * HOUR {
            continue;
        }
        taken[who] += 1;
        let stop = Activity { kind, zone, point, from: earliest, until: earliest + long };
        let last = c.day.len() - 1;
        if away_all_day && taken[who] == 1 {
            c.day.insert(last, stop);
            c.day[last + 1].from = stop.until;
        } else {
            let home = c.day[last];
            c.day[last].until = stop.from;
            c.day.push(stop);
            c.day.push(Activity { from: stop.until, ..home });
        }
    }
}

fn metres(town: &Town, a: usize, b: usize) -> u64 {
    apart(town.spots[a], town.spots[b])
}

fn apart(a: (i32, i32), b: (i32, i32)) -> u64 {
    let (x, y) = (i64::from(a.0 - b.0), i64::from(a.1 - b.1));
    ((x * x + y * y) as u64).isqrt()
}

const BLOCK_M: i32 = 400;

fn block(at: (i32, i32)) -> (i32, i32) {
    (at.0.div_euclid(BLOCK_M), at.1.div_euclid(BLOCK_M))
}

/// Places of one kind, by square block.
struct Blocks {
    /// Zone and road point of every place.
    known: Vec<(usize, usize)>,
    /// Block, and its places with their weights.
    places: Vec<((i32, i32), Vec<Weighted>)>,
    halving_m: u64,
}

impl Blocks {
    fn new(town: &Town, kind: Kind, halving_m: u64) -> Blocks {
        let mut known = Vec::new();
        let mut by_block = std::collections::BTreeMap::<_, Vec<Weighted>>::new();
        for (z, zone) in town.zones.iter().enumerate() {
            for &(point, weight) in places(zone, kind) {
                by_block.entry(block(town.spots[point])).or_default().push((known.len(), weight));
                known.push((z, point));
            }
        }
        Blocks { known, places: by_block.into_iter().collect(), halving_m }
    }

    /// Weight of every block for somebody living in block `home`.
    fn pull(&self, home: (i32, i32)) -> Vec<Weighted> {
        // 65536 / 2^(k/8)
        const EIGHTHS: [u64; 8] = [65_536, 60_097, 55_109, 50_535, 46_341, 42_495, 38_968, 35_734];
        self.places
            .iter()
            .enumerate()
            .map(|(i, (at, places))| {
                let eighths = apart(home, *at) * BLOCK_M as u64 * 8 / self.halving_m;
                let weight: u64 = places.iter().map(|p| p.1).sum();
                (i, ((weight * EIGHTHS[(eighths % 8) as usize]) << 16) >> (eighths / 8).min(48))
            })
            .collect()
    }
}

fn places(zone: &Zone, kind: Kind) -> &[Weighted] {
    match kind {
        Kind::Shop => &zone.shop,
        Kind::Errand => &zone.errand,
        Kind::Leisure => &zone.leisure,
        _ => &zone.work,
    }
}

/// The zone where somebody plans to spend most of the time between two moments. Time on the way
/// counts for the place they leave.
pub fn mostly_at(c: &Citizen, from: Minute, until: Minute) -> usize {
    let mut spent: Vec<(usize, Minute)> = Vec::new();
    for (i, a) in c.day.iter().enumerate() {
        let end = c.day.get(i + 1).map_or(DAY_END, |b| b.from);
        let here = end.min(until).saturating_sub(a.from.max(from));
        match spent.iter_mut().find(|s| s.0 == a.zone) {
            Some(s) => s.1 += here,
            None => spent.push((a.zone, here)),
        }
    }
    spent.iter().max_by_key(|s| s.1).map_or(c.home, |s| s.0)
}

#[cfg(test)]
mod tests;
