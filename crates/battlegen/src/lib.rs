//! Quick-battle generator (plan `docs/plans/QB-QUICK-BATTLE-WORKSHOP.md` §2): concrete
//! [`BattleParams`] and the baked map in, an ordinary [`ScenarioDef`] out. The scenario carries
//! both sides' commander plans, so the computer can command either side; the player's plan is
//! not used when a human plays it.
//!
//! Deterministic: every choice draws from one ChaCha stream seeded by `params.seed`, and the
//! generator never touches the simulation's streams or state.

pub mod brief;
pub mod forces;
pub mod site;

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::SeedableRng;
use sim_data::{
    AiPlan, AiTask, BatteryAssign, BattleMission, BattleParams, BattlePosition, DataSet, DayTime, DemolitionDef,
    Mission, ObjectiveDef, ObstacleDef, Orbat, PlatoonRole, ScenarioDef, SideDef, SupplyPointDef, UnitDef, VictoryDef,
    WeatherDef,
};
use terrain::bake::BakedMap;
use terrain::path::Pathfinder;
use terrain::{Grid, Vec2};

pub use forces::{PlatoonSpec, base_id};
use site::{Site, add, along, bearing_deg, dist, snap, unit01};

/// Stream key of the generator (distinct from the sim's subsystem keys).
const STREAM: u64 = 0x0b47_7e6e_9e4e_7a70;

/// Objective names (no code words, which come from the doctrine packs).
const OBJECTIVE_NAMES: [&str; 12] =
    ["GRANITE", "SLATE", "FLINT", "BASALT", "QUARTZ", "MARBLE", "COBALT", "ONYX", "GARNET", "JASPER", "OPAL", "AGATE"];

/// Distances (m) of the generated layout, before SHORT BATTLE scales the stand-off.
const STAND_OFF_M: f64 = 3500.0;
const MEETING_STAND_OFF_M: f64 = 3000.0;
/// A defender starts this far behind the objective and moves up into its positions.
const DEFENDER_START_M: f64 = 600.0;
/// A screen (recon in force) starts and fights this far forward of the objective.
const SCREEN_M: f64 = 1100.0;
/// Lateral interval between platoons abreast (m).
const PLATOON_INTERVAL_M: f64 = 320.0;
/// Batteries stand this far behind their side's start (m).
const BATTERY_BACK_M: f64 = 2500.0;
/// Battalion mortars stand this far behind the side's start (m; estimate: a mortar section
/// sits 1-2 km behind the forward companies, inside its 6-7 km reach of the objective).
const MORTAR_BACK_M: f64 = 1200.0;
/// How far behind the side's start a generated weapon-locating radar stands (m).
const RADAR_BACK_M: f64 = 1500.0;
/// The defender's minefield lies across the attacker's route this far out (m), inside the
/// engagement area in front of the positions (ATP 3-90.8 (2014): obstacles within direct-fire
/// coverage of the defending force).
const MINEFIELD_OUT_M: f64 = 1100.0;
const MINEFIELD_HALF_M: f64 = 300.0;
/// Distances tried for the minefield, nearest the preferred first (m), and the observer's eye
/// on the objective (a tank commander, m).
const MINEFIELD_OUT_CHOICES_M: [f64; 5] = [MINEFIELD_OUT_M, 900.0, 1300.0, 700.0, 1500.0];
const MINEFIELD_EYE_M: f64 = 2.4;
/// Bridges on the attacker's route this far from the objective are prepared for demolition as
/// reserve targets: blown when the enemy closes on them (TODO D10; FM 3-34.214 (2007) ch. 4,
/// reserve demolitions; FM 3-90 (2023) ch. 6, obstacles turn or fix the enemy where the defence
/// can kill him).
const DEMOLITION_FROM_M: f64 = 400.0;
const DEMOLITION_TO_M: f64 = 3500.0;
/// The bridge is blown when an enemy the defender has seen comes this close (m).
const DEMOLITION_TRIGGER_M: f64 = 600.0;
/// Mines per metre of front (the M8d exit scenario's pressure-fuzed share; FM 20-32 ch. 2).
const MINEFIELD_DENSITY: f64 = 0.5;

/// A force placed on the map: its units and its platoons by role.
struct Placed {
    units: Vec<UnitDef>,
    platoons: Vec<(String, PlatoonRole)>,
}

fn speed_of<'a>(map: &'a BakedMap, vehicle: &str) -> Result<&'a Grid<u8>, String> {
    map.mobility(base_id(vehicle))
        .map(|l| &*l.speed)
        .ok_or_else(|| format!("MAP HAS NO MOBILITY LAYER FOR {}; RE-BAKE", base_id(vehicle)))
}

/// The vehicle that leads a force (its first tank or mech platoon): its raster plans routes.
fn lead(f: &[PlatoonSpec]) -> &str {
    f.iter().find(|p| p.role() != PlatoonRole::Recon).or(f.first()).map_or("", |p| p.vehicle.as_str())
}

