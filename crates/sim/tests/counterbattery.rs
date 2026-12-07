//! TODO F13 acceptance tests: weapon-locating radars, counter-battery fire and its effect on a
//! battery, the commander's counterfire, survivability moves.

mod common;

use std::sync::Arc;

use common::*;
use sim::{Command, DenyReason, Event, FireKind, FireReport, SideId, Sim};
use sim_data::{BatteryAssign, DataSet, RadarAssign, ScenarioDef};
use terrain::BakedMap;

const BLUE: SideId = SideId(0);
const RED: SideId = SideId(1);
const NOON: u32 = 12 * 3600;
const BLUE_GUNS: [f64; 2] = [1000.0, 500.0];
const RED_GUNS: [f64; 2] = [3000.0, 5500.0];
const TANK: [f64; 2] = [3000.0, 1000.0];
const RADAR: [f64; 2] = [3000.0, 500.0];

fn world() -> (Arc<DataSet>, Arc<BakedMap>) {
    let ds = data();
    let m = map(&ds, 1500, 1500, "cropland", |_, _| 0.0);
    (ds, m)
}

fn battery(cs: &str, id: &str, at: [f64; 2]) -> BatteryAssign {
    BatteryAssign {
        callsign: cs.into(),
        battery: id.into(),
        position: at,
        he_rounds: None,
        smoke_rounds: None,
        resupplies: None,
    }
}

/// Blue: a tank, a 155 mm battery (index 0) and, if `facing` is given, an AN/TPQ-36 facing it.
/// Red: a 2S3 battery (index 1) and nothing else.
fn setup(facing: Option<f64>, seed: u64) -> ScenarioDef {
    let mut sc = scenario(NOON, vec![unit("B1", "m1a1", TANK, 0.0, Some("1"))], vec![]);
    sc.seed = seed;
    sc.sides[0].fire_support = vec![battery("ARTY 1", "sph155_btry", BLUE_GUNS)];
    sc.sides[1].fire_support = vec![battery("RED ARTY", "sph152_btry", RED_GUNS)];
    if let Some(f) = facing {
        sc.sides[0].radars =
            vec![RadarAssign { radar: "tpq36".into(), callsign: "Q36".into(), position: RADAR, facing_deg: f }];
    }
    sc
}

