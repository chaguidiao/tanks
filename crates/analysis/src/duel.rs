//! Monte-Carlo duels on a flat, open map (validation harness, DESIGN.md §10; TODO I3 mutual
//! engagement): one shooter (a vehicle, a configured vehicle or a squad) against one target vehicle
//! at each range. `tanks-headless duel` writes the rows as CSV; the WORKSHOP runs a mutual duel
//! against an opponent (TODO Q7).

use std::sync::Arc;

use sim::view::{Condition, WeaponsStatus};
use sim::{Addressee, Command, EntityId, Event, SideId, Sim};
use sim_data::{DataSet, MapRef, ScenarioDef, SideDef, UnitDef, VehicleConfig};
use terrain::mobility::MobilityClass;
use terrain::{AuthoringPackage, MapManifest};

/// What to run.
#[derive(Debug, Clone)]
pub struct DuelParams {
    /// Vehicle id (a configured one `<base>~<name>` with its configuration in `configs`), or a squad.
    pub shooter: String,
    pub target: String,
    pub year: i32,
    pub ranges: Vec<f64>,
    pub trials: u64,
    /// The target fights back (TODO I3); else it holds fire.
    pub mutual: bool,
    /// The target stands side on to the shooter.
    pub side_on: bool,
    pub configs: Vec<VehicleConfig>,
    /// Crew quality levels of shooter and target (TODO Q7); None = trained.
    pub crews: [Option<String>; 2],
}

/// Results at one range.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DuelRow {
    pub range_m: f64,
    pub trials: u64,
    pub mean_detect_s: f64,
    pub mean_first_shot_s: f64,
    pub ph_first_round: f64,
    pub ph_all_rounds: f64,
    pub p_pen_given_hit: f64,
    pub kill_within_120s: f64,
    pub mean_time_to_kill_s: f64,
    pub mean_rounds_to_kill: f64,
    /// Mutual: share of trials each side put the other out of the fight first, and neither.
    pub shooter_wins: f64,
    pub target_wins: f64,
    pub both_survive: f64,
    pub mean_target_time_to_kill_s: f64,
}

fn side(name: &str, doctrine: &str, unit: UnitDef, crew: Option<String>) -> SideDef {
    SideDef {
        name: name.into(),
        doctrine: doctrine.into(),
        tech_year: None,
        units: vec![unit],
        ai: None,
        fire_support: vec![],
        supply_points: vec![],
        collection_point: None,
        platoon_crew: Vec::new(),
        crew,
        obstacles: vec![],
        demolitions: vec![],
        jammers: vec![],
        radars: Vec::new(),
        air_support: vec![],
    }
}

fn unit(cs: &str, vehicle: String, squad: Option<String>, position: [f64; 2], heading_deg: f64) -> UnitDef {
    UnitDef {
        callsign: cs.into(),
        vehicle,
        position,
        heading_deg,
        platoon: None,
        squad,
        mounted_in: None,
        cargo: None,
        ammo_fraction: None,
        fuel_fraction: None,
        kit: None,
    }
}