/// Lay a force out facing `facing` round `anchor`: platoons abreast in rows of four, vehicles
/// abreast at the doctrine's interval, recon `recon_ahead` metres in front.
#[allow(clippy::too_many_arguments)]
fn place(
    map: &BakedMap,
    ds: &DataSet,
    orbat: &Orbat,
    doctrine: &str,
    specs: &[PlatoonSpec],
    anchor: Vec2,
    facing: Vec2,
    recon_ahead: f64,
    taken: &mut Vec<Vec2>,
) -> Result<Placed, String> {
    let spacing = ds.doctrine_pack(doctrine).map_or(70.0, |d| d.spacing_m.get().clamp(40.0, 90.0));
    let right = [facing[1], -facing[0]];
    let heading = bearing_deg([0.0, 0.0], facing);
    let main: Vec<usize> = (0..specs.len()).filter(|&i| specs[i].role() != PlatoonRole::Recon).collect();
    let recon: Vec<usize> = (0..specs.len()).filter(|&i| specs[i].role() == PlatoonRole::Recon).collect();
    let mut units = Vec::new();
    let mut platoons = Vec::new();
    for (i, spec) in specs.iter().enumerate() {
        let number = orbat.first_platoon + i as u32;
        let pc = number.to_string();
        let (slot, row_len, ahead) = match recon.iter().position(|&k| k == i) {
            Some(r) => (r, recon.len(), recon_ahead),
            None => (main.iter().position(|&k| k == i).unwrap_or(0), main.len(), 0.0),
        };
        let per_row = row_len.clamp(1, 4);
        let (row, col) = (slot / per_row, slot % per_row);
        let lateral = (col as f64 - (per_row as f64 - 1.0) / 2.0) * PLATOON_INTERVAL_M;
        let centre = add(add(anchor, right, lateral), facing, ahead - row as f64 * 300.0);
        let speed = speed_of(map, &spec.vehicle)?;
        let n = spec.template.vehicles;
        let mut carriers = Vec::new();
        for v in 0..n {
            let off = (v as f64 - (n as f64 - 1.0) / 2.0) * spacing;
            let want = add(add(centre, right, off), facing, -30.0 * (v % 2) as f64);
            let pos = snap(map, speed, want, taken, 25.0)
                .ok_or_else(|| format!("NO ROOM FOR PLATOON {pc} NEAR GRID {:.0} {:.0}", want[0], want[1]))?;
            taken.push(pos);
            let cs = orbat.callsign(number, v + 1);
            units.push(UnitDef {
                callsign: cs.clone(),
                vehicle: spec.vehicle.clone(),
                squad: None,
                mounted_in: None,
                position: [pos[0].round(), pos[1].round()],
                heading_deg: heading.round(),
                platoon: Some(pc.clone()),
                cargo: None,
                ammo_fraction: None,
                fuel_fraction: None,
                kit: None,
            });
            carriers.push(cs);
        }
        // Squads ride from vehicle 1, one per carrier with the seats (listed after the carriers).
        if let Some(q) = spec.squad.as_deref().and_then(|q| ds.squad(q)) {
            let seats =
                ds.vehicle(base_id(&spec.vehicle)).and_then(|v| v.troops.as_ref()).map_or(0, |t| t.capacity_men);
            if seats >= q.men {
                for cs in carriers.iter().take(spec.template.squads as usize) {
                    units.push(UnitDef {
                        callsign: format!("{cs}A"),
                        vehicle: String::new(),
                        squad: Some(q.id.clone()),
                        mounted_in: Some(cs.clone()),
                        position: [0.0, 0.0],
                        heading_deg: 0.0,
                        platoon: None,
                        cargo: None,
                        ammo_fraction: None,
                        fuel_fraction: None,
                        kit: None,
                    });
                }
            }
        }
        platoons.push((pc, spec.role()));
    }
    Ok(Placed { units, platoons })
}

/// The pack's breaching kits on the first tank platoon (TODO D13e; FM 3-34.2 (2000) ch. 2: the
/// lead tank platoon of the breach force carries the ploughs and rollers): each kit in service at
/// the year goes to the next vehicle of that platoon it fits.
fn fit_breach_kits(ds: &DataSet, orbat: &Orbat, year: i32, placed: &Placed, units: &mut [UnitDef]) {
    let Some(eng) = orbat.engineers.as_ref() else { return };
    let Some((pc, _)) = placed.platoons.iter().find(|(_, r)| *r == PlatoonRole::Tank) else { return };
    let mut next = 0usize;
    let members: Vec<usize> = (0..units.len())
        .filter(|&i| units[i].platoon.as_deref() == Some(pc.as_str()) && units[i].squad.is_none())
        .collect();
    for kid in &eng.kits {
        let Some(k) = ds.obstacles.kit(kid).filter(|k| k.in_service.contains(year)) else { continue };
        if let Some(pos) = members[next.min(members.len())..]
            .iter()
            .position(|&i| k.fits.iter().any(|f| f == base_id(&units[i].vehicle)))
        {
            units[members[next + pos]].kit = Some(k.id.clone());
            next += pos + 1;
        }
    }
}

