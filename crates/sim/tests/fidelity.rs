//! Fidelity items closed on 2026-12-06 (TODO B29, N8): reactive armour on roofs, trees setting
//! off shaped charges.

mod common;

use common::*;
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::SeedableRng;
use sim::gunnery::{self, Face, ShotGeometry};

/// A plunging shot from an upper floor at 60 m: 25 deg down onto the target's roof.
fn upper_floor(range: f64) -> ShotGeometry {
    ShotGeometry {
        range,
        visible: 1.0,
        bearing_to_shooter: std::f64::consts::FRAC_PI_2,
        target_heading: 0.0,
        crossing_speed: 0.0,
        shooter_moving: false,
        plunge: 25f64.to_radians(),
    }
}

fn perfect_sight(ds: &sim_data::DataSet) -> sim_data::FireControlDef {
    let mut fc = ds.vehicle("m1a1").unwrap().fire_control.clone();
    for s in [&mut fc.aim_error_mrad, &mut fc.ballistic_error_mrad, &mut fc.moving_error_mrad] {
        s.value = 0.0;
    }
    fc
}

#[test]
fn roof_bricks_meet_some_plunging_rockets() {
    // B29: Kontakt-1 containers on the front half of a T-72B's turret roof. A single-charge
    // PG-7VL from an upper floor meets a roof tile about as often as the data's roof coverage and
    // loses the tile's share of its penetration; the tandem PG-7VR spends the tile and keeps it.
    // A roof without reactive armour (T-72A) never fires a tile.
    let ds = data();
    let fc = perfect_sight(&ds);
    let t72b = ds.vehicle("t72b").unwrap();
    let era = t72b.armour.era.as_ref().unwrap();
    let cov = era.top_coverage.as_ref().unwrap().get();
    for (id, tandem) in [("rkt_pg7vl", false), ("rkt_pg7vr", true)] {
        let a = ds.ammo(id).unwrap();
        let full = a.flat_penetration_mm.as_ref().unwrap().get();
        let mut fired = 0;
        for seed in 0..400 {
            let mut rng = ChaCha8Rng::seed_from_u64(seed);
            let o = gunnery::resolve(
                &fc,
                t72b,
                10,
                a,
                &ds.penetration,
                &ds.damage,
                &upper_floor(60.0),
                (0.0, 0.0),
                &mut rng,
            );
            assert!(o.hit && o.face == Face::Top);
            if o.era_fired {
                fired += 1;
                let want = if tandem { full } else { full * (1.0 - era.ce_defeat.get()) };
                assert!((o.penetration_mm - want).abs() < 1e-9, "{id}: {} vs {want}", o.penetration_mm);
            }
        }
        let share = fired as f64 / 400.0;
        assert!((share - cov).abs() < 0.07, "{id}: {share:.2} of roof hits met a tile (coverage {cov})");
        let t72a = ds.vehicle("t72a").unwrap();
        let mut rng = ChaCha8Rng::seed_from_u64(1);
        for _ in 0..100 {
            let o = gunnery::resolve(
                &fc,
                t72a,
                10,
                a,
                &ds.penetration,
                &ds.damage,
                &upper_floor(60.0),
                (0.0, 0.0),
                &mut rng,
            );
            assert!(!o.era_fired, "no reactive armour on a T-72A");
        }
    }
}

#[test]
fn trees_set_off_shaped_charges_but_not_rods() {
    // N8 (TERRAIN.md §5.3): the chance follows 1 - exp(-share * tau) for HEAT; a sabot round
    // goes through; an open line of fire has no canopy.
    let ds = data();
    let share = ds.damage.canopy_fuze_share.get();
    let fc = perfect_sight(&ds);
    let t = ds.vehicle("t72a").unwrap();
    let side = ShotGeometry { plunge: 0.0, ..upper_floor(300.0) };
    for (id, heat) in [("heat_105", true), ("apfsds_105b", false)] {
        let a = ds.ammo(id).unwrap();
        for tau in [0.0, 0.7, 3.0] {
            let mut rng = ChaCha8Rng::seed_from_u64(7);
            let n = 4000;
            let set_off = (0..n)
                .filter(|_| {
                    let o = gunnery::resolve(&fc, t, 0, a, &ds.penetration, &ds.damage, &side, (0.0, 0.0), &mut rng);
                    gunnery::screen_by_trees(o, a, share, tau, &mut rng).predetonated
                })
                .count() as f64
                / n as f64;
            let want = if heat { 1.0 - (-share * tau).exp() } else { 0.0 };
            assert!((set_off - want).abs() < 0.03, "{id} tau {tau}: {set_off:.3} vs {want:.3}");
        }
    }
    // Optical depth: none over grass, about k * 50 m through 50 m of forest at sight height, and
    // for a top-attack dive the canopy above the roof (18 m stand, 2.3 m roof, 45 deg dive).
    let grass = map(&ds, 100, 100, "grassland", |_, _| 0.0);
    let g = terrain::ground::Ground::new(&grass, &ds.terrain);
    assert_eq!(gunnery::canopy_depth(&g, [20.0, 200.0], 2.0, [300.0, 200.0], 1.1, 2.3, None), 0.0);
    let wood = map_with(&ds, 100, 100, "grassland", |p| {
        let f = ds.terrain.landcover_id("deciduous_forest").unwrap();
        for j in 0..100 {
            for i in 60..72 {
                p.landcover.set(i, j, f);
            }
        }
    });
    let g = terrain::ground::Ground::new(&wood, &ds.terrain);
    let lc = ds.terrain.landcover(ds.terrain.landcover_id("deciduous_forest").unwrap());
    let k = lc.attenuation_per_m.get();
    let tau = gunnery::canopy_depth(&g, [20.0, 200.0], 2.0, [380.0, 200.0], 1.1, 2.3, None);
    assert!((tau / (k * 48.0) - 1.0).abs() < 0.2, "through the 48 m tree belt: tau {tau:.2}, k {k}");
    let dive = gunnery::canopy_depth(&g, [20.0, 200.0], 2.0, [260.0, 200.0], 1.1, 2.3, Some(45f64.to_radians()));
    let want = k * (lc.canopy_height_m.get() - 2.3) / 45f64.to_radians().sin();
    assert!((dive - want).abs() < 1e-9, "dive {dive} vs {want}");
}

