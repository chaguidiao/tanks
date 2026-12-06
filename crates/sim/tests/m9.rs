//! M9 Tier 3: active protection (T1) and roof screens (T2) as workshop modules.

mod common;

use common::*;
use sim::view::WeaponsStatus;
use sim::{Addressee, Command, Event, SideId, Sim};
use sim_data::VehicleConfig;

const BLUE: SideId = SideId(0);
const RED: SideId = SideId(1);

/// A Red Kornet-class team 1.5 km from a Blue M1A2 SEP (2021) holding fire; with `trophy` the
/// tank is the workshop configuration with the Trophy module.
fn kornet_on_abrams(seed: u64, trophy: bool) -> Sim {
    let ds = data();
    let m = map(&ds, 300, 600, "grassland", |_, _| 0.0);
    let vehicle = if trophy { "m1a2_sep~TROPHY" } else { "m1a2_sep" };
    let blue = vec![unit("1-1", vehicle, [600.0, 400.0], 90.0, None)];
    let red = vec![squad("AT", "at_team_r", [600.0, 1900.0], Some("2-D"), None)];
    let mut sc = scenario(10 * 3600, blue, red);
    sc.date = (2021, 6, 1);
    sc.seed = seed;
    if trophy {
        sc.configs = vec![VehicleConfig {
            name: "TROPHY".into(),
            base: "m1a2_sep".into(),
            modules: vec!["aps_trophy".into()],
            load: vec![],
            what_if: false,
        }];
    }
    let mut sim = Sim::new(&sc, ds, m).unwrap();
    sim.set_ai_enabled(RED, false);
    let tank = sim.truth().id[0];
    sim.submit_immediate(BLUE, Command::WeaponsControl { to: Addressee::Unit(tank), status: WeaponsStatus::Hold });
    sim.truth_mut().squad[1].as_mut().unwrap().halted_s = 120.0;
    sim
}

fn missile_outcomes(sim: &mut Sim) -> (usize, usize, usize) {
    let team = sim.truth().id[1];
    let (mut shots, mut hits, mut intercepts) = (0, 0, 0);
    for e in run(sim, 300.0) {
        match e {
            Event::Fired { unit, .. } if unit == team => shots += 1,
            Event::ShotResult { unit, hit: true, .. } if unit == team => hits += 1,
            Event::ApsIntercept { screen: false, .. } => intercepts += 1,
            _ => {}
        }
    }
    (shots, hits, intercepts)
}

#[test]
fn trophy_defeats_most_missiles_until_its_charges_run_out() {
    let (mut with, mut without) = ((0, 0, 0), (0, 0, 0));
    for seed in 1..=4 {
        let a = missile_outcomes(&mut kornet_on_abrams(seed, true));
        let b = missile_outcomes(&mut kornet_on_abrams(seed, false));
        with = (with.0 + a.0, with.1 + a.1, with.2 + a.2);
        without = (without.0 + b.0, without.1 + b.1, without.2 + b.2);
    }
    assert!(without.0 > 0 && without.1 > 0, "the team fires and hits the bare tank: {without:?}");
    assert_eq!(without.2, 0, "no interceptions without the module");
    assert!(with.2 > 0, "Trophy intercepts: {with:?}");
    assert!(with.1 < without.1, "fewer hits with Trophy: {with:?} vs {without:?}");
}

#[test]
fn protection_modules_resolve_by_date_and_fit() {
    let ds = data();
    let cfg = |base: &str, m: &str, what_if: bool| VehicleConfig {
        name: "X".into(),
        base: base.into(),
        modules: vec![m.into()],
        load: vec![],
        what_if,
    };
    let v = ds.resolve(&cfg("m1a2_sep", "aps_trophy", false)).unwrap();
    assert_eq!(v.armour.aps.as_ref().unwrap().charges, 4);
    assert!(v.in_service.from >= 2020, "the configuration exists from the module's date");
    assert!(ds.resolve(&cfg("t72b", "aps_arena", false)).is_err(), "Arena was never fielded: what-if only");
    assert!(ds.resolve(&cfg("t72b", "aps_arena", true)).is_ok());
    let s = ds.resolve(&cfg("t90a", "screen_cage", false)).unwrap();
    assert!(s.armour.roof_screen.is_some());
}

/// Seconds until a Blue M1A2 SEP first detects a halted T-90A 5.8 km away (2010), with or without
/// a multispectral camouflage kit on the T-90A; None within the time. (At shorter ranges its
/// second-generation thermal sight resolves far more than detection needs, and the kit hardly
/// matters: signature management pays at long range.)
fn time_to_detect(seed: u64, camo: bool) -> Option<f64> {
    let ds = data();
    let m = map(&ds, 300, 1600, "grassland", |_, _| 0.0);
    let vehicle = if camo { "t90a~NAKIDKA" } else { "t90a" };
    let blue = vec![unit("1-1", "m1a2_sep", [600.0, 200.0], 0.0, None)];
    let red = vec![unit("9-1", vehicle, [600.0, 6000.0], 180.0, None)];
    let mut sc = scenario(12 * 3600, blue, red);
    sc.date = (2010, 6, 1);
    sc.seed = seed;
    if camo {
        sc.configs = vec![VehicleConfig {
            name: "NAKIDKA".into(),
            base: "t90a".into(),
            modules: vec!["camo_nakidka".into()],
            load: vec![],
            what_if: false,
        }];
    }
    let mut sim = Sim::new(&sc, ds, m).unwrap();
    for t in 0..(600 * sim::TICK_HZ) {
        sim.step();
        if sim.truth().sensors[0].as_ref().is_some_and(|s| !s.tracks.is_empty()) {
            return Some(t as f64 / sim::TICK_HZ as f64);
        }
    }
    None
}

#[test]
fn multispectral_camouflage_delays_detection() {
    let mean = |camo: bool| {
        let v: Vec<f64> = (1..=8).map(|s| time_to_detect(s, camo).unwrap_or(600.0)).collect();
        v.iter().sum::<f64>() / v.len() as f64
    };
    let (bare, camo) = (mean(false), mean(true));
    assert!(camo > bare * 1.3, "found later with the kit: {camo:.0} s against {bare:.0} s");
}