fn bp(centre: Vec2, radius_m: f64, facing_deg: f64) -> BattlePosition {
    BattlePosition { centre: [centre[0].round(), centre[1].round()], radius_m, facing_deg: facing_deg.round() }
}

fn pt(p: Vec2) -> [f64; 2] {
    [p[0].round(), p[1].round()]
}

/// Commander tasks of an attacking force along `route` onto the objective: recon ahead to an
/// observation position short of it, the main body released on contact (FM 3-98 (2023): the
/// main body moves once reconnaissance has found the enemy), else after a minute.
fn attack_tasks(placed: &Placed, route: &[Vec2], objective: &str, obj: Vec2) -> Vec<AiTask> {
    let main: Vec<String> = placed.platoons.iter().filter(|p| p.1 != PlatoonRole::Recon).map(|p| p.0.clone()).collect();
    let recon: Vec<String> =
        placed.platoons.iter().filter(|p| p.1 == PlatoonRole::Recon).map(|p| p.0.clone()).collect();
    let total: f64 = route.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>().max(1.0);
    let short = (1.0 - 1500.0 / total).max(0.3);
    let mut tasks = Vec::new();
    if !recon.is_empty() {
        let observe = along(route, short);
        tasks.push(AiTask {
            platoons: recon.clone(),
            mission: Mission::Recon {
                axis: vec![pt(along(route, short * 0.5)), pt(observe)],
                observe: bp(observe, 200.0, bearing_deg(observe, obj)),
            },
            start_s: 0.0,
            release_on_contact: false,
            latest_s: None,
        });
    }
    let all = if main.is_empty() { recon } else { main };
    tasks.push(AiTask {
        platoons: all,
        mission: Mission::Attack {
            axis: vec![pt(along(route, 0.4)), pt(along(route, 0.75))],
            objective: objective.to_owned(),
        },
        start_s: if tasks.is_empty() { 60.0 } else { 0.0 },
        release_on_contact: !tasks.is_empty(),
        latest_s: (!tasks.is_empty()).then_some(600.0),
    });
    tasks
}

/// Split an attack into two echelons (TODO Q7; FM 100-2-1 (1984) ch. 5): the first half of the
/// main body attacks as planned, the second half the same way a third of the battle later (at least
/// 10 minutes), committed on time as a second echelon is.
fn in_waves(mut tasks: Vec<AiTask>, length_s: f64) -> Vec<AiTask> {
    let Some(i) = tasks.iter().position(|t| matches!(t.mission, Mission::Attack { .. })) else { return tasks };
    let n = tasks[i].platoons.len();
    if n < 2 {
        return tasks;
    }
    let second: Vec<String> = tasks[i].platoons.split_off(n.div_ceil(2));
    let mut wave = tasks[i].clone();
    wave.platoons = second;
    wave.start_s = (length_s / 3.0).max(600.0);
    wave.release_on_contact = false;
    wave.latest_s = None;
    tasks.push(wave);
    tasks
}

/// Commander tasks of a defending force: a battle position on the objective's forward edge
/// facing the attacker (`toward` points from the objective to him), an alternate behind it and a
/// counter-attack onto the objective; a third main platoon or more keeps the last as the
/// reserve (ATP 3-20.15 ch. 5; FM 3-90). A screen (recon in force) fights forward and falls back
/// without counter-attacking.
fn defend_tasks(placed: &Placed, objective: &str, obj: Vec2, toward: Vec2, screen: bool) -> Vec<AiTask> {
    let facing = bearing_deg([0.0, 0.0], toward);
    let mut main: Vec<String> = placed.platoons.iter().map(|p| p.0.clone()).collect();
    let mut tasks = Vec::new();
    let fighting = placed.platoons.iter().filter(|p| p.1 != PlatoonRole::Recon).count();
    if !screen && fighting >= 3 {
        let last = placed.platoons.iter().rev().find(|p| p.1 != PlatoonRole::Recon).map(|p| p.0.clone());
        if let Some(r) = last {
            main.retain(|p| p != &r);
            tasks.push(AiTask {
                platoons: vec![r],
                mission: Mission::Reserve {
                    assembly: bp(add(obj, toward, -900.0), 150.0, facing),
                    objective: objective.to_owned(),
                },
                start_s: 0.0,
                release_on_contact: false,
                latest_s: None,
            });
        }
    }
    let radius = 220.0 + 30.0 * main.len().min(4) as f64;
    let mission = if screen {
        Mission::Defend {
            centre: pt(add(obj, toward, SCREEN_M)),
            radius_m: radius,
            facing_deg: facing.round(),
            alternates: vec![bp(add(obj, toward, 450.0), 220.0, facing), bp(add(obj, toward, -300.0), 220.0, facing)],
            counterattack: None,
        }
    } else {
        Mission::Defend {
            centre: pt(add(obj, toward, 250.0)),
            radius_m: radius,
            facing_deg: facing.round(),
            alternates: vec![bp(add(obj, toward, -350.0), 220.0, facing)],
            counterattack: Some(objective.to_owned()),
        }
    };
    tasks.insert(0, AiTask { platoons: main, mission, start_s: 0.0, release_on_contact: false, latest_s: None });
    tasks
}