/// Run the duel: one row per range, in order. `progress` is called after each range.
pub fn run(ds: &DataSet, p: &DuelParams, mut progress: impl FnMut(usize)) -> Result<Vec<DuelRow>, String> {
    let squad_shooter = ds.squad(&p.shooter).is_some();
    let max_r = p.ranges.iter().copied().fold(0.0, f64::max);
    let m = MapManifest {
        id: "duel".into(),
        name: "duel".into(),
        width_cells: 200,
        height_cells: ((max_r + 800.0) / 4.0) as usize,
        cell_size_m: 4.0,
        seed: 1,
        recipe: None,
    };
    let mut pkg = AuthoringPackage::new_flat(m, 100.0);
    pkg.landcover.data.fill(ds.terrain.landcover_id("road").ok_or("no road class")?); // no micro-relief
    let classes: Vec<MobilityClass> = terrain::mobility::all_classes(ds);
    let map = Arc::new(terrain::bake(&pkg, &ds.terrain, &classes));
    let data = Arc::new(ds.clone());
    let out_of_fight =
        |sim: &Sim, k: usize| matches!(sim.truth().condition[k], Condition::Destroyed | Condition::FirepowerKill);
    let mut rows = Vec::new();
    for (ri, &r) in p.ranges.iter().enumerate() {
        let (mut det, mut det_n, mut first, mut first_n) = (0.0, 0usize, 0.0, 0usize);
        let (mut fr_hit, mut fr_n, mut hits, mut shots, mut pens) = (0usize, 0usize, 0usize, 0usize, 0usize);
        let (mut kills, mut ttk, mut rtk) = (0usize, 0.0, 0.0);
        let (mut a_wins, mut b_wins, mut neither, mut b_ttk) = (0usize, 0usize, 0usize, 0.0);
        for trial in 0..p.trials {
            let shooter = unit(
                "S",
                if squad_shooter { String::new() } else { p.shooter.clone() },
                squad_shooter.then(|| p.shooter.clone()),
                [400.0, 200.0],
                0.0,
            );
            let target = unit("T", p.target.clone(), None, [400.0, 200.0 + r], if p.side_on { 90.0 } else { 180.0 });
            let sc = ScenarioDef {
                id: "duel".into(),
                name: "duel".into(),
                date: (p.year, 6, 1),
                start_time_s: 10 * 3600,
                map: MapRef { id: "duel".into(), recipe: String::new(), seed: 1, size_m: 0.0 },
                seed: trial + 1,
                sides: vec![
                    side("A", "western-combined", shooter, p.crews[0].clone()),
                    side("B", "generic-opfor", target, p.crews[1].clone()),
                ],
                objectives: vec![],
                victory: None,
                weather: Default::default(),
                briefing: None,
                logistics: vec![],
                assists: Default::default(),
                realism: Default::default(),
                campaign: None,
                configs: p.configs.clone(),
                generated: None,
            };
            let mut sim = Sim::new(&sc, data.clone(), map.clone())?;
            if !p.mutual {
                sim.submit_immediate(
                    SideId(1),
                    Command::WeaponsControl { to: Addressee::Unit(EntityId(2)), status: WeaponsStatus::Hold },
                );
            }
            if let Some(s) = sim.truth_mut().squad[0].as_mut() {
                s.sprung = true;
                s.halted_s = 1000.0;
                for w in s.weapons.iter_mut() {
                    w.bursts = 0; // launchers only
                }
            }
            let (mut seen, mut rounds, mut results) = (false, 0, 0);
            for _ in 0..(120 * sim::TICK_HZ) {
                for e in sim.step() {
                    match e {
                        Event::Fired { unit: EntityId(1), .. } => {
                            if rounds == 0 {
                                first += sim.time_s();
                                first_n += 1;
                            }
                            rounds += 1;
                        }
                        Event::ShotResult { unit: EntityId(1), hit, .. } => {
                            shots += 1;
                            results += 1;
                            hits += hit as usize;
                            if results == 1 {
                                fr_n += 1;
                                fr_hit += hit as usize;
                            }
                        }
                        Event::Hit { unit: EntityId(2), penetrated, .. } if penetrated => pens += 1,
                        _ => {}
                    }
                }
                if !seen && !sim.perceived(SideId(0)).contacts.is_empty() {
                    seen = true;
                    det += sim.time_s();
                    det_n += 1;
                }
                // Mutual: the first side to put the other out of the fight wins the trial.
                if p.mutual && out_of_fight(&sim, 0) && !out_of_fight(&sim, 1) {
                    b_wins += 1;
                    b_ttk += sim.time_s();
                    break;
                }
                if out_of_fight(&sim, 1) {
                    kills += 1;
                    ttk += sim.time_s();
                    rtk += rounds as f64;
                    a_wins += 1;
                    break;
                }
            }
            if !out_of_fight(&sim, 0) && !out_of_fight(&sim, 1) {
                neither += 1;
            }
        }
        let div = |a: f64, b: usize| if b > 0 { a / b as f64 } else { f64::NAN };
        let n = p.trials as f64;
        rows.push(DuelRow {
            range_m: r,
            trials: p.trials,
            mean_detect_s: div(det, det_n),
            mean_first_shot_s: div(first, first_n),
            ph_first_round: div(fr_hit as f64, fr_n),
            ph_all_rounds: div(hits as f64, shots),
            p_pen_given_hit: div(pens as f64, hits),
            kill_within_120s: kills as f64 / n,
            mean_time_to_kill_s: div(ttk, kills),
            mean_rounds_to_kill: div(rtk, kills),
            shooter_wins: a_wins as f64 / n,
            target_wins: b_wins as f64 / n,
            both_survive: neither as f64 / n,
            mean_target_time_to_kill_s: div(b_ttk, b_wins),
        });
        progress(ri + 1);
    }
    Ok(rows)
}
