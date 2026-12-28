//! The choice between ways to travel: a logit model over whole tours. Who leaves home by car comes
//! back by car; without a vehicle every leg is chosen for itself.

use crate::Random;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Way {
    Walk,
    Bike,
    /// Metro, bus or both.
    Transit,
    BusOnly,
    /// A bike to or from a metro station.
    BikeAndMetro,
    Car,
    CarPassenger,
    Motorcycle,
    MotorcyclePassenger,
}

pub const WAYS: usize = 9;
const LOOSE: [Way; 5] = [Way::Walk, Way::Bike, Way::Transit, Way::BusOnly, Way::BikeAndMetro];
const BOUND: [Way; 4] = [Way::Car, Way::CarPassenger, Way::Motorcycle, Way::MotorcyclePassenger];

/// One way to do a leg: felt minutes, and which kinds of travel it counts for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Option_ {
    pub minutes: f32,
    pub metro: bool,
    pub bus: bool,
}

/// Not possible.
pub const NONE: Option_ = Option_ { minutes: f32::INFINITY, metro: false, bus: false };

#[derive(Clone, Debug, PartialEq)]
pub struct Leg {
    pub options: [Option_; WAYS],
    /// Counts in the comparison with the survey, which leaves out children and short trips.
    pub surveyed: bool,
}

/// From home until home.
#[derive(Clone, Debug, PartialEq)]
pub struct Tour {
    /// Which survey this person belongs to.
    pub group: usize,
    pub legs: Vec<Leg>,
}

/// Multipliers for each kind of travel: walk, bike, metro, bus, motorcycle, car. The exponentials
/// of the usual constants of a logit model.
pub type Weights = [f64; 6];

#[derive(Clone, Copy, Debug)]
pub struct Taste {
    /// Per felt minute.
    pub scale: f64,
    /// Being taken along, compared with driving oneself.
    pub passenger: f64,
}

impl Default for Taste {
    fn default() -> Self {
        Taste { scale: 0.04, passenger: 0.3 }
    }
}

/// e^x for x ≤ 0 from basic operations only, so every machine gets the same bits.
pub fn exp(x: f64) -> f64 {
    if x < -700.0 {
        return 0.0;
    }
    // e^x = (e^(x/1024))^1024.
    let y = x / 1024.0;
    let mut r = 1.0;
    for n in (1..=14).rev() {
        r = 1.0 + y / f64::from(n) * r;
    }
    for _ in 0..10 {
        r *= r;
    }
    r
}

/// How much a way counts among the others.
pub fn weight(way: Way, o: &Option_, w: &Weights, t: &Taste) -> f64 {
    if !o.minutes.is_finite() {
        return 0.0;
    }
    let transit = if o.metro { w[2] } else { 1.0 } * if o.bus { w[3] } else { 1.0 };
    let kind = match way {
        Way::Walk => w[0],
        Way::Bike => w[1],
        Way::Transit | Way::BusOnly => transit,
        Way::BikeAndMetro => w[1] * transit,
        Way::Motorcycle => w[4],
        Way::MotorcyclePassenger => w[4] * t.passenger,
        Way::Car => w[5],
        Way::CarPassenger => w[5] * t.passenger,
    };
    kind * exp(-t.scale * f64::from(o.minutes))
}

/// Chances of a tour: for each bound way, and for each leg the loose ways given no vehicle.
#[derive(Clone, Debug)]
pub struct Chances {
    /// Car, taken along by car, motorcycle, taken along by motorcycle.
    pub bound: [f64; 4],
    pub loose: f64,
    /// Walk, bike, transit, only buses, bike and metro.
    pub legs: Vec<[f64; 5]>,
    /// What these are shares of, by leg; 0 when there is no way without a vehicle.
    pub sums: Vec<f64>,
}