/// Local solar start time (s after midnight) for the time of day on `date`.
pub fn start_time_s(t: DayTime, date: (i32, u8, u8), latitude: f64) -> u32 {
    let sun = |h: f64| sim::weather::sun_elevation_deg(latitude, date, 0, h);
    let cross = |from: f64, to: f64, deg: f64, rising: bool| {
        let mut h = from;
        while h < to {
            let (a, b) = (sun(h), sun(h + 1.0 / 60.0));
            if (rising && a < deg && b >= deg) || (!rising && a >= deg && b < deg) {
                return h;
            }
            h += 1.0 / 60.0;
        }
        if rising { 6.0 } else { 19.0 }
    };
    let hour = match t {
        DayTime::Dawn => cross(1.0, 11.0, -3.0, true),
        DayTime::Day => 10.0,
        DayTime::Dusk => cross(13.0, 23.0, 2.0, false),
        DayTime::Night => 1.0,
    };
    // Whole minutes, so the start shows as a clock time.
    ((hour * 60.0).round() * 60.0) as u32
}

/// The first battery type of `list` in service, `back_m` behind the side's start, within reach of
/// the objective.
#[allow(clippy::too_many_arguments)]
fn battery(
    ds: &DataSet,
    map: &BakedMap,
    list: &[String],
    back_m: f64,
    year: i32,
    start: Vec2,
    back: Vec2,
    obj: Vec2,
    callsign: &str,
) -> Option<BatteryAssign> {
    let ty = list.iter().filter_map(|b| ds.fires.battery(b)).find(|b| b.in_service.contains(year))?;
    let (w, h) = (map.elevation.width_m(), map.elevation.height_m());
    let p = add(start, back, -back_m);
    let p = [p[0].clamp(300.0, w - 300.0).round(), p[1].clamp(300.0, h - 300.0).round()];
    let r = dist(p, obj);
    (r >= ty.min_range_m.get() + 500.0 && r <= ty.max_range_m.get()).then(|| BatteryAssign {
        callsign: callsign.to_owned(),
        battery: ty.id.clone(),
        position: p,
        he_rounds: None,
        smoke_rounds: None,
        resupplies: None,
    })
}

/// A weapon-locating radar behind the side's position, facing the enemy (TODO F14): the first of
/// the pack's radars in service at the side's year.
fn radar(
    ds: &DataSet,
    map: &BakedMap,
    orbat: &Orbat,
    year: i32,
    start: Vec2,
    face: Vec2,
    callsign: &str,
) -> Vec<sim_data::RadarAssign> {
    let Some(r) = orbat.radars.iter().filter_map(|r| ds.fires.radar(r)).find(|r| r.in_service.contains(year)) else {
        return Vec::new();
    };
    let (w, h) = (map.elevation.width_m(), map.elevation.height_m());
    let p = add(start, face, -RADAR_BACK_M);
    let p = [p[0].clamp(300.0, w - 300.0).round(), p[1].clamp(300.0, h - 300.0).round()];
    let facing = face[0].atan2(face[1]).to_degrees().rem_euclid(360.0).round();
    vec![sim_data::RadarAssign { radar: r.id.clone(), callsign: callsign.to_owned(), position: p, facing_deg: facing }]
}

/// Air assets a side gets in a generated battle (plan AIR-SUPPORT §8): the first helicopter and
/// the first fixed-wing type in service, from bases beyond the side's own map edge.
fn air_assets(
    ds: &DataSet,
    map: &BakedMap,
    orbat: &Orbat,
    year: i32,
    start: Vec2,
    face: Vec2,
    tag: &str,
) -> Vec<sim_data::AirAssign> {
    let (w, h) = (map.elevation.width_m(), map.elevation.height_m());
    let mut out = Vec::new();
    for (kind, cs, back) in
        [(sim_data::AirKind::Helicopter, "SABRE", 3000.0), (sim_data::AirKind::FixedWing, "HOG", 15000.0)]
    {
        let Some(a) = orbat
            .aircraft
            .iter()
            .filter_map(|id| ds.aircraft(id))
            .find(|a| a.kind == kind && a.in_service.contains(year))
        else {
            continue;
        };
        // Straight back from the start, past the edge.
        let mut p = start;
        while p[0] > 0.0 && p[1] > 0.0 && p[0] < w && p[1] < h {
            p = add(p, face, -250.0);
        }
        let base = add(p, face, -back);
        out.push(sim_data::AirAssign {
            callsign: format!("{cs} {tag}"),
            aircraft: a.id.clone(),
            count: 2,
            sorties: 2,
            from_s: 0.0,
            until_s: None,
            response_s: None,
            base: [base[0].round(), base[1].round()],
            load: None,
        });
    }
    out
}