fn run_events(sim: &mut Sim, seconds: f64) -> Vec<Event> {
    let mut out = Vec::new();
    for _ in 0..(seconds * sim::TICK_HZ as f64) as usize {
        out.extend(sim.step());
    }
    out
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn red_fires(sim: &mut Sim, volleys: u32) {
    sim.submit_immediate(RED, Command::CallForFire { battery: 1, at: TANK, kind: FireKind::He, volleys });
}

fn located(ev: &[Event]) -> Vec<[f64; 2]> {
    ev.iter()
        .filter_map(|e| match e {
            Event::BatteryLocated { side, at } if *side == BLUE => Some(*at),
            _ => None,
        })
        .collect()
}

#[test]
fn a_radar_locates_a_battery_that_fires_inside_its_sector() {
    let (ds, m) = world();
    let mut sim = Sim::new(&setup(Some(0.0), 7), ds, m).unwrap();
    red_fires(&mut sim, 4);
    let ev = run_events(&mut sim, 240.0);
    let loc = located(&ev);
    assert!(!loc.is_empty(), "no location from four volleys");
    // 5 km from the radar: about 25 m 1 sigma.
    for p in &loc {
        assert!(dist(*p, RED_GUNS) < 200.0, "located {p:?}, battery at {RED_GUNS:?}");
    }
    let pic = sim.perceived(BLUE);
    assert_eq!(pic.located_batteries.len(), loc.len());
    assert!(sim.perceived(RED).located_batteries.is_empty(), "the firing side learns nothing");
}

#[test]
fn a_radar_facing_away_or_out_of_range_locates_nothing() {
    for facing in [180.0, 90.0] {
        let (ds, m) = world();
        let mut sim = Sim::new(&setup(Some(facing), 7), ds, m).unwrap();
        red_fires(&mut sim, 4);
        assert!(located(&run_events(&mut sim, 240.0)).is_empty(), "facing {facing}");
    }
    // A radar is only fielded from its in-service date.
    let (ds, m) = world();
    let mut sc = setup(None, 7);
    sc.date = (1975, 6, 1);
    sc.sides[0].radars =
        vec![RadarAssign { radar: "tpq36".into(), callsign: "Q36".into(), position: RADAR, facing_deg: 0.0 }];
    assert!(Sim::new(&sc, ds, m).is_err(), "AN/TPQ-36 fielded 1982");
}

#[test]
fn counter_battery_fire_destroys_guns_and_a_battery_with_none_is_out_of_action() {
    let mut lost_any = false;
    for seed in 1..=4 {
        let (ds, m) = world();
        let mut sim = Sim::new(&setup(None, seed), ds, m).unwrap();
        // Blue fires its whole load on the Red position (it does not displace: Red is silent).
        let mut gun_lost = Vec::new();
        for _ in 0..6 {
            sim.submit_immediate(
                BLUE,
                Command::CallForFire { battery: 0, at: RED_GUNS, kind: FireKind::He, volleys: 3 },
            );
            for e in run_events(&mut sim, 200.0) {
                if let Event::FireSupport { side: RED, report: FireReport::GunLost { left }, .. } = e {
                    gun_lost.push(left);
                }
            }
        }
        let tubes = sim.perceived(RED).fire_support[0].tubes;
        assert_eq!(tubes, 6 - gun_lost.len() as u32, "seed {seed}: {gun_lost:?}");
        lost_any |= !gun_lost.is_empty();
        if tubes == 0 {
            red_fires(&mut sim, 1);
            let ev = run_events(&mut sim, 2.0);
            assert!(
                ev.iter().any(|e| matches!(
                    e,
                    Event::FireSupport { side: RED, report: FireReport::Denied(DenyReason::OutOfAction), .. }
                )),
                "seed {seed}"
            );
        }
    }
    assert!(lost_any, "no gun lost in four batteries' worth of fire on a battery position");
}

#[test]
fn the_commander_ai_fires_counter_battery_on_a_located_battery() {
    let (ds, m) = world();
    let mut sc = setup(Some(0.0), 7);
    sc.sides[0].ai = Some(sim_data::AiPlan { tasks: vec![] });
    let mut sim = Sim::new(&sc, ds, m).unwrap();
    red_fires(&mut sim, 4);
    let ev = run_events(&mut sim, 300.0);
    let loc = located(&ev);
    assert!(!loc.is_empty());
    let missions: Vec<[f64; 2]> = ev
        .iter()
        .filter_map(|e| match e {
            Event::FireSupport { side: BLUE, at, report: FireReport::Accepted { .. }, .. } => Some(*at),
            _ => None,
        })
        .collect();
    assert!(
        missions.iter().any(|at| loc.iter().any(|l| dist(*at, *l) < 1.0)),
        "no counterfire mission on {loc:?}: {missions:?}"
    );
}

#[test]
fn a_contact_near_own_forces_comes_before_counterfire() {
    let (ds, m) = world();
    let mut sc = setup(Some(0.0), 7);
    sc.sides[0].ai = Some(sim_data::AiPlan { tasks: vec![] });
    sc.sides[1].units = vec![unit("211", "t72b", [3000.0, 3000.0], 180.0, Some("21"))];
    let mut sim = Sim::new(&sc, ds, m).unwrap();
    for (side, k) in [(BLUE, 0), (RED, 1)] {
        let id = sim.truth().id[k];
        sim.submit_immediate(
            side,
            Command::WeaponsControl { to: sim::Addressee::Unit(id), status: sim::view::WeaponsStatus::Hold },
        );
    }
    red_fires(&mut sim, 4);
    let ev = run_events(&mut sim, 200.0);
    let first = ev.iter().find_map(|e| match e {
        Event::FireSupport { side: BLUE, at, report: FireReport::Accepted { .. }, .. } => Some(*at),
        _ => None,
    });
    let first = first.expect("a mission is called");
    assert!(dist(first, [3000.0, 3000.0]) < 300.0, "first mission at {first:?}, not on the tank 2 km away");
}

#[test]
fn a_survivability_move_takes_the_battery_out_of_its_located_position() {
    let (ds, m) = world();
    let dp = ds.fires.battery("sph152_btry").unwrap().displace.clone().unwrap();
    let mut sim = Sim::new(&setup(None, 7), ds, m).unwrap();
    for _ in 0..dp.after_missions {
        red_fires(&mut sim, 1);
        run_events(&mut sim, 130.0);
    }
    let moved = sim.perceived(RED).fire_support[0].pos;
    let step = dp.move_m.as_ref().unwrap().get();
    assert!((dist(moved, RED_GUNS) - step).abs() < 1.0, "moved to {moved:?}");
}

#[test]
fn counter_battery_is_deterministic() {
    let hash = || {
        let (ds, m) = world();
        let mut sc = setup(Some(0.0), 3);
        sc.sides[0].ai = Some(sim_data::AiPlan { tasks: vec![] });
        let mut sim = Sim::new(&sc, ds, m).unwrap();
        red_fires(&mut sim, 4);
        run_events(&mut sim, 400.0);
        sim.state_hash()
    };
    assert_eq!(hash(), hash());
}