pub fn chances(tour: &Tour, w: &Weights, t: &Taste) -> Chances {
    // Each factor is compared with the best loose way of its leg to keep the numbers in range.
    let mut bound = [1.0; 4];
    let mut legs = Vec::with_capacity(tour.legs.len());
    let mut sums = Vec::with_capacity(tour.legs.len());
    let mut stuck = false;
    for leg in &tour.legs {
        let loose = LOOSE.map(|way| weight(way, &leg.options[way as usize], w, t));
        let sum: f64 = loose.iter().sum();
        stuck |= sum <= 0.0;
        sums.push(sum);
        for (b, way) in bound.iter_mut().zip(BOUND) {
            *b *= weight(way, &leg.options[way as usize], w, t) / if sum > 0.0 { sum } else { 1.0 };
        }
        legs.push(if sum > 0.0 { loose.map(|v| v / sum) } else { [1.0, 0.0, 0.0, 0.0, 0.0] });
    }
    let loose = if stuck { 0.0 } else { 1.0 };
    let all = loose + bound.iter().sum::<f64>();
    if all <= 0.0 {
        return Chances { bound: [0.0; 4], loose: 1.0, legs, sums };
    }
    Chances { bound: bound.map(|b| b / all), loose: loose / all, legs, sums }
}

/// Expected share of each kind of travel among all kinds used, per group. A leg by bus and metro
/// counts for both, as in the surveys.
fn shares(tours: &[Tour], weights: &[Weights], t: &Taste) -> Vec<[f64; 6]> {
    let mut out = vec![[0.0; 6]; weights.len()];
    for tour in tours.iter().filter(|x| x.legs.iter().any(|l| l.surveyed)) {
        let c = chances(tour, &weights[tour.group], t);
        let o = &mut out[tour.group];
        for (leg, p) in tour.legs.iter().zip(&c.legs).filter(|(l, _)| l.surveyed) {
            o[5] += c.bound[0] + c.bound[1];
            o[4] += c.bound[2] + c.bound[3];
            for (way, p) in LOOSE.iter().zip(p) {
                let (p, option) = (p * c.loose, &leg.options[*way as usize]);
                o[0] += if *way == Way::Walk { p } else { 0.0 };
                o[1] += if matches!(way, Way::Bike | Way::BikeAndMetro) { p } else { 0.0 };
                o[2] += if option.metro { p } else { 0.0 };
                o[3] += if option.bus { p } else { 0.0 };
            }
        }
    }
    for o in &mut out {
        let sum: f64 = o.iter().sum::<f64>().max(1e-9);
        *o = o.map(|v| v / sum);
    }
    out
}

/// Finds the weights that reproduce the wanted shares: walk, bike, metro, bus, motorcycle, car.
/// Returns them with the shares they give. Walking keeps weight 1.
pub fn tune(tours: &[Tour], wanted: &[[f64; 6]], t: &Taste, rounds: usize) -> (Vec<Weights>, Vec<[f64; 6]>) {
    let wanted: Vec<[f64; 6]> = wanted.iter().map(|w| w.map(|v| v / w.iter().sum::<f64>())).collect();
    let mut weights = vec![[1.0; 6]; wanted.len()];
    for _ in 0..rounds {
        let got = shares(tours, &weights, t);
        for ((w, g), want) in weights.iter_mut().zip(&got).zip(&wanted) {
            for k in 0..6 {
                w[k] *= (want[k] / g[k].max(1e-6)).clamp(0.2, 5.0);
            }
            let walk = w[0];
            *w = w.map(|v| v / walk);
        }
    }
    let got = shares(tours, &weights, t);
    (weights, got)
}

/// Draws a way for every leg of a tour.
pub fn choose(tour: &Tour, w: &Weights, t: &Taste, random: &mut Random) -> Vec<Way> {
    let c = chances(tour, w, t);
    let mut draw = random.part();
    for (way, p) in BOUND.iter().zip(c.bound) {
        if draw < p {
            return vec![*way; tour.legs.len()];
        }
        draw -= p;
    }
    c.legs
        .iter()
        .map(|p| {
            let mut draw = random.part();
            for (way, p) in LOOSE.iter().zip(p) {
                if draw < *p {
                    return *way;
                }
                draw -= p;
            }
            // Rounding left a sliver: the likeliest way.
            LOOSE[(0..5).fold(0, |a, b| if p[b] > p[a] { b } else { a })]
        })
        .collect()
}
