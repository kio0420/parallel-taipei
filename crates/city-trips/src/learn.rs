//! Repeating the day: some people look at what the roads took last time and choose again how, which
//! way and when to go, until nothing much changes any more.

use city_core::{
    simulate_routes, Closure, Guide, Kind, LinkId, Mode, Ms, Network, NodeId, Profile, Search, Traffic, Trip, Watch,
};

use crate::{choose, shared, Random, Taste, Tour, Way, Weights, WAYS};

/// What a car or motorcycle costs somebody besides the time on the road.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drive {
    /// `Way::Car` or `Way::CarPassenger`, or those for motorcycles.
    pub way: Way,
    /// Felt minutes for money, getting to the vehicle and parking.
    pub extra: f64,
    /// Real time for parking and the last steps, before being there.
    pub park: Ms,
}

/// What a leg of a tour needs besides its options: where, and when.
#[derive(Clone, Debug, PartialEq)]
pub struct Stage {
    pub from: NodeId,
    pub to: NodeId,
    /// When to be there, or when to set out.
    pub at: Ms,
    pub to_be_there: bool,
    pub drives: [Option<Drive>; 2],
}

/// What people do, by leg of all tours one after the other.
#[derive(Clone, Debug, PartialEq)]
pub struct Plans {
    pub way: Vec<Way>,
    /// For those who drive themselves: links, and when to set out.
    pub roads: Vec<Vec<LinkId>>,
    pub start: Vec<Ms>,
    /// Expected time on the road by car and by motorcycle, where looked up.
    pub expected: Vec<[Option<Ms>; 2]>,
}

/// The place where all this happens. It does not change from day to day.
pub struct Place<'a> {
    pub net: &'a Network,
    /// For cars and for motorcycles.
    pub guides: [&'a Guide; 2],
    pub traffic: Traffic,
    pub closures: &'a [Closure],
}

#[derive(Clone, Copy, Debug)]
pub struct Learning {
    /// Percent of the tours that choose again: at first, and at last.
    pub first: f64,
    pub last: f64,
    /// Rounds with `first`; after them the share falls like 1/n.
    pub steady: usize,
    pub most: usize,
    /// Go on for this many rounds even when stable, to compare with others that took as long.
    pub least: usize,
    /// Also choose another kind of travel, not only the way and the time.
    pub modes: bool,
    /// How much the newest day counts in what people expect, percent; the rest is older days.
    pub newest: u64,
    pub seed: u64,
}

impl Default for Learning {
    fn default() -> Self {
        Learning { first: 10.0, last: 3.0, steady: 20, most: 40, least: 0, modes: true, newest: 30, seed: 1 }
    }
}

/// What one repetition of the day was like.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Round {
    pub drivers: usize,
    pub arrived: usize,
    /// Mean minutes on the road, waiting at the roadside included, and on empty roads.
    pub minutes: f64,
    pub empty_minutes: f64,
    /// Percent of legs by each way.
    pub shares: [f64; WAYS],
    pub squeezed: u64,
    pub circles: u64,
    pub last_arrival: Ms,
    /// Percent of the tours that chose again afterwards.
    pub chose: f64,
    /// How much sooner they would have been on the best road, percent of what it takes.
    pub gap: f64,
    /// Percent of their legs that would have to change kind to match what they choose now. This does
    /// not get smaller just because fewer people choose again.
    pub drift: f64,
    pub stable: bool,
}

/// Rounds compared with as many before them.
const LOOK: usize = 4;
/// Largest changes that count as none: percent of the minutes, points of a share, and points between
/// what people do and what they would choose.
const STEADY: [f64; 3] = [2.0, 0.3, 2.0];
/// The time to gain is small, percent, or at least no longer falls by a tenth. Chance keeps it above
/// zero, the more so the smaller the sample, so it is always reported as well.
const LITTLE_TO_GAIN: f64 = 5.0;

