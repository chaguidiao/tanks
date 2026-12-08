//! Scenario checks shared by the scenario editor and the quick-battle generator.

use crate::{DataSet, ScenarioDef, SideDef, UnitDef};

/// Problems that make a scenario unplayable: the scenario editor lists them, the quick-battle
/// generator refuses to hand out a scenario with any.
pub fn scenario_problems(def: &ScenarioDef, ds: &DataSet) -> Vec<String> {
    let mut out = Vec::new();
    for s in &def.sides {
        let year = s.tech_year.unwrap_or(def.date.0);
        if s.units.is_empty() {
            out.push(format!("{}: NO UNITS", s.name));
        }
        if let Some(c) = s.crew.as_deref()
            && ds.crew.level(c).is_none()
        {
            out.push(format!("{}: UNKNOWN CREW LEVEL {}", s.name, c.to_uppercase()));
        }
        for (k, u) in s.units.iter().enumerate() {
            let Some(q) = &u.squad else {
                match ds.vehicle(&u.vehicle) {
                    Some(v) if !v.in_service.contains(year) => {
                        out.push(format!("{} {} NOT IN SERVICE {year}", u.callsign, v.name.to_uppercase()))
                    }
                    None => out.push(format!("{}: UNKNOWN VEHICLE", u.callsign)),
                    _ => {}
                }
                continue;
            };
            match ds.squad(q) {
                Some(d) if !d.in_service.contains(year) => {
                    out.push(format!("{} {} NOT IN SERVICE {year}", u.callsign, d.name.to_uppercase()))
                }
                None => out.push(format!("{}: UNKNOWN SQUAD", u.callsign)),
                _ => {}
            }
            // As the sim checks: the carrier is listed first and has the seats.
            let Some(cs) = &u.mounted_in else { continue };
            match s.units[..k].iter().find(|c| &c.callsign == cs) {
                None => out.push(format!("{}: CARRIER {cs} MISSING", u.callsign)),
                Some(c) => match seats_up_to(s, c, k, ds) {
                    None => out.push(format!("{}: {cs} CARRIES NO TROOPS", u.callsign)),
                    Some((cap, aboard)) if aboard > cap => out.push(format!("{}: NO ROOM IN {cs}", u.callsign)),
                    _ => {}
                },
            }
        }
        for u in s.units.iter().filter(|u| u.kit.is_some()) {
            let k = u.kit.as_deref().unwrap_or_default();
            match ds.obstacles.kit(k) {
                None => out.push(format!("{}: UNKNOWN KIT", u.callsign)),
                Some(d) if !d.fits.contains(&u.vehicle) => out.push(format!("{}: {} DOES NOT FIT", u.callsign, d.name)),
                Some(d) if !d.in_service.contains(year) => {
                    out.push(format!("{} {} NOT IN SERVICE {year}", u.callsign, d.name))
                }
                _ => {}
            }
        }
        for (k, o) in s.obstacles.iter().enumerate() {
            let n = k + 1;
            match ds.obstacles.kind(&o.kind) {
                None => out.push(format!("{} OBSTACLE {n}: UNKNOWN KIND", s.name)),
                Some(d) if d.vehicle == crate::VehicleRule::Mined && o.mines.is_empty() => {
                    out.push(format!("{} OBSTACLE {n}: NO MINES", s.name))
                }
                _ => {}
            }
            for (id, _) in &o.mines {
                match ds.obstacles.mine(id) {
                    None => out.push(format!("{} OBSTACLE {n}: UNKNOWN MINE", s.name)),
                    Some(m) if !m.in_service.contains(year) => {
                        out.push(format!("{} OBSTACLE {n}: {} NOT IN SERVICE {year}", s.name, m.name))
                    }
                    _ => {}
                }
            }
        }
        for b in &s.fire_support {
            match ds.fires.battery(&b.battery) {
                Some(d) if !d.in_service.contains(year) => {
                    out.push(format!("{} {} NOT IN SERVICE {year}", b.callsign, d.name.to_uppercase()))
                }
                None => out.push(format!("{}: UNKNOWN BATTERY", b.callsign)),
                _ => {}
            }
        }
        for r in &s.radars {
            match ds.fires.radar(&r.radar) {
                Some(d) if !d.in_service.contains(year) => {
                    out.push(format!("{} {} NOT IN SERVICE {year}", r.callsign, d.name.to_uppercase()))
                }
                None => out.push(format!("{}: UNKNOWN RADAR", r.callsign)),
                _ => {}
            }
        }
        // Air assets (plan AIR-SUPPORT §8): known type in service, a load for the year, a base on
        // or beyond the map edge (where the map size is known).
        for a in &s.air_support {
            match ds.aircraft(&a.aircraft) {
                Some(d) if !d.in_service.contains(year) => {
                    out.push(format!("{} {} NOT IN SERVICE {year}", a.callsign, d.name.to_uppercase()))
                }
                Some(d) if d.load_for(a.load.as_deref(), year).is_none() => {
                    out.push(format!("{} {}: NO LOAD FOR {year}", a.callsign, d.name.to_uppercase()))
                }
                None => out.push(format!("{}: UNKNOWN AIRCRAFT", a.callsign)),
                _ => {}
            }
            let size = def.map.size_m;
            if size > 0.0 {
                let [x, y] = a.base;
                let inside = x > 50.0 && y > 50.0 && x < size - 50.0 && y < size - 50.0;
                if inside {
                    out.push(format!("{}: BASE MUST BE ON OR BEYOND THE MAP EDGE", a.callsign));
                }
            }
        }
    }
    if let Some(v) = &def.victory {
        if let Some(o) = &v.objective
            && !def.objectives.iter().any(|x| &x.name == o)
        {
            out.push(format!("VICTORY OBJECTIVE {o} MISSING"));
        }
        if v.attacker >= def.sides.len() {
            out.push("VICTORY ATTACKER: NO SUCH SIDE".into());
        }
    }
    out
}

/// Seats of carrier `c` and the men of the squads listed up to and including unit `k`.
pub fn seats_up_to(s: &SideDef, c: &UnitDef, k: usize, ds: &DataSet) -> Option<(u32, u32)> {
    let cap = ds.vehicle(&c.vehicle)?.troops.as_ref()?.capacity_men as u32;
    let aboard = s.units[..=k]
        .iter()
        .filter(|q| q.mounted_in.as_deref() == Some(c.callsign.as_str()))
        .filter_map(|q| ds.squad(q.squad.as_deref()?))
        .map(|q| q.men as u32)
        .sum();
    Some((cap, aboard))
}
