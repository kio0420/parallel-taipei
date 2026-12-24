//! `city-cli people ZONES.json`: makes the synthetic people and compares them with the sources.

use std::io::Write;

use city_people::{mostly_at, populate, Citizen, Guesses, Kind, Outside, Role, Town, Weighted, Zone, GROUPS};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct ZoneRow {
    name: String,
    people: [u64; GROUPS],
    students: [u64; GROUPS],
    workers: [u64; GROUPS],
    households: Vec<u64>,
    villages: Vec<(u64, Vec<usize>)>,
    work_to: Vec<u64>,
    school_to: [Vec<u64>; 4],
    schools: [Vec<Weighted>; 4],
    work: Vec<Weighted>,
    shop: Vec<Weighted>,
    leisure: Vec<Weighted>,
    errand: Vec<Weighted>,
}

#[derive(Deserialize)]
struct OutsideRow {
    name: String,
    commuters: u64,
    work_to: Vec<u64>,
    points: Vec<usize>,
}

#[derive(Deserialize)]
pub struct File {
    zones: Vec<ZoneRow>,
    outside: Vec<OutsideRow>,
    arrive_work: Vec<u64>,
    leave_work: Vec<u64>,
    pub at_work_percent: u64,
    night: Vec<u64>,
    /// Two official files disagree; both are kept.
    day: [Vec<u64>; 2],
    morning: [Vec<u64>; 2],
    afternoon: [Vec<u64>; 2],
}

/// Difference over all zones, weighted by size, and the zones more than 5% off, in per mille.
fn compare(made: &[u64], names: &[String], official: &[&Vec<u64>]) -> serde_json::Value {
    let target: Vec<u64> = (0..made.len()).map(|z| official.iter().map(|o| o[z]).sum::<u64>() / official.len() as u64).collect();
    let off: u64 = made.iter().zip(&target).map(|(a, b)| a.abs_diff(*b)).sum();
    let bad: Vec<_> = (0..made.len())
        .filter(|&z| made[z].abs_diff(target[z]) * 20 > target[z])
        .map(|z| format!("{} {}%", names[z], made[z] as i64 * 100 / target[z] as i64 - 100))
        .collect();
    json!({
        "made": made.iter().sum::<u64>(),
        "official": target.iter().sum::<u64>(),
        "mean_error_per_mille": off * 1000 / target.iter().sum::<u64>(),
        "zones_over_5_percent": bad,
    })
}

fn write(path: &str, people: &[Citizen], names: &[String]) -> std::io::Result<()> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(f, "citizen,household,home,age_group,role,activity,zone,road_point,from_min,until_min")?;
    for (i, c) in people.iter().enumerate() {
        let age = c.age.map_or(String::new(), |a| a.to_string());
        for a in &c.day {
            let (home, zone) = (&names[c.home], &names[a.zone]);
            writeln!(f, "{i},{},{home},{age},{:?},{:?},{zone},{},{},{}", c.household, c.role, a.kind, a.point, a.from, a.until)?;
        }
    }
    f.flush()
}

/// The rest of the file, the names of zones and outside places, and the town itself.
pub fn read(path: &str) -> Result<(File, Vec<String>, Town), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let mut file: File = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let names: Vec<String> =
        file.zones.iter().map(|z| z.name.clone()).chain(file.outside.iter().map(|o| o.name.clone())).collect();
    let zones: Vec<Zone> = std::mem::take(&mut file.zones)
        .into_iter()
        .map(|z| Zone {
            people: z.people,
            students: z.students,
            workers: z.workers,
            households: z.households,
            villages: z.villages,
            work_to: z.work_to,
            school_to: z.school_to,
            schools: z.schools,
            work: z.work,
            shop: z.shop,
            leisure: z.leisure,
            errand: z.errand,
        })
        .collect();
    let outside = std::mem::take(&mut file.outside)
        .into_iter()
        .map(|o| Outside { commuters: o.commuters, work_to: o.work_to, points: o.points })
        .collect();
    let town = Town {
        zones,
        outside,
        arrive_work: std::mem::take(&mut file.arrive_work),
        leave_work: std::mem::take(&mut file.leave_work),
        spots: Vec::new(),
    };
    Ok((file, names, town))
}

pub fn run(args: &[String]) -> Result<(), String> {
    let [path, roads, options @ ..] = args else {
        return Err("usage: city-cli people ZONES.json ROADS.json [--seed N] [--sample N] [--out FILE]".into());
    };
    let (file, names, mut town) = read(path)?;
    town.spots = crate::roads::read(roads)?.points.iter().map(|p| crate::day::spot(p.0, p.1)).collect();
    let mut g = Guesses { at_work_percent: file.at_work_percent, ..Guesses::default() };
    let (mut seed, mut out) = (1, None);
    for pair in options.chunks(2) {
        let [name, value] = pair else { return Err(format!("{}: needs a value", pair[0])) };
        let number = || value.parse::<u64>().map_err(|_| format!("{name}: {value} is not a whole number"));
        match name.as_str() {
            "--seed" => seed = number()?,
            "--sample" => g.sample = number()?,
            "--shop" => g.shop = number()?,
            "--errand" => g.errand = number()?,
            "--leisure" => g.leisure = number()?,
            "--idle-weight" => g.idle_weight = number()?,
            "--halving-m" => g.halving_m = number()?,
            "--out" => out = Some(value.clone()),
            _ => return Err(format!("unknown option {name}")),
        }
    }
    let people = populate(&town, &g, seed)?;

    let zones = town.zones.len();
    let count = |at: &dyn Fn(&Citizen) -> usize| {
        let mut n = vec![0u64; zones];
        for c in &people {
            let z = at(c);
            if z < zones {
                n[z] += g.sample;
            }
        }
        n
    };
    let day = |from: u32, until: u32| count(&move |c| mostly_at(c, from * 60, until * 60));
    let kinds = [Kind::Work, Kind::School, Kind::Shop, Kind::Errand, Kind::Leisure];
    let activities = |k: Kind| people.iter().flat_map(|c| &c.day).filter(|a| a.kind == k).count() as u64;
    let trips: u64 = people.iter().map(|c| c.day.len() as u64 - 1).sum();
    let role = |r: Role| people.iter().filter(|c| c.home < zones && c.role == r).count();
    let residents = people.iter().filter(|c| c.home < zones);
    let report = json!({
        "citizens": people.len(),
        "each_stands_for": g.sample,
        "from_outside": people.iter().filter(|c| c.home >= zones).count(),
        "workers": role(Role::Worker), "students": role(Role::Student), "neither": role(Role::Neither),
        "at_home_all_day": residents.clone().filter(|c| c.day.len() == 1).count(),
        "households": people.last().map_or(0, |c| c.household + 1),
        "trips": trips,
        "activities": kinds.iter().map(|&k| (format!("{k:?}").to_lowercase(), json!(activities(k)))).collect::<serde_json::Map<_, _>>(),
        "night": compare(&count(&|c| c.home), &names, &[&file.night]),
        "day_7_to_19": compare(&day(7, 19), &names, &[&file.day[0], &file.day[1]]),
        "against_first_official_file": compare(&day(7, 19), &names, &[&file.day[0]]),
        "against_second_official_file": compare(&day(7, 19), &names, &[&file.day[1]]),
        "morning_7_to_13": compare(&day(7, 13), &names, &[&file.morning[0], &file.morning[1]]),
        "afternoon_13_to_19": compare(&day(13, 19), &names, &[&file.afternoon[0], &file.afternoon[1]]),
    });
    println!("{}", serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?);
    if let Some(path) = out {
        write(&path, &people, &names).map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(())
}