/// One vehicle `id` on a flat map of soil `soil` (land cover grassland), ordered 600 m north.
fn drive_on(id: &str, soil: u8, to: [f64; 2]) -> (sim::Sim, Vec<sim::Event>) {
    let ds = data();
    let m = map_with(&ds, 400, 400, "grassland", |p| p.soil.data.fill(soil));
    let s = scenario(12 * 3600, vec![unit("1-1", id, [800.0, 400.0], 0.0, None)], vec![]);
    let mut sim = sim::Sim::new(&s, ds, m).unwrap();
    let u = sim.truth().id[0];
    sim.submit_immediate(
        sim::SideId(0),
        sim::Command::Move { unit: u, destination: to, via: vec![], speed_limit_mps: None },
    );
    let ev = run(&mut sim, 120.0);
    (sim, ev)
}

#[test]
fn a_truck_bogs_in_peat_where_a_tank_gets_through() {
    // N12: tyres sink and slip on organic soil (Wong): the Ural-4320's resistance beats its grip
    // on peat and it reports stuck; a T-72A on tracks drives on. On loam the truck is fine.
    let stuck = |ev: &[sim::Event]| ev.iter().any(|e| matches!(e, sim::Event::Stuck { .. }));
    let (truck, ev) = drive_on("ural4320", 3, [800.0, 1000.0]);
    assert!(stuck(&ev) && dist(truck.truth().transform[0].pos, [800.0, 400.0]) < 50.0, "the truck bogs in peat");
    let (tank, ev) = drive_on("t72a", 3, [800.0, 1000.0]);
    assert!(!stuck(&ev) && dist(tank.truth().transform[0].pos, [800.0, 1000.0]) < 100.0, "the tank gets through");
    let (truck, ev) = drive_on("ural4320", 0, [800.0, 1000.0]);
    assert!(!stuck(&ev) && dist(truck.truth().transform[0].pos, [800.0, 1000.0]) < 100.0, "on loam the truck drives");
}

#[test]
fn a_wheeled_vehicle_turns_on_a_circle_not_on_the_spot() {
    // N12: ordered to a point behind it, a tank pivots and drives straight; the truck needs its
    // turning circle (a wide arc or a slow multi-point turn), so it is later and further off the
    // straight line.
    let reach = |id: &str| {
        let ds = data();
        let m = map(&ds, 400, 400, "grassland", |_, _| 0.0);
        let s = scenario(12 * 3600, vec![unit("1-1", id, [800.0, 800.0], 0.0, None)], vec![]);
        let mut sim = sim::Sim::new(&s, ds, m).unwrap();
        let u = sim.truth().id[0];
        sim.submit_immediate(
            sim::SideId(0),
            sim::Command::Move { unit: u, destination: [800.0, 500.0], via: vec![], speed_limit_mps: Some(5.0) },
        );
        let mut max_off = 0.0f64;
        for t in 0..(240 * sim::TICK_HZ) {
            sim.step();
            let p = sim.truth().transform[0].pos;
            max_off = max_off.max((p[0] - 800.0).abs());
            if dist(p, [800.0, 500.0]) < 15.0 {
                return (t as f64 / sim::TICK_HZ as f64, max_off);
            }
        }
        (f64::INFINITY, max_off)
    };
    let (tank_t, tank_off) = reach("t72a");
    let (truck_t, truck_off) = reach("ural4320");
    println!(
        "about-turn and 300 m: tank {tank_t:.0} s ({tank_off:.0} m off line), truck {truck_t:.0} s ({truck_off:.0} m)"
    );
    assert!(truck_t.is_finite(), "the truck gets there");
    assert!(truck_off > tank_off + 5.0, "the truck swings wide");
}

#[test]
fn a_soft_kill_jammer_sees_only_infrared_tracked_missiles() {
    // T8: Shtora-1 on the T-90A as built jams SACLOS missiles with an infrared tracker (TOW,
    // Konkurs), not fire-and-forget seekers (Javelin) or laser beam riders (Kornet, Refleks).
    let ds = data();
    assert!(ds.vehicle("t90a").unwrap().armour.aps.is_some(), "Shtora-1 as built");
    for (id, jammable) in [
        ("atgm_tow2", true),
        ("atgm_sk5", true),
        ("atgm_javelin", false),
        ("atgm_kornet", false),
        ("atgm_refleks", false),
    ] {
        let th = gunnery::Threat::of(ds.ammo(id).unwrap(), false);
        assert!(
            matches!(th, Some(gunnery::Threat::Missile { command_guided, .. }) if command_guided == jammable),
            "{id}: {th:?}"
        );
    }
}
