//! TODO NAT12: the Strv 103's gun fixed in the hull, and suspensions that tilt.

mod common;

use common::*;
use sim::view::WeaponsStatus;
use sim::{Addressee, Command, Event, SideId, Sim};

/// The Strv 103 has no turret: a halted crew turns the whole tank onto a target off its bow and
/// fires only along the hull.
#[test]
fn a_hull_laid_gun_turns_the_tank_onto_its_target() {
    let ds = data();
    let m = map(&ds, 400, 400, "cropland", |_, _| 0.0);
    let sc = scenario(
        10 * 3600,
        // Facing north; the T-72A is due east.
        vec![unit("B1", "strv103c", [300.0, 800.0], 0.0, None)],
        vec![unit("R1", "t72a", [1300.0, 800.0], 270.0, None)],
    );
    let mut sim = Sim::new(&sc, ds, m).unwrap();
    let red = sim.truth().id[1];
    sim.submit_immediate(SideId(1), Command::WeaponsControl { to: Addressee::Unit(red), status: WeaponsStatus::Hold });
    let ev = run(&mut sim, 60.0);
    let fired: Vec<f64> = ev
        .iter()
        .filter_map(|e| match e {
            Event::Fired { unit, .. } if *unit == sim.truth().id[0] => Some(sim.truth().transform[0].heading),
            _ => None,
        })
        .collect();
    assert!(!fired.is_empty(), "the Strv 103 engages");
    let h = sim.truth().transform[0].heading;
    assert!((h - std::f64::consts::FRAC_PI_2).abs() < 0.05, "the hull points at the target: {h}");
    assert_eq!(sim.truth().gun[0].as_ref().unwrap().turret, h, "the gun points where the hull does");
}

/// The K2's and the Strv 103's suspension tilt adds to the depression the gun can reach.
#[test]
fn a_tilting_suspension_adds_depression() {
    let ds = data();
    let k2 = ds.vehicle("k2").unwrap();
    let leo = ds.vehicle("leopard2a4").unwrap();
    assert!((k2.gun.depression_with_tilt() - (-0.1745)).abs() < 1e-3, "{}", k2.gun.depression_with_tilt());
    assert_eq!(leo.gun.depression_with_tilt(), leo.gun.depression_rad.get(), "no tilt, no change");
    let s = ds.vehicle("strv103c").unwrap();
    assert!(s.armament.hull_laid && s.gun.depression_with_tilt() < -0.17);
}