/// Times, shares and choices no longer change, and not only because fewer people choose again.
fn stable(rounds: &[Round]) -> bool {
    if rounds.len() < 2 * LOOK {
        return false;
    }
    let (before, now) = rounds[rounds.len() - 2 * LOOK..].split_at(LOOK);
    let mean = |r: &[Round], f: &dyn Fn(&Round) -> f64| r.iter().map(f).sum::<f64>() / LOOK as f64;
    let (a, b) = (mean(before, &|r| r.minutes), mean(now, &|r| r.minutes));
    let gain = (mean(before, &|r| r.gap), mean(now, &|r| r.gap));
    (a - b).abs() * 100.0 <= STEADY[0] * b
        && (0..WAYS).all(|w| (mean(before, &|r| r.shares[w]) - mean(now, &|r| r.shares[w])).abs() <= STEADY[1])
        && (gain.1 <= LITTLE_TO_GAIN || gain.1 > 0.9 * gain.0)
        && mean(now, &|r| r.drift) <= STEADY[2]
}

const MODES: [Mode; 2] = [Mode::Car, Mode::Motorcycle];

fn driven(way: Way) -> Option<usize> {
    match way {
        Way::Car => Some(0),
        Way::Motorcycle => Some(1),
        _ => None,
    }
}

/// What people know about the roads from the days before, and how many days these were.
#[derive(Clone)]
pub struct Past {
    pub profile: Profile,
    pub days: usize,
}

/// Repeats the day until it is stable or `most` rounds are over. Without a `past` people know nothing
/// but the first day; when something changes in a town they know, they must not forget the rest. `tours` get the times people
/// expect at the end. `forced` tours choose again after the first day in any case. `told` hears of every
/// round, with the plans it ran and when each leg arrived, if it was driven and did. The last round reports on the plans returned,
/// together with what people then know about the roads.
#[allow(clippy::too_many_arguments)]
pub fn learn(
    place: &Place,
    tours: &mut [Tour],
    stages: &[Stage],
    weights: &[Weights],
    taste: &Taste,
    plans: &mut Plans,
    how: &Learning,
    past: Option<&Past>,
    forced: &dyn Fn(usize) -> bool,
    mut told: impl FnMut(&Round, &Plans, &[Option<Ms>]),
) -> Result<(Vec<Round>, Past), String> {
    let mut first = Vec::with_capacity(tours.len());
    let mut legs = 0;
    for t in tours.iter() {
        first.push(legs);
        legs += t.legs.len();
    }
    if [stages.len(), plans.way.len(), plans.roads.len(), plans.start.len(), plans.expected.len()] != [legs; 5] {
        return Err("tours, stages and plans do not fit together".into());
    }
    let mut rounds: Vec<Round> = Vec::new();
    let mut known = past.map(|p| p.profile.clone());
    let days = past.map_or(0, |p| p.days);
    loop {
        let (mut round, mut profile, arrived) = one_day(place, plans)?;
        if let Some(before) = &known {
            profile.blend(before, how.newest);
        }
        let n = rounds.len();
        let share = if n < how.steady { how.first } else { (how.first * how.steady as f64 / (n + 1) as f64).max(how.last) };
        // Everybody draws for themselves, so the order of work does not matter.
        let luck = |i: usize| Random(how.seed ^ (((days + n) as u64 + 1) << 40) ^ (i as u64).wrapping_mul(0x9E37_79B9));
        // Who finds the road closed thinks again in any case.
        let shut = |i: usize| {
            (first[i]..first[i] + tours[i].legs.len())
                .any(|j| driven(plans.way[j]).is_some_and(|m| profile.along(MODES[m], &plans.roads[j], plans.start[j]).is_none()))
        };
        let again: Vec<usize> =
            (0..tours.len()).filter(|&i| luck(i).part() * 100.0 < share || (n == 0 && forced(i)) || shut(i)).collect();
        const PART: usize = 100;
        let seen: &[Tour] = tours;
        let new = shared(
            again.len().div_ceil(PART),
            || Search::new(place.net),
            |k, search| {
                let part = again[k * PART..].iter().take(PART);
                part.map(|&i| {
                    let mut random = luck(i);
                    random.number();
                    let legs = first[i]..first[i] + seen[i].legs.len();
                    rethink(
                        place,
                        &profile,
                        search,
                        &seen[i],
                        &stages[legs.clone()],
                        plans,
                        legs.start,
                        weights,
                        taste,
                        how,
                        &mut random,
                    )
                })
                .collect::<Vec<_>>()
            },
        );
        let new: Vec<Thought> = new.into_iter().flatten().collect();
        round.chose = 100.0 * again.len() as f64 / tours.len().max(1) as f64;
        let (now, best) = new.iter().fold((0, 0), |s, t| (s.0 + t.now, s.1 + t.best));
        round.gap = 100.0 * (now.saturating_sub(best)) as f64 / best.max(1) as f64;
        let mut change = [0i64; WAYS];
        let mut count = 0;
        for (&i, t) in again.iter().zip(&new) {
            for (k, w) in t.way.iter().enumerate() {
                change[*w as usize] += 1;
                change[plans.way[first[i] + k] as usize] -= 1;
                count += 1;
            }
        }
        round.drift = 50.0 * change.iter().map(|c| c.abs()).sum::<i64>() as f64 / f64::from(count.max(1));
        rounds.push(round);
        let done = stable(&rounds);
        let last = rounds.last_mut().expect("just added");
        last.stable = done;
        told(last, plans, &arrived);
        if (done && rounds.len() >= how.least) || rounds.len() >= how.most {
            let days = days + rounds.len();
            return Ok((rounds, Past { profile, days }));
        }
        known = Some(profile);
        for (i, t) in again.into_iter().zip(new) {
            tours[i] = t.tour;
            for (k, (way, (road, start, expected))) in t.way.into_iter().zip(t.legs).enumerate() {
                let j = first[i] + k;
                (plans.way[j], plans.roads[j], plans.start[j], plans.expected[j]) = (way, road, start, expected);
            }
        }
    }
}

