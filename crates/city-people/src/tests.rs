use super::*;

/// Three made-up districts in a row, 5 km apart, and one outside place.
fn town() -> Town {
    let zone = |z: usize, people: u64| {
        let part = |shares: [u64; GROUPS]| shares.map(|s| people * s / 100);
        Zone {
            people: part([4, 6, 3, 3, 4, 3, 15, 16, 16, 14, 16]),
            students: part([0, 6, 3, 3, 3, 1, 0, 0, 0, 0, 0]),
            workers: part([0, 0, 0, 0, 0, 1, 12, 13, 12, 7, 1]),
            households: vec![40, 25, 18, 12, 5],
            villages: vec![(3, vec![z * 100, z * 100 + 1]), (1, vec![z * 100 + 2])],
            work_to: [vec![50, 30, 10, 10], vec![20, 60, 10, 0], vec![10, 70, 20, 0]][z].clone(),
            school_to: std::array::from_fn(|l| if l == 0 { (0..3).map(|o| u64::from(o == z)).collect() } else { vec![1, 2, 1] }),
            schools: std::array::from_fn(|l| vec![(z * 100 + 10 + l, 5), (z * 100 + 20 + l, 1)]),
            work: vec![(z * 100 + 30, 3), (z * 100 + 31, 1)],
            shop: vec![(z * 100 + 40, 1)],
            leisure: vec![(z * 100 + 41, 1)],
            errand: vec![(z * 100 + 42, 1)],
        }
    };
    let mut arrive_work = vec![0; 24];
    let mut leave_work = vec![0; 24];
    (arrive_work[7], arrive_work[8]) = (1, 3);
    (leave_work[13], leave_work[17], leave_work[19], leave_work[22]) = (1, 3, 1, 1);
    Town {
        zones: vec![zone(0, 40_000), zone(1, 60_000), zone(2, 20_000)],
        outside: vec![Outside { commuters: 3_000, work_to: vec![2, 1, 0, 0], points: vec![900, 901] }],
        // Points 0 to 99 lie in the first district, and so on.
        spots: (0..1000).map(|p| (p / 100 * 5_000 + p % 100, 0)).collect(),
        arrive_work,
        leave_work,
    }
}

fn made() -> Vec<Citizen> {
    populate(&town(), &Guesses::default(), 7).unwrap()
}

fn near(a: usize, b: f64, part: f64) {
    assert!((a as f64 - b).abs() <= b * part + 3.0, "{a} is not near {b}");
}

#[test]
fn numbers_match_the_town() {
    let (t, people) = (town(), made());
    for (z, zone) in t.zones.iter().enumerate() {
        let here = || people.iter().filter(move |c| c.home == z);
        for age in 0..GROUPS {
            let of_age = || here().filter(|c| c.age == Some(age as u8));
            near(of_age().count(), zone.people[age] as f64 / 10.0, 0.0);
            near(of_age().filter(|c| c.role == Role::Worker).count(), zone.workers[age] as f64 / 10.0, 0.0);
            near(of_age().filter(|c| c.role == Role::Student).count(), zone.students[age] as f64 / 10.0, 0.0);
        }
        let at_work = || here().filter_map(|c| c.day.iter().find(|a| a.kind == Kind::Work));
        near(at_work().count(), zone.workers.iter().sum::<u64>() as f64 * 0.09, 0.02);
        let total: u64 = zone.work_to.iter().sum();
        for (to, w) in zone.work_to.iter().enumerate() {
            near(at_work().filter(|a| a.zone == to).count(), at_work().count() as f64 * *w as f64 / total as f64, 0.0);
        }
    }
    near(people.iter().filter(|c| c.home == 3).count(), 300.0, 0.0);
    assert!(people.iter().filter(|c| c.home == 3).all(|c| c.age.is_none() && c.day[1].zone < 2));
}

#[test]
fn every_day_makes_sense() {
    let mut kinds = std::collections::BTreeMap::new();
    for c in made() {
        let (first, last) = (c.day[0], c.day[c.day.len() - 1]);
        assert!(first.kind == Kind::Home && last.kind == Kind::Home && first.point == last.point && first.zone == c.home);
        assert!(first.from == DAY_START && last.until == DAY_END);
        for a in &c.day {
            assert!(a.from < a.until, "{c:?}");
            assert_eq!(a.point / 100, if a.zone == 3 { 9 } else { a.zone }, "{a:?}");
            assert!(!matches!(a.kind, Kind::Shop | Kind::Errand | Kind::Leisure) || a.until <= 23 * HOUR);
            *kinds.entry(a.kind).or_insert(0) += 1;
        }
        for pair in c.day.windows(2) {
            assert!(pair[0].until <= pair[1].from, "{c:?}");
            assert!(pair[0].kind != pair[1].kind);
        }
        if let Some(w) = c.day.iter().find(|a| a.kind == Kind::Work) {
            assert!(c.role == Role::Worker && w.until - w.from >= 7 * HOUR);
        }
        if let Some(s) = c.day.iter().find(|a| a.kind == Kind::School) {
            let level = PUPILS.iter().position(|&a| Some(a as u8) == c.age).unwrap_or(COLLEGE);
            assert!(c.role == Role::Student && (s.point % 100) % 10 == level);
            assert!(level > 0 || s.zone == c.home);
        }
        if c.age < Some(3) && c.home < 3 {
            assert!(c.day.iter().all(|a| matches!(a.kind, Kind::Home | Kind::School)));
        }
    }
    assert_eq!(kinds.len(), 6);
}