/// The organic air defence a side facing enemy aircraft takes: one vehicle or team behind its
/// start (plan AIR-SUPPORT §8).
fn air_defence_unit(
    ds: &DataSet,
    map: &BakedMap,
    orbat: &Orbat,
    year: i32,
    anchor: Vec2,
    face: Vec2,
    taken: &mut Vec<Vec2>,
) -> Option<UnitDef> {
    let pick = orbat.air_defence.iter().find(|id| {
        ds.vehicle(id).is_some_and(|v| v.in_service.contains(year))
            || ds.squad(id).is_some_and(|s| s.anti_air.iter().any(|w| w.in_service.contains(year)))
    })?;
    let class = ds.vehicle(pick).map_or("m1", |v| v.id.as_str());
    let speed = map.mobility(class).or_else(|| map.mobility("m1")).map(|m| &m.speed)?;
    let at = snap(map, speed, add(anchor, face, -300.0), taken, 30.0).unwrap_or(anchor);
    taken.push(at);
    let squad = ds.squad(pick).is_some();
    Some(UnitDef {
        callsign: "AD1".into(),
        vehicle: if squad { String::new() } else { pick.clone() },
        position: pt(at),
        heading_deg: face[0].atan2(face[1]).to_degrees().rem_euclid(360.0).round(),
        platoon: Some("AD".into()),
        squad: squad.then(|| pick.clone()),
        mounted_in: None,
        cargo: None,
        ammo_fraction: None,
        fuel_fraction: None,
        kit: None,
    })
}

/// A minefield across the attacker's route `MINEFIELD_OUT_M` out from the objective.
#[allow(clippy::too_many_arguments)]
fn minefield(
    ds: &DataSet,
    map: &BakedMap,
    orbat: &Orbat,
    year: i32,
    obj: Vec2,
    toward: Vec2,
    route: Option<&[Vec2]>,
) -> Option<ObstacleDef> {
    let mine = orbat.mines.iter().filter_map(|m| ds.obstacles.mine(m)).find(|m| m.in_service.contains(year))?;
    // Where the attacker's route passes the minefield's distance, else on the axis.
    let at = |out_m: f64| {
        route
            .and_then(|r| {
                r.iter().copied().min_by(|a, b| (dist(*a, obj) - out_m).abs().total_cmp(&(dist(*b, obj) - out_m).abs()))
            })
            .unwrap_or_else(|| add(obj, toward, out_m))
    };
    // Sited where the defence on the objective watches it (FM 90-7 (1994) ch. 1: an obstacle is
    // covered by observed fire); the first distance from which the band's centre is seen.
    let g = terrain::ground::Ground::new(map, &ds.terrain);
    let seen = |c: Vec2| {
        let s = terrain::los::sight(&g, obj, MINEFIELD_EYE_M, c, &[1.0]);
        s.any() && s.transmittance > 0.2
    };
    let centre =
        MINEFIELD_OUT_CHOICES_M.iter().map(|&d| at(d)).find(|c| seen(*c)).unwrap_or_else(|| at(MINEFIELD_OUT_M));
    let across = [toward[1], -toward[0]];
    Some(ObstacleDef {
        kind: "minefield".into(),
        points: vec![pt(add(centre, across, -MINEFIELD_HALF_M)), pt(add(centre, across, MINEFIELD_HALF_M))],
        width_m: None,
        height_m: None,
        mines: vec![(mine.id.clone(), MINEFIELD_DENSITY)],
        reported: false,
    })
}

