//! Who has a car, a motorcycle, and how much time and walking bother them.

use city_people::Citizen;

use crate::Random;

/// Vehicles registered in each zone, already divided by the people one citizen stands for.
#[derive(Clone, Debug, Default)]
pub struct Owned {
    pub cars: Vec<u64>,
    pub motorcycles: Vec<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Belongings {
    pub car: bool,
    pub motorcycle: bool,
    /// Somebody else at home has one and could take this person along.
    pub car_at_home: bool,
    pub motorcycle_at_home: bool,
    /// NT$ an hour.
    pub value_of_time: u32,
    /// How bad walking is, percent of the usual.
    pub walk_bother: u32,
}

/// 18 and over. Nothing tells how many of the oldest still drive (A47).
fn may_drive(c: &Citizen) -> bool {
    c.age.is_none_or(|a| a >= 4)
}

/// `value` is the middle value of time. Half the people lie between about 0.7 and 1.4 times that.
pub fn equip(people: &[Citizen], owned: &Owned, value: u32, seed: u64) -> Vec<Belongings> {
    let mut random = Random(seed ^ 0x00b1_ec75);
    let zones = owned.cars.len();
    let mut out: Vec<Belongings> = people
        .iter()
        .map(|c| {
            let spread = [40, 60, 75, 90, 100, 110, 135, 165, 250][random.below(9) as usize];
            let old = c.age.is_some_and(|a| usize::from(a) + 1 == city_people::GROUPS);
            Belongings {
                value_of_time: value * spread / 100,
                walk_bother: 60 + random.below(81) as u32 + if old { 50 } else { 0 },
                ..Belongings::default()
            }
        })
        .collect();
    // Cars go to households, one each before anybody gets a second; motorcycles to people.
    let mut drivers = vec![Vec::new(); zones];
    for (i, c) in people.iter().enumerate() {
        if c.home < zones && may_drive(c) {
            // Those who work, then anybody, within the household.
            let rank = u64::from(c.role != city_people::Role::Worker);
            drivers[c.home].push((c.household, rank, random.number(), i));
        }
    }
    for (zone, list) in drivers.iter_mut().enumerate() {
        list.sort_unstable();
        let mut order = Vec::with_capacity(list.len());
        let mut turn = 0;
        let mut house_luck = 0;
        for k in 0..list.len() {
            if k == 0 || list[k].0 != list[k - 1].0 {
                turn = 0;
                house_luck = random.number();
            }
            order.push((turn, house_luck, list[k].3));
            turn += 1;
        }
        order.sort_unstable();
        for &(_, _, i) in order.iter().take(owned.cars[zone] as usize) {
            out[i].car = true;
        }
        list.sort_unstable_by_key(|d| (d.2, d.3));
        for d in list.iter().take(owned.motorcycles[zone] as usize) {
            out[d.3].motorcycle = true;
        }
    }
    let houses = people.iter().map(|c| c.household as usize + 1).max().unwrap_or(0);
    let mut has = vec![(false, false); houses];
    for (c, b) in people.iter().zip(&out) {
        let h = &mut has[c.household as usize];
        *h = (h.0 | b.car, h.1 | b.motorcycle);
    }
    for (c, b) in people.iter().zip(&mut out) {
        let h = has[c.household as usize];
        if c.home >= zones {
            // Commuters from outside: nothing is known about their vehicles.
            (b.car, b.motorcycle) = (random.below(2) == 0, random.below(2) == 0);
        } else {
            (b.car_at_home, b.motorcycle_at_home) = (h.0 && !b.car, h.1 && !b.motorcycle);
        }
    }
    out
}