#[test]
fn households_have_an_adult_one_home_and_the_right_sizes() {
    let people = made();
    let mut of = std::collections::BTreeMap::<u32, Vec<&Citizen>>::new();
    for c in &people {
        of.entry(c.household).or_default().push(c);
    }
    let mut sizes = [0usize; 8];
    for members in of.values() {
        assert!(members.iter().any(|c| c.age.is_none_or(|a| a as usize >= GROWN)));
        assert!(members.iter().all(|c| c.day[0].point == members[0].day[0].point && c.home == members[0].home));
        if members[0].home < 3 {
            sizes[members.len()] += 1;
        }
    }
    let total: usize = sizes.iter().sum();
    for (n, share) in [0.40, 0.25, 0.18, 0.12, 0.05].into_iter().enumerate() {
        near(sizes[n + 1], total as f64 * share, 0.02);
    }
}

#[test]
fn many_children_and_small_households_still_leave_nobody_alone() {
    let mut t = town();
    for z in &mut t.zones {
        // Two in three are children, but the register lists mostly people living alone.
        z.people = [12_000, 12_000, 4_000, 4_000, 0, 0, 8_000, 8_000, 0, 0, 0];
        z.students = [0, 12_000, 4_000, 4_000, 0, 0, 0, 0, 0, 0, 0];
        z.workers = [0, 0, 0, 0, 0, 0, 5_000, 5_000, 0, 0, 0];
        z.households = vec![90, 5, 5];
    }
    let mut with_adult = std::collections::BTreeMap::new();
    for c in populate(&t, &Guesses::default(), 3).unwrap() {
        *with_adult.entry(c.household).or_insert(false) |= c.age.is_none_or(|a| a as usize >= GROWN);
    }
    assert!(with_adult.values().all(|&a| a));
}

#[test]
fn homes_follow_the_size_of_the_villages() {
    let people = made();
    let live = |p: usize| people.iter().filter(|c| c.home == 1 && c.day[0].point == p).count();
    near(live(100) + live(101), 4_500.0, 0.04);
    near(live(102), 1_500.0, 0.1);
}

#[test]
fn outings_are_in_proportion_and_mostly_near_home() {
    let people = made();
    let count = |k: Kind| people.iter().flat_map(|c| &c.day).filter(|a| a.kind == k).count();
    let from_town = people.iter().filter(|c| c.home < 3 && c.day.iter().any(|a| a.kind == Kind::Work)).count() as f64;
    // Somewhat fewer than asked for: those who would end after 23:00 stay in.
    near(count(Kind::Shop), from_town * 0.324, 0.12);
    near(count(Kind::Errand), from_town * 0.380, 0.12);
    near(count(Kind::Leisure), from_town * 0.226, 0.12);
    let shops: Vec<_> =
        people.iter().flat_map(|c| c.day.iter().filter(|a| a.kind == Kind::Shop).map(|a| a.zone.abs_diff(c.home))).collect();
    let far = |n: usize| shops.iter().filter(|&&d| d == n).count();
    assert!(far(0) > 2 * far(1) && far(1) > 2 * far(2), "{} {} {}", far(0), far(1), far(2));
    let out = |role: Role| {
        let some = || people.iter().filter(move |c| c.role == role && c.home < 3 && c.age >= Some(3));
        some().filter(|c| c.day.iter().any(|a| a.kind == Kind::Shop)).count() as f64 / some().count() as f64
    };
    assert!(out(Role::Neither) > 1.8 * out(Role::Worker));
}

#[test]
fn same_seed_same_people() {
    assert_eq!(made(), made());
    assert_ne!(made(), populate(&town(), &Guesses::default(), 8).unwrap());
}

#[test]
fn a_smaller_sample_has_fewer_people() {
    let g = Guesses { sample: 100, ..Guesses::default() };
    near(populate(&town(), &g, 1).unwrap().len(), 1_230.0, 0.02);
}

#[test]
fn whereabouts() {
    let stay = |kind, zone, from, until| Activity { kind, zone, point: 0, from, until };
    let day = vec![stay(Kind::Home, 0, DAY_START, 600), stay(Kind::Work, 1, 640, 1100), stay(Kind::Home, 0, 1140, DAY_END)];
    let c = Citizen { home: 0, household: 0, age: None, role: Role::Worker, day };
    // The way to work from 600 to 640 counts as home.
    assert_eq!(mostly_at(&c, 560, 700), 0);
    assert_eq!(
        [mostly_at(&c, 420, 780), mostly_at(&c, 420, 1000), mostly_at(&c, 780, 1140), mostly_at(&c, 0, 420)],
        [0, 1, 1, 0]
    );
}

#[test]
fn bad_towns_are_refused() {
    let broken: [fn(&mut Town); 6] = [
        |t| t.zones[0].workers[7] = 1_000_000,
        |t| t.zones[1].work.clear(),
        |t| t.zones[1].schools[2].clear(),
        |t| t.zones[2].villages[1].1.clear(),
        |t| t.zones[2].work_to.truncate(2),
        |t| t.outside[0].points.clear(),
    ];
    for breaks in broken {
        let mut t = town();
        breaks(&mut t);
        assert!(populate(&t, &Guesses::default(), 1).is_err());
    }
}