/// Runs the plans once. Also tells when each leg arrived, for those who drove.
fn one_day(place: &Place, plans: &Plans) -> Result<(Round, Profile, Vec<Option<Ms>>), String> {
    let net = place.net;
    let mut trips = Vec::new();
    let mut routes = Vec::new();
    let mut legs = Vec::new();
    let mut arrived = vec![None; plans.way.len()];
    let mut round = Round::default();
    for (j, way) in plans.way.iter().enumerate() {
        round.shares[*way as usize] += 100.0 / plans.way.len() as f64;
        if let (Some(k), [origin, rest @ ..]) = (driven(*way), &plans.roads[j][..]) {
            round.empty_minutes += plans.roads[j].iter().map(|&l| net.links()[l].free_flow()).sum::<Ms>() as f64;
            let dest = *rest.last().unwrap_or(origin);
            trips.push(Trip { depart: plans.start[j], mode: MODES[k], origin: *origin, dest });
            routes.push(rest.to_vec());
            legs.push(j);
        }
    }
    round.drivers = trips.len();
    let mut watch = Watch::new(net, trips.len());
    let mut total = 0;
    let done = simulate_routes(net, &trips, Some(routes), place.closures, place.traffic, &mut |r| {
        watch.see(&r, &trips);
        if r.kind == Kind::Arrive {
            total += r.time - trips[r.vehicle].depart;
            round.arrived += 1;
            round.last_arrival = r.time;
            arrived[legs[r.vehicle]] = Some(r.time);
        }
    })?;
    (round.circles, round.squeezed) = done;
    round.minutes = total as f64 / 60_000.0 / round.arrived.max(1) as f64;
    round.empty_minutes /= 60_000.0 * trips.len().max(1) as f64;
    Ok((round, watch.profile(net, place.closures), arrived))
}

/// Links, when to set out, and the times expected by car and motorcycle.
type NewLeg = (Vec<LinkId>, Ms, [Option<Ms>; 2]);

struct Thought {
    tour: Tour,
    way: Vec<Way>,
    legs: Vec<NewLeg>,
    /// Time of the road taken so far, and of the best one, setting out at the same time.
    now: Ms,
    best: Ms,
}