/// Reserve demolitions on the bridges the attacker's route crosses inside the defence's depth.
/// A bridge is prepared only while the attacker keeps a way to the objective with every
/// prepared bridge blown (a ford or another bridge): the obstacle turns or delays him, it never
/// closes the battle (FM 3-90 (2023) ch. 6: obstacles shape the enemy into the engagement area;
/// FM 3-34.214 (2007) ch. 4, reserve demolitions on the routes the defence must deny last).
fn reserve_demolitions(
    map: &BakedMap,
    speed: &Grid<u8>,
    obj: Vec2,
    start: Vec2,
    route: Option<&[Vec2]>,
) -> Vec<DemolitionDef> {
    let Some(route) = route else { return Vec::new() };
    let on_route = |c: Vec2| {
        route.windows(2).any(|w| {
            let (a, b) = (w[0], w[1]);
            let ab = [b[0] - a[0], b[1] - a[1]];
            let l2 = (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-9);
            let t = (((c[0] - a[0]) * ab[0] + (c[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0);
            dist(c, [a[0] + t * ab[0], a[1] + t * ab[1]]) < 40.0
        })
    };
    let mut blown = speed.clone();
    let mut pf = Pathfinder::new();
    let cell = map.elevation.cell;
    let mut out = Vec::new();
    for b in &map.bridges {
        let c = [b.centre[0] as f64, b.centre[1] as f64];
        if !(DEMOLITION_FROM_M..=DEMOLITION_TO_M).contains(&dist(c, obj)) || !on_route(c) {
            continue;
        }
        let keep: Vec<(u32, u8)> = b.cells.iter().map(|&i| (i, blown.data[i as usize])).collect();
        for &(i, _) in &keep {
            blown.data[i as usize] = 0;
        }
        if pf.find(&blown, cell, start, obj).is_some() {
            out.push(DemolitionDef {
                at: pt(c),
                at_s: None,
                code_word: None,
                enemy_within_m: Some(DEMOLITION_TRIGGER_M),
            });
        } else {
            // The only crossing left: not prepared.
            for (i, v) in keep {
                blown.data[i as usize] = v;
            }
        }
    }
    out
}

/// Generate the scenario. Configured vehicles come from `p.configs`; the result passes
/// `scenario_problems` or is refused.
pub fn generate(p: &BattleParams, ds: &DataSet, map: &BakedMap) -> Result<ScenarioDef, String> {
    let with;
    let ds = if p.configs.is_empty() {
        ds
    } else {
        with = ds.plus_configs(&p.configs)?;
        &with
    };
    let po = ds.orbat(&p.player.doctrine).ok_or_else(|| format!("NO ORDER OF BATTLE FOR {}", p.player.doctrine))?;
    let eo = ds.orbat(&p.enemy.doctrine).ok_or_else(|| format!("NO ORDER OF BATTLE FOR {}", p.enemy.doctrine))?;
    let (py, ey) = (p.player_year(), p.enemy_year());
    let mut player = forces::picked(&p.player, po, py, ds)?;
    if player.is_empty() {
        return Err("PICK AT LEAST ONE PLATOON".into());
    }
    let mut enemy = match &p.enemy.auto {
        Some(a) => forces::auto(a, p.mission, forces::vehicles(&player), eo, ey, ds)?,
        None => forces::picked(&p.enemy, eo, ey, ds)?,
    };
    // Engineers (TODO D13e): the engineer platoon goes with the force, after the ratio is set
    // (it adds no fighting vehicles the ratio should count against).
    if p.player.engineers
        && let Some(e) = forces::engineer_platoon(po, py, ds)
    {
        player.push(e);
    }
    if p.enemy.engineers
        && let Some(e) = forces::engineer_platoon(eo, ey, ds)
    {
        enemy.push(e);
    }
    if enemy.is_empty() {
        return Err("THE ENEMY HAS NO PLATOONS".into());
    }
    let mut rng = ChaCha8Rng::seed_from_u64(terrain::noise::hash_u64(p.seed ^ STREAM));
    let short = p.assists.short_battle;
    let base = if p.mission == BattleMission::Meeting { MEETING_STAND_OFF_M } else { STAND_OFF_M };
    let stand_off = base * if short { 0.65 } else { 1.0 };
    let (player_moves, enemy_moves) = match p.mission {
        BattleMission::Attack | BattleMission::ReconInForce => (true, false),
        BattleMission::Defend | BattleMission::Delay | BattleMission::Waves => (false, true),
        BattleMission::Meeting => (true, true),
    };
    let (ps, es) = (speed_of(map, lead(&player))?, speed_of(map, lead(&enemy))?);
    let site: Site = site::choose(map, ps, es, player_moves, enemy_moves, stand_off, &mut rng)?;
    let name = OBJECTIVE_NAMES[(unit01(&mut rng) * OBJECTIVE_NAMES.len() as f64) as usize % OBJECTIVE_NAMES.len()];
    // The display adds "OBJ" to objective names; the briefing says it in full.
    let objective = name.to_owned();
    let (obj, u) = (site.objective, site.toward_enemy);
    let neg = [-u[0], -u[1]];
    let mut taken = Vec::new();
    // Start positions: movers in their zones, defenders behind the objective, a screen forward.
    let (p_anchor, p_face) = match p.mission {
        BattleMission::Defend | BattleMission::Waves => (add(obj, u, -DEFENDER_START_M), u),
        // The delaying force starts forward of the objective, toward the enemy.
        BattleMission::Delay => (add(obj, u, SCREEN_M * 0.6), u),
        _ => (site.player_zone, u),
    };
    let (e_anchor, e_face) = match p.mission {
        BattleMission::Attack => (add(obj, u, DEFENDER_START_M), neg),
        BattleMission::ReconInForce => (add(obj, u, -SCREEN_M * 0.6), neg),
        _ => (site.enemy_zone, neg),
    };
    let pp = place(map, ds, po, &p.player.doctrine, &player, p_anchor, p_face, 500.0, &mut taken)?;
    let ep = place(map, ds, eo, &p.enemy.doctrine, &enemy, e_anchor, e_face, 500.0, &mut taken)?;
    let p_route = site.player_route.clone().unwrap_or_else(|| vec![site.player_zone, obj]);
    let e_route = site.enemy_route.clone().unwrap_or_else(|| vec![site.enemy_zone, obj]);
    let (p_tasks, e_tasks) = match p.mission {
        BattleMission::Attack => {
            (attack_tasks(&pp, &p_route, &objective, obj), defend_tasks(&ep, &objective, obj, neg, false))
        }
        BattleMission::ReconInForce => {
            (attack_tasks(&pp, &p_route, &objective, obj), defend_tasks(&ep, &objective, obj, neg, true))
        }
        BattleMission::Defend => {
            (defend_tasks(&pp, &objective, obj, u, false), attack_tasks(&ep, &e_route, &objective, obj))
        }
        BattleMission::Delay => {
            (defend_tasks(&pp, &objective, obj, u, true), attack_tasks(&ep, &e_route, &objective, obj))
        }
        BattleMission::Waves => (
            defend_tasks(&pp, &objective, obj, u, false),
            in_waves(
                attack_tasks(&ep, &e_route, &objective, obj),
                if short { p.length_min.min(20) } else { p.length_min } as f64 * 60.0,
            ),
        ),
        BattleMission::Meeting => {
            (attack_tasks(&pp, &p_route, &objective, obj), attack_tasks(&ep, &e_route, &objective, obj))
        }
    };
    let date = (p.year, p.month.clamp(1, 12), 15);
    let latitude = 50.0;
    // The brigade's battery and the battalion's mortars (TODO NAT20), both with FIRE SUPPORT on.
    let fire = |f: &sim_data::ForceParams, o: &Orbat, year: i32, start: Vec2, face: Vec2, n: u32| {
        if !f.battery {
            return Vec::new();
        }
        let arty = battery(ds, map, &o.batteries, BATTERY_BACK_M, year, start, face, obj, &format!("ARTY {n}"));
        let mortars = battery(ds, map, &o.mortars, MORTAR_BACK_M, year, start, face, obj, &format!("MORTARS {n}"));
        arty.into_iter().chain(mortars).collect::<Vec<_>>()
    };
    let p_fire = fire(&p.player, po, py, p_anchor, p_face, 1);
    let e_fire = fire(&p.enemy, eo, ey, e_anchor, e_face, 2);
    let p_radar = if p.player.radar { radar(ds, map, po, py, p_anchor, p_face, "RADAR 1") } else { Vec::new() };
    let e_radar = if p.enemy.radar { radar(ds, map, eo, ey, e_anchor, e_face, "RADAR 2") } else { Vec::new() };
    let defender_obstacles =
        |f: &sim_data::ForceParams, o: &Orbat, year: i32, defends: bool, toward: Vec2, route: Option<&[Vec2]>| {
            (f.obstacles && defends)
                .then(|| minefield(ds, map, o, year, obj, toward, route))
                .flatten()
                .into_iter()
                .collect::<Vec<_>>()
        };
    let p_obst = defender_obstacles(&p.player, po, py, p.mission.player_defends(), u, site.enemy_route.as_deref());
    let e_obst = defender_obstacles(
        &p.enemy,
        eo,
        ey,
        matches!(p.mission, BattleMission::Attack | BattleMission::ReconInForce),
        neg,
        site.player_route.as_deref(),
    );
    let p_demo = if p.player.obstacles && p.mission.player_defends() {
        reserve_demolitions(map, es, obj, site.enemy_zone, site.enemy_route.as_deref())
    } else {
        Vec::new()
    };
    let e_demo = if p.enemy.obstacles && matches!(p.mission, BattleMission::Attack | BattleMission::ReconInForce) {
        reserve_demolitions(map, ps, obj, site.player_zone, site.player_route.as_deref())
    } else {
        Vec::new()
    };
    let supply = if p.assists.full_resupply {
        let at = snap(map, ps, add(p_anchor, p_face, -500.0), &taken, 30.0).unwrap_or(p_anchor);
        vec![SupplyPointDef {
            callsign: "SP 1".into(),
            position: pt(at),
            unlimited: true,
            fuel_l: 0.0,
            rounds: Vec::new(),
            smoke_salvos: 0,
        }]
    } else {
        Vec::new()
    };
    // Air support and the air defence that faces it (plan AIR-SUPPORT §8).
    let p_air = if p.player.air { air_assets(ds, map, po, py, p_anchor, p_face, "1") } else { Vec::new() };
    let e_air = if p.enemy.air { air_assets(ds, map, eo, ey, e_anchor, e_face, "2") } else { Vec::new() };
    let mut p_units = pp.units.clone();
    let mut e_units = ep.units.clone();
    // Crew levels of picked platoons (TODO V1), by the callsign each was placed under.
    let platoon_crew = |f: &sim_data::ForceParams, placed: &Placed| -> Vec<(String, String)> {
        f.platoons
            .iter()
            .zip(&placed.platoons)
            .filter_map(|(pick, (pc, _))| Some((pc.clone(), pick.crew.clone()?)))
            .collect()
    };
    let p_crew = platoon_crew(&p.player, &pp);
    let e_crew = if p.enemy.auto.is_some() { Vec::new() } else { platoon_crew(&p.enemy, &ep) };
    if p.player.engineers {
        fit_breach_kits(ds, po, py, &pp, &mut p_units);
    }
    if p.enemy.engineers {
        fit_breach_kits(ds, eo, ey, &ep, &mut e_units);
    }
    if !e_air.is_empty()
        && let Some(u) = air_defence_unit(ds, map, po, py, p_anchor, p_face, &mut taken)
    {
        p_units.push(u);
    }
    if !p_air.is_empty()
        && let Some(u) = air_defence_unit(ds, map, eo, ey, e_anchor, e_face, &mut taken)
    {
        e_units.push(u);
    }
    let enemy_name =
        if eo.side_name == po.side_name { format!("{} (ENEMY)", eo.side_name) } else { eo.side_name.clone() };
    let length_min = if short { p.length_min.min(20) } else { p.length_min };
    let wind_from = (unit01(&mut rng) * 36.0).floor() * 10.0;
    let wind_speed = 1.0 + (unit01(&mut rng) * 10.0).floor() * 0.5;
    let moon = (unit01(&mut rng) * 10.0).floor() / 10.0;
    let mut def = ScenarioDef {
        id: format!("qb-{}-{}", p.map.id, p.seed),
        name: match p.operation {
            Some(n) => format!("OPERATION, BATTLE {n}: {} {objective}", p.mission.label()),
            None => format!("QUICK BATTLE: {} {objective}", p.mission.label()),
        },
        date,
        start_time_s: start_time_s(p.time, date, latitude),
        map: p.map.clone(),
        seed: p.seed,
        sides: vec![
            SideDef {
                name: po.side_name.clone(),
                doctrine: p.player.doctrine.clone(),
                tech_year: p.player.tech_year,
                units: p_units,
                ai: Some(AiPlan { tasks: p_tasks }),
                fire_support: p_fire,
                supply_points: supply,
                collection_point: None,
                platoon_crew: p_crew,
                crew: p.player.crew.clone(),
                obstacles: p_obst,
                demolitions: p_demo,
                jammers: Vec::new(),
                radars: p_radar,
                air_support: p_air,
            },
            SideDef {
                name: enemy_name,
                doctrine: p.enemy.doctrine.clone(),
                tech_year: p.enemy.tech_year,
                units: e_units,
                ai: Some(AiPlan { tasks: e_tasks }),
                fire_support: e_fire,
                supply_points: Vec::new(),
                collection_point: None,
                platoon_crew: e_crew,
                crew: p.enemy.crew.clone(),
                obstacles: e_obst,
                demolitions: e_demo,
                jammers: Vec::new(),
                radars: e_radar,
                air_support: e_air,
            },
        ],
        objectives: vec![ObjectiveDef { name: objective.clone(), centre: pt(obj), radius_m: site.radius_m }],
        victory: Some(VictoryDef {
            time_limit_s: length_min as f64 * 60.0,
            objective: Some(objective.clone()),
            attacker: if p.mission.player_attacks() { 0 } else { 1 },
            destroyed_fraction: 0.7,
            meeting: p.mission == BattleMission::Meeting,
        }),
        briefing: None,
        weather: WeatherDef {
            wind_from_deg: wind_from,
            wind_speed_mps: wind_speed,
            preset: p.weather.clone(),
            latitude_deg: latitude,
            moon_phase: moon,
            ..WeatherDef::default()
        },
        logistics: Vec::new(),
        assists: p.assists,
        realism: p.realism,
        campaign: None,
        configs: p
            .configs
            .iter()
            .filter(|c| {
                let id = c.id();
                [&pp.units, &ep.units].iter().any(|u| u.iter().any(|u| u.vehicle == id))
            })
            .cloned()
            .collect(),
        generated: Some(p.clone()),
    };
    def.briefing = Some(brief::briefing(&def, p, ds, &player, &enemy, &site, length_min));
    let problems = sim_data::scenario_problems(&def, ds);
    if !problems.is_empty() {
        return Err(problems.join("; "));
    }
    Ok(def)
}