/// One tour looks up every road again and chooses.
#[allow(clippy::too_many_arguments)]
fn rethink(
    place: &Place,
    profile: &Profile,
    search: &mut Search,
    tour: &Tour,
    stages: &[Stage],
    plans: &Plans,
    first: usize,
    weights: &[Weights],
    taste: &Taste,
    how: &Learning,
    random: &mut Random,
) -> Thought {
    let mut tour = tour.clone();
    let old = &plans.way[first..first + stages.len()];
    let (mut now, mut best) = (0, 0);
    // When to set out, how long it takes and by which links, by car and by motorcycle.
    type Found = [Option<(Ms, Ms, Vec<LinkId>)>; 2];
    let mut found: Vec<Found> = vec![[None, None]; stages.len()];
    for (k, stage) in stages.iter().enumerate() {
        for (m, mode) in MODES.into_iter().enumerate() {
            let Some(drive) = stage.drives[m] else { continue };
            let uses = driven(old[k]) == Some(m);
            if !how.modes && !uses {
                continue;
            }
            let latest = stage.at.saturating_sub(drive.park);
            // Look from the time they set out so far, or would have.
            let mut start = match (uses, stage.to_be_there) {
                (true, _) => plans.start[first + k],
                (false, true) => latest.saturating_sub(plans.expected[first + k][m].unwrap_or(0)),
                (false, false) => stage.at,
            };
            let mut way =
                search.fastest(place.net, place.guides[m], stage.from, stage.to, |l, t| profile.time(mode, l, start + t));
            if let (true, Some(b)) = (uses, &way) {
                if let Some(a) = profile.along(mode, &plans.roads[first + k], start) {
                    now += a.max(b.0);
                    best += b.0;
                }
            }
            if let (true, Some(w)) = (stage.to_be_there, &mut way) {
                // Setting out when that way gets them there in time.
                let better = latest.saturating_sub(w.0);
                if let Some(t) = profile.along(mode, &w.1, better) {
                    (start, w.0) = (better, t);
                }
            }
            tour.legs[k].options[drive.way as usize].minutes =
                way.as_ref().map_or(f32::INFINITY, |w| (w.0 as f64 / 60_000.0 + drive.extra) as f32);
            found[k][m] = way.map(|w| (start, w.0, w.1));
        }
    }
    let way = if how.modes { choose(&tour, &weights[tour.group], taste, random) } else { old.to_vec() };
    let legs = way.iter().zip(found).enumerate().map(|(k, (w, found))| {
        let expected = std::array::from_fn(|m| found[m].as_ref().map(|f| f.1).or(plans.expected[first + k][m]));
        match driven(*w).map(|m| found.into_iter().nth(m).flatten()) {
            Some(Some((start, _, road))) => (road, start, expected),
            // No way there at the moment: try as before.
            Some(None) => (plans.roads[first + k].clone(), plans.start[first + k], expected),
            None => (Vec::new(), plans.start[first + k], expected),
        }
    });
    let legs = legs.collect();
    Thought { tour, way, legs, now, best }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_means_that_nothing_moves_any_more() {
        let still = |i: usize| Round { minutes: 20.0 + (i % 2) as f64 * 0.2, gap: 30.0, drift: 1.0, ..Round::default() };
        let days = |change: &dyn Fn(usize, &mut Round)| {
            let mut rounds: Vec<Round> = (0..8).map(still).collect();
            rounds.iter_mut().enumerate().for_each(|(i, r)| change(i, r));
            stable(&rounds)
        };
        assert!(days(&|_, _| {}));
        assert!(!stable(&(0..7).map(still).collect::<Vec<_>>()), "too early to say");
        assert!(!days(&|i, r| r.minutes -= i as f64 * 0.2), "quicker every day");
        assert!(!days(&|i, r| r.shares[5] = i as f64 * 0.1), "more cars every day");
        assert!(!days(&|i, r| r.gap = 30.0 - i as f64), "still finding better roads");
        assert!(days(&|i, r| r.gap = 4.0 - i as f64 * 0.4), "hardly anything left to gain");
        assert!(!days(&|_, r| r.drift = 2.5), "people do not do what they would choose");
    }
}
