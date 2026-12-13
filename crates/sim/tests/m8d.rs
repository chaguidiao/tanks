//! M8d tests: obstacles, mines and breaching (docs/plans/M8D-ENGINEERS.md).

mod common;

use ai::picture::PlatoonId;
use common::*;
use sim::{Command, Event, SideId, Sim};
use sim_data::{Formation, ObstacleDef, ScenarioDef, Technique};

const BLUE: SideId = SideId(0);
const RED: SideId = SideId(1);
const P1: PlatoonId = PlatoonId(1);

fn obstacle(kind: &str, points: &[[f64; 2]]) -> ObstacleDef {
    ObstacleDef {
        kind: kind.into(),
        points: points.to_vec(),
        width_m: None,
        height_m: None,
        mines: vec![],
        reported: false,
    }
}

fn minefield(points: &[[f64; 2]], density: f64) -> ObstacleDef {
    ObstacleDef { mines: vec![("at_pressure".into(), density)], ..obstacle("minefield", points) }
}

/// One Blue tank (or a platoon of `n`) at the south of a 1.6 × 2.4 km cropland map, one Red tank
/// far away to the north-east; `edit` places obstacles.
fn setup(n: usize, edit: impl FnOnce(&mut ScenarioDef)) -> Sim {
    let ds = data();
    let m = map(&ds, 400, 600, "cropland", |_, _| 0.0);
    let blue: Vec<_> = (0..n)
        .map(|i| unit(&format!("1-{}", i + 1), "m1a1", [700.0 + i as f64 * 40.0, 300.0], 0.0, Some("1")))
        .collect();
    // A T-72A: its sabot does not penetrate the M1A1's front, so the drills under test play out
    // (since NAT19 the T-72B's 3BM42 can, at about 1 km).
    let red = vec![unit("211", "t72a", [1500.0, 2300.0], 180.0, Some("21"))];
    let mut sc = scenario(10 * 3600, blue, red);
    edit(&mut sc);
    let mut sim = Sim::new(&sc, ds, m).unwrap();
    sim.set_ai_enabled(BLUE, false);
    sim.set_ai_enabled(RED, false);
    sim
}

fn drive(sim: &mut Sim, to: [f64; 2]) {
    let unit = sim.truth().id[0];
    sim.submit(BLUE, Command::Move { unit, destination: to, via: vec![], speed_limit_mps: None });
}

fn pmove(to: [f64; 2]) -> Command {
    Command::PlatoonMove {
        platoon: P1,
        destination: to,
        via: vec![],
        formation: Some(Formation::Column),
        technique: Technique::Traveling,
        speed_limit_mps: None,
    }
}

#[test]
fn an_unknown_ditch_stops_a_tank_at_its_near_edge_and_becomes_known() {
    // FM 90-7 / USMC TBS: an anti-tank ditch wider than the tank's trench crossing stops it.
    let mut sim = setup(1, |sc| sc.sides[1].obstacles.push(obstacle("ditch", &[[100.0, 800.0], [1500.0, 800.0]])));
    assert!(sim.perceived(BLUE).obstacles.is_empty(), "Blue does not know Red's ditch");
    assert_eq!(sim.perceived(RED).obstacles.len(), 1, "Red knows its own");
    drive(&mut sim, [700.0, 1500.0]);
    let ev = run(&mut sim, 180.0);
    let y = sim.truth().transform[0].pos[1];
    assert!((770.0..798.0).contains(&y), "halted short of the ditch at y 798: {y:.1}");
    assert!(ev.iter().any(|e| matches!(e, Event::ObstacleMet { obstacle: 0, .. })), "reports the obstacle");
    let seen = &sim.perceived(BLUE).obstacles;
    assert!(seen.len() == 1 && seen[0].kind == "ditch" && !seen[0].own, "{seen:?}");
}

#[test]
fn a_known_wall_is_planned_round() {
    // Blue's own dragon's teeth across most of the map, open at the east end: a platoon ordered
    // north plans round them (decision #2: a side plans round what it knows).
    let mut sim = setup(4, |sc| sc.sides[0].obstacles.push(obstacle("teeth", &[[0.0, 800.0], [1200.0, 800.0]])));
    sim.submit(BLUE, pmove([700.0, 1400.0]));
    let mut crossed_x: Vec<f64> = Vec::new();
    let mut last: Vec<[f64; 2]> = (0..4).map(|k| sim.truth().transform[k].pos).collect();
    for _ in 0..600 {
        run(&mut sim, 1.0);
        for (k, prev) in last.iter_mut().enumerate() {
            let p = sim.truth().transform[k].pos;
            if prev[1] < 800.0 && p[1] >= 800.0 && crossed_x.len() < 4 {
                crossed_x.push(p[0]);
            }
            *prev = p;
        }
    }
    let at: Vec<[f64; 2]> = (0..4).map(|k| sim.truth().transform[k].pos).collect();
    assert_eq!(
        crossed_x.len(),
        4,
        "every tank got past the line: {crossed_x:?} {at:?} {:?}",
        sim.perceived(BLUE).platoons[0].task
    );
    assert!(crossed_x.iter().all(|x| *x > 1200.0), "all through the gap: {crossed_x:?}");
    let ys: Vec<f64> = (0..4).map(|k| sim.truth().transform[k].pos[1]).collect();
    assert!(ys.iter().all(|y| *y > 1100.0), "arrived (a column stacks back from the leader): {ys:?}");
}

#[test]
fn wire_slows_a_tank_and_stops_men() {
    let mut sim = setup(1, |sc| {
        sc.sides[1].obstacles.push(obstacle("wire", &[[100.0, 800.0], [1500.0, 800.0]]));
        sc.sides[0].units.push(squad("1-1A", "rifle_squad_b", [900.0, 700.0], Some("9"), None));
    });
    drive(&mut sim, [700.0, 1200.0]);
    let squad = sim.truth().id[1];
    sim.submit(BLUE, Command::Move { unit: squad, destination: [900.0, 1000.0], via: vec![], speed_limit_mps: None });
    let ev = run(&mut sim, 300.0);
    let w = sim.truth();
    assert!(w.transform[0].pos[1] > 1100.0, "the tank crushed through: {:.0}", w.transform[0].pos[1]);
    let sy = w.transform[1].pos[1];
    assert!((740.0..800.0).contains(&sy), "the squad is held short of the wire: {sy:.1}");
    let _ = ev;
}

#[test]
fn a_dense_minefield_strikes_and_becomes_known() {
    // Five pressure mines per metre of front: about 99 % encounter (FM 20-32 ch. 2-3).
    let mut sim = setup(1, |sc| sc.sides[1].obstacles.push(minefield(&[[100.0, 800.0], [1500.0, 800.0]], 5.0)));
    drive(&mut sim, [700.0, 1200.0]);
    let ev = run(&mut sim, 200.0);
    let strike = ev.iter().find_map(|e| match e {
        Event::MineStrike { kit: false, kill, .. } => Some(*kill),
        _ => None,
    });
    assert!(strike.is_some(), "a strike crossing the field");
    let y = sim.truth().transform[0].pos[1];
    assert!((745.0..860.0).contains(&y), "stopped in the field: {y:.0}");
    assert_eq!(sim.perceived(BLUE).obstacles.len(), 1, "the strike reveals the field");
}

#[test]
fn obstacles_change_the_state_hash_only_when_present() {
    let a = setup(1, |_| {}).state_hash();
    let b = setup(1, |_| {}).state_hash();
    let c =
        setup(1, |sc| sc.sides[1].obstacles.push(obstacle("wire", &[[100.0, 800.0], [1500.0, 800.0]]))).state_hash();
    assert_eq!(a, b);
    assert_ne!(a, c);
}

fn reports(ev: &[Event]) -> Vec<sim::PlatoonReport> {
    ev.iter()
        .filter_map(|e| match e {
            Event::PlatoonReport { side: BLUE, report, .. } => Some(report.clone()),
            _ => None,
        })
        .collect()
}

fn ys(sim: &Sim, n: usize) -> Vec<f64> {
    (0..n).map(|k| sim.truth().transform[k].pos[1]).collect()
}

#[test]
fn a_platoon_sees_an_obstacle_and_bypasses_it() {
    // Red dragon's teeth across most of the map, open at the east end. Blue does not know of
    // them until it sees them, then re-plans round (default ON OBSTACLE: BYPASS).
    let mut sim = setup(4, |sc| sc.sides[1].obstacles.push(obstacle("teeth", &[[0.0, 800.0], [1200.0, 800.0]])));
    sim.submit(BLUE, pmove([700.0, 1400.0]));
    let ev = run(&mut sim, 600.0);
    assert!(ev.iter().any(|e| matches!(e, Event::ObstacleSeen { side: BLUE, obstacle: 0 })), "seen");
    let r = reports(&ev);
    assert!(
        r.iter()
            .any(|r| matches!(r, sim::PlatoonReport::Obstacle { reaction: ai::picture::ObstacleReaction::Bypass, .. })),
        "{r:?}"
    );
    let y = ys(&sim, 4);
    assert!(y.iter().all(|y| *y > 1100.0), "round and on: {y:?}");
}

#[test]
fn with_no_bypass_the_platoon_holds_short_and_says_so() {
    let mut sim = setup(4, |sc| sc.sides[1].obstacles.push(obstacle("teeth", &[[0.0, 800.0], [1600.0, 800.0]])));
    sim.submit(BLUE, pmove([700.0, 1400.0]));
    let ev = run(&mut sim, 300.0);
    let r = reports(&ev);
    assert!(r.contains(&sim::PlatoonReport::NoBypass), "{r:?}");
    assert!(ys(&sim, 4).iter().all(|y| *y < 790.0));
    assert_eq!(sim.perceived(BLUE).platoons[0].task, "HALTED AT OBSTACLE");
}

#[test]
fn a_plough_tank_breaches_a_minefield_and_the_platoon_goes_through_the_lane() {
    // FM 20-32 ch. 10: the plough starts 100 m short and ploughs 100 m past the far edge; the
    // platoon follows in column through the 4.5 m lane.
    let mut sim = setup(4, |sc| {
        sc.sides[1].obstacles.push(ObstacleDef {
            mines: vec![("at_pressure".into(), 0.6), ("at_full_width".into(), 0.3)],
            ..obstacle("minefield", &[[0.0, 800.0], [1600.0, 800.0]])
        });
        sc.sides[0].units[0].kit = Some("plough_b".into());
    });
    // Blue knows the field (reported by recce): it plans to breach rather than bypass.
    sim.submit_immediate(
        BLUE,
        Command::SetObstacleReaction { platoon: P1, reaction: ai::picture::ObstacleReaction::Breach },
    );
    run(&mut sim, 1.0);
    sim.submit(BLUE, pmove([700.0, 1400.0]));
    let ev = run(&mut sim, 900.0);
    let r = reports(&ev);
    assert!(r.iter().any(|r| matches!(r, sim::PlatoonReport::Breaching { .. })), "{r:?}");
    assert!(r.iter().any(|r| matches!(r, sim::PlatoonReport::LaneOpen { .. })), "{r:?}");
    let lanes = &sim.perceived(BLUE).obstacles[0].lanes;
    assert!(lanes.len() == 1 && !lanes[0].open && (lanes[0].width_m - 4.5).abs() < 1e-9, "{lanes:?}");
    let through = ys(&sim, 4).iter().filter(|y| **y > 900.0).count();
    assert!(through >= 3, "through the lane: {:?} {:?}", ys(&sim, 4), sim.truth().condition);
}

/// TODO D9 (FM 20-32 (1998) ch. 10): a line charge (M58 MICLIC class) is fired from its stand-off
/// short of the field and clears its 100 m lane at once, sooner than a plough ploughs it; the
/// lane is not proofed, so it keeps most of the full-width mines the blast missed.
#[test]
fn a_line_charge_clears_a_lane_at_once_and_leaves_it_unproofed() {
    let field = |sc: &mut ScenarioDef, kit: &str| {
        sc.sides[1].obstacles.push(ObstacleDef {
            mines: vec![("at_pressure".into(), 0.6), ("at_full_width".into(), 0.3)],
            ..obstacle("minefield", &[[0.0, 800.0], [1600.0, 800.0]])
        });
        sc.sides[0].units[0].kit = Some(kit.into());
    };
    let lane_open_at = |kit: &str| {
        let mut sim = setup(4, |sc| field(sc, kit));
        sim.submit_immediate(
            BLUE,
            Command::SetObstacleReaction { platoon: P1, reaction: ai::picture::ObstacleReaction::Breach },
        );
        run(&mut sim, 1.0);
        sim.submit(BLUE, pmove([700.0, 1400.0]));
        let mut at = None;
        for t in 0..900 {
            if reports(&run(&mut sim, 1.0)).iter().any(|r| matches!(r, sim::PlatoonReport::LaneOpen { .. })) {
                at = Some(t);
                break;
            }
        }
        let residual = sim.truth_obstacles().list[0].lanes.first().map(|l| l.residual);
        (at, residual, sim)
    };
    let (miclic, residual, mut sim) = lane_open_at("miclic_b");
    let (plough, plough_residual, _) = lane_open_at("plough_b");
    let (miclic, plough) = (miclic.expect("the line charge opens a lane"), plough.expect("the plough opens a lane"));
    assert!(miclic < plough, "line charge {miclic} s, plough {plough} s");
    assert!(residual.unwrap() > 5.0 * plough_residual.unwrap(), "{residual:?} {plough_residual:?}");
    // The one charge is spent; the platoon goes on through the lane, and the unproofed lane
    // costs it vehicles (FM 20-32 ch. 10: a line-charge lane is proofed by a roller or plough).
    run(&mut sim, 600.0);
    let through = ys(&sim, 4).iter().filter(|y| **y > 900.0).count();
    let struck = sim.truth().condition[..4].iter().filter(|c| **c != sim::view::Condition::Operational).count();
    assert!(through >= 1 && struck >= 1, "through the lane: {:?} {:?}", ys(&sim, 4), sim.truth().condition);
}

/// TODO D13a (FM 20-32 (1998) ch. 10): the Red UR-77 fires its rocket-towed charge and clears a
/// lane like the MICLIC; a MICLIC lane with a plough tank in the platoon is proofed by it before
/// the lane is reported open, so it keeps only what the plough missed. The line charge goes
/// first whichever tank comes first in the platoon (TODO D13d).
#[test]
fn the_ur77_clears_a_lane_and_a_plough_proofs_a_line_charge_lane() {
    let field = |sc: &mut ScenarioDef| {
        sc.sides[1].obstacles.push(ObstacleDef {
            mines: vec![("at_pressure".into(), 0.6), ("at_full_width".into(), 0.3)],
            ..obstacle("minefield", &[[0.0, 800.0], [1600.0, 800.0]])
        });
    };
    let lane_open = |edit: &dyn Fn(&mut ScenarioDef)| {
        let mut sim = setup(4, |sc| {
            field(sc);
            edit(sc);
        });
        sim.submit_immediate(
            BLUE,
            Command::SetObstacleReaction { platoon: P1, reaction: ai::picture::ObstacleReaction::Breach },
        );
        run(&mut sim, 1.0);
        sim.submit(BLUE, pmove([700.0, 1400.0]));
        let mut at = None;
        for t in 0..1200 {
            if reports(&run(&mut sim, 1.0)).iter().any(|r| matches!(r, sim::PlatoonReport::LaneOpen { .. })) {
                at = Some(t);
                break;
            }
        }
        let fired = sim.truth_obstacles().kits.values().filter(|k| k.fired > 0).count();
        (at, sim.truth_obstacles().list[0].lanes.first().map(|l| l.residual), fired)
    };
    let (ur77, ur77_res, _) = lane_open(&|sc| {
        sc.sides[0].units[0].vehicle = "ur77".into();
        sc.sides[0].units[0].kit = Some("ur77_r".into());
    });
    assert!(ur77.is_some(), "the UR-77 opens a lane");
    let (miclic, miclic_res, _) = lane_open(&|sc| sc.sides[0].units[0].kit = Some("miclic_b".into()));
    let (proofed, proofed_res, _) = lane_open(&|sc| {
        sc.sides[0].units[0].kit = Some("miclic_b".into());
        sc.sides[0].units[1].kit = Some("plough_b".into());
    });
    let (_, plough_res, _) = lane_open(&|sc| sc.sides[0].units[0].kit = Some("plough_b".into()));
    let (miclic, proofed) = (miclic.expect("MICLIC lane"), proofed.expect("proofed lane"));
    assert!((ur77_res.unwrap() - miclic_res.unwrap()).abs() < 1e-9, "the same blast: {ur77_res:?} {miclic_res:?}");
    assert!(proofed > miclic, "proofing takes time: {proofed} s against {miclic} s");
    assert!(
        (proofed_res.unwrap() - plough_res.unwrap()).abs() < 1e-9 && proofed_res.unwrap() < miclic_res.unwrap(),
        "proofed lane keeps only what the plough misses: {proofed_res:?} {plough_res:?} {miclic_res:?}"
    );
    // TODO D13d: with the plough tank first in the platoon, the line charge still goes first.
    let (swapped, swapped_res, fired) = lane_open(&|sc| {
        sc.sides[0].units[0].kit = Some("plough_b".into());
        sc.sides[0].units[1].kit = Some("miclic_b".into());
    });
    assert!(swapped.is_some() && fired == 1, "the line charge was fired: {fired}");
    assert!((swapped_res.unwrap() - plough_res.unwrap()).abs() < 1e-9, "and the plough proofed it");
}

/// TODO D13a (FM 100-2-1 (1984) ch. 11: Soviet remote mining by artillery): the Red 152 mm
/// battery lays a field of PTM-3 class mines with its mining rounds, six guns to a volley.
#[test]
fn a_red_battery_lays_scatterable_mines() {
    let mut sim = setup(1, |sc| {
        sc.sides[1].fire_support = vec![sim_data::BatteryAssign {
            callsign: "ARTY 2".into(),
            battery: "sph152_btry".into(),
            position: [800.0, 2380.0 + 8000.0],
            he_rounds: None,
            smoke_rounds: None,
            resupplies: None,
        }];
    });
    let red = SideId(1);
    assert_eq!(sim.perceived(red).fire_support[0].mine_rounds, 24);
    sim.submit_immediate(
        red,
        Command::CallForFire { battery: 0, at: [700.0, 1300.0], kind: sim::FireKind::Mines, volleys: 2 },
    );
    run(&mut sim, 300.0);
    assert_eq!(sim.perceived(red).fire_support[0].mine_rounds, 12, "2 volleys of 6 guns");
    let laid: Vec<_> = sim.truth_obstacles().list.iter().filter(|o| o.side == red).collect();
    assert_eq!(laid.len(), 1);
    let model = &sim.data().obstacles;
    assert!(laid[0].mines.iter().all(|(m, _)| model.mines[*m].id == "at_scatterable_r"), "{:?}", laid[0].mines);
}

#[test]
fn ordered_to_breach_without_an_asset_the_platoon_holds_and_engineers_open_the_way() {
    // Red abatis across the road: closed to tanks, cut by engineers by hand (about 15 min). The
    // tank platoon (BREACH, but no plough) holds short; the engineers' lane lets it go on.
    let mut sim = setup(4, |sc| {
        sc.sides[1].obstacles.push(obstacle("abatis", &[[0.0, 800.0], [1600.0, 800.0]]));
        for i in 0..3 {
            sc.sides[0].units.push(squad(
                &format!("E-{}", i + 1),
                "engineer_squad_b",
                [600.0 + 60.0 * i as f64, 650.0],
                Some("E"),
                None,
            ));
        }
    });
    let eng = PlatoonId(2);
    for p in [P1, eng] {
        sim.submit_immediate(
            BLUE,
            Command::SetObstacleReaction { platoon: p, reaction: ai::picture::ObstacleReaction::Breach },
        );
    }
    run(&mut sim, 1.0);
    sim.submit(BLUE, pmove([700.0, 1400.0]));
    sim.submit(
        BLUE,
        Command::PlatoonMove {
            platoon: eng,
            destination: [650.0, 1000.0],
            via: vec![],
            formation: None,
            technique: Technique::Traveling,
            speed_limit_mps: None,
        },
    );
    let ev = run(&mut sim, 1800.0);
    let r = reports(&ev);
    assert!(r.contains(&sim::PlatoonReport::NoBreachAsset), "{r:?}");
    assert!(r.iter().any(|r| matches!(r, sim::PlatoonReport::LaneOpen { .. })), "{r:?}");
    let y = ys(&sim, 4);
    assert!(y.iter().all(|y| *y > 1000.0), "the tanks went on through the engineers' lane: {y:?}");
}

#[test]
fn halt_on_obstacle_waits_for_orders() {
    let mut sim = setup(4, |sc| sc.sides[1].obstacles.push(obstacle("teeth", &[[0.0, 800.0], [1600.0, 800.0]])));
    sim.submit_immediate(
        BLUE,
        Command::SetObstacleReaction { platoon: P1, reaction: ai::picture::ObstacleReaction::Halt },
    );
    run(&mut sim, 1.0);
    sim.submit(BLUE, pmove([700.0, 1400.0]));
    let ev = run(&mut sim, 400.0);
    let r = reports(&ev);
    assert!(
        r.iter()
            .any(|r| matches!(r, sim::PlatoonReport::Obstacle { reaction: ai::picture::ObstacleReaction::Halt, .. })),
        "{r:?}"
    );
    assert!(!r.contains(&sim::PlatoonReport::NoBypass), "it did not look for a bypass: {r:?}");
    assert!(ys(&sim, 4).iter().all(|y| *y < 790.0), "holds short");
    assert_eq!(sim.perceived(BLUE).platoons[0].obstacle_reaction, ai::picture::ObstacleReaction::Halt);
}

#[test]
fn a_platoon_does_not_drive_through_its_own_minefield() {
    let mut sim = setup(4, |sc| sc.sides[0].obstacles.push(minefield(&[[0.0, 800.0], [1600.0, 800.0]], 0.8)));
    sim.submit(BLUE, pmove([700.0, 1400.0]));
    let ev = run(&mut sim, 400.0);
    let r = reports(&ev);
    assert!(ys(&sim, 4).iter().all(|y| *y < 760.0), "{:?} {r:?}", ys(&sim, 4));
}

#[test]
fn a_platoon_halted_at_a_minefield_breaches_when_told_to() {
    // Default BYPASS: no way round, so it holds; ON OBSTACLE BREACH then sends the plough in.
    let mut sim = setup(4, |sc| {
        sc.sides[1].obstacles.push(minefield(&[[0.0, 800.0], [1600.0, 800.0]], 0.8));
        sc.sides[0].units[0].kit = Some("plough_b".into());
        sc.sides[0].obstacles.push(obstacle("wire", &[[0.0, 2300.0], [10.0, 2300.0]])); // Blue knows something
    });
    // Recce has reported the field.
    sim.submit(BLUE, pmove([700.0, 1400.0]));
    let mut ev = run(&mut sim, 240.0);
    sim.submit(BLUE, Command::SetObstacleReaction { platoon: P1, reaction: ai::picture::ObstacleReaction::Breach });
    ev.extend(run(&mut sim, 600.0));
    let r = reports(&ev);
    assert!(r.iter().any(|r| matches!(r, sim::PlatoonReport::LaneOpen { .. })), "{r:?}");
    assert!(ys(&sim, 4).iter().filter(|y| **y > 900.0).count() >= 3, "{:?}", ys(&sim, 4));
}

/// 1.6 × 2.4 km: a river west to east at y 1200, roads north to south at x 500 and x 1300 (two
/// bridges). Blue's platoon at the south end of the west road.
fn river_setup(edit: impl FnOnce(&mut ScenarioDef)) -> Sim {
    use terrain::features::{River, RiverProps, Road, RoadClass, RoadProps};
    let ds = data();
    let m = map_with(&ds, 400, 600, "grassland", |p| {
        p.features.rivers.push(River {
            id: 1,
            points: vec![[0.0, 1200.0], [1600.0, 1200.0]],
            props: RiverProps { width_m: vec![30.0, 30.0], depth_m: vec![3.0, 3.0] },
        });
        for (id, x) in [(2, 500.0), (3, 1300.0)] {
            p.features.roads.push(Road {
                id,
                points: vec![[x, 0.0], [x, 2400.0]],
                props: RoadProps { class: RoadClass::Main, width_m: 6.0 },
            });
        }
    });
    assert_eq!(m.bridges.len(), 2);
    let blue: Vec<_> = (0..4)
        .map(|i| unit(&format!("1-{}", i + 1), "m1a1", [480.0 + i as f64 * 15.0, 300.0], 0.0, Some("1")))
        .collect();
    // A T-72A: its sabot does not penetrate the M1A1's front, so the drills under test play out
    // (since NAT19 the T-72B's 3BM42 can, at about 1 km).
    let red = vec![unit("211", "t72a", [1500.0, 2300.0], 180.0, Some("21"))];
    let mut sc = scenario(10 * 3600, blue, red);
    edit(&mut sc);
    let mut sim = Sim::new(&sc, ds, m).unwrap();
    sim.set_ai_enabled(BLUE, false);
    sim.set_ai_enabled(RED, false);
    sim
}

#[test]
fn a_blown_bridge_closes_the_crossing_and_the_platoon_takes_the_other() {
    // Red blows the west bridge at once (FM 90-7 reserved demolition); Blue sees the dropped span
    // and goes round by the east bridge.
    let mut sim = river_setup(|sc| {
        sc.sides[1].demolitions.push(sim_data::DemolitionDef {
            at: [500.0, 1200.0],
            at_s: Some(1.0),
            code_word: None,
            enemy_within_m: None,
        });
    });
    sim.submit(BLUE, pmove([500.0, 2000.0]));
    let mut crossed_x = None;
    let mut ev = Vec::new();
    for _ in 0..900 {
        let before = sim.truth().transform[0].pos;
        ev.extend(run(&mut sim, 1.0));
        let after = sim.truth().transform[0].pos;
        if before[1] < 1200.0 && after[1] >= 1200.0 {
            crossed_x = Some(after[0]);
        }
    }
    assert!(ev.iter().any(|e| matches!(e, Event::BridgeBlown { side: RED, .. })));
    assert!(ev.iter().any(|e| matches!(e, Event::ObstacleSeen { side: BLUE, .. })), "the span is seen");
    let x = crossed_x.expect("the leader crossed the river");
    assert!((x - 1300.0).abs() < 40.0, "by the east bridge: {x:.0}");
}

#[test]
fn an_enemy_close_to_a_prepared_bridge_sets_it_off() {
    // Blown when Red sees an enemy within 400 m of the bridge (its observer looks down the road).
    let mut sim = river_setup(|sc| {
        sc.sides[1].demolitions.push(sim_data::DemolitionDef {
            at: [500.0, 1200.0],
            at_s: None,
            code_word: None,
            enemy_within_m: Some(400.0),
        });
        // A T-72A (see `setup`): the T-72B now stops the M1A1s before they reach the bridge.
        sc.sides[1].units.push(unit("231", "t72a", [560.0, 1700.0], 180.0, Some("23")));
    });
    sim.submit_immediate(
        BLUE,
        Command::SetContactReaction { platoon: P1, reaction: ai::picture::ContactReaction::Continue },
    );
    // Blue holds its fire, so Red's observer lives to report it.
    sim.submit_immediate(
        BLUE,
        Command::WeaponsControl { to: sim::Addressee::Platoon(P1), status: ai::picture::WeaponsStatus::Hold },
    );
    run(&mut sim, 1.0);
    sim.submit(BLUE, pmove([500.0, 2000.0]));
    let ev = run(&mut sim, 600.0);
    assert!(ev.iter().any(|e| matches!(e, Event::BridgeBlown { side: RED, .. })), "blown");
    assert_eq!(sim.perceived(RED).obstacles.iter().filter(|o| o.kind == "blown_bridge").count(), 1);
}

/// TODO D9 (FM 20-32 (1998) ch. 7): a 155 mm battery fires scatterable mines (RAAMS) across a
/// tank's path; the field is on the firing side's map at once, the tank's side learns of it only
/// when it sees the surface-laid mines close up, and then goes round it.
#[test]
fn artillery_lays_a_scatterable_minefield_across_the_tanks_path() {
    let mut sim = setup(1, |sc| {
        sc.sides[1].fire_support = vec![sim_data::BatteryAssign {
            callsign: "ARTY 2".into(),
            battery: "sph155_btry".into(),
            position: [800.0, 2380.0 + 8000.0],
            he_rounds: None,
            smoke_rounds: None,
            resupplies: None,
        }];
    });
    let red = SideId(1);
    assert_eq!(sim.perceived(red).fire_support[0].mine_rounds, 24);
    sim.submit_immediate(
        red,
        Command::CallForFire { battery: 0, at: [700.0, 1300.0], kind: sim::FireKind::Mines, volleys: 4 },
    );
    run(&mut sim, 300.0);
    let laid: Vec<_> =
        sim.perceived(red).obstacles.iter().filter(|o| o.own && o.kind == "scatterable").cloned().collect();
    assert_eq!(laid.len(), 1, "{:?}", sim.perceived(red).obstacles);
    assert_eq!(sim.perceived(red).fire_support[0].mine_rounds, 8, "4 volleys of 4 guns");
    assert!(sim.perceived(BLUE).obstacles.is_empty(), "Blue has not seen it yet");
    sim.submit(BLUE, pmove([700.0, 2000.0]));
    let ev = run(&mut sim, 600.0);
    let met = sim.perceived(BLUE).obstacles.iter().any(|o| o.kind == "scatterable");
    let r = reports(&ev);
    assert!(met && r.iter().any(|x| matches!(x, sim::PlatoonReport::Obstacle { .. })), "{r:?}");
    // A 400 m field is not worth a breach: the tank went round it, unharmed.
    assert_eq!(sim.truth().condition[0], sim::view::Condition::Operational);
    assert!(sim.truth().transform[0].pos[1] > 1900.0, "{:?}", sim.truth().transform[0].pos);
}

/// TODO D9 (FM 90-7 (1994) ch. 2): an engineer platoon builds wire and then a hasty minefield
/// across a road during the battle; each exists only when finished, and the minefield carries
/// the side's pressure mine.
#[test]
fn engineers_build_wire_and_a_hasty_minefield_in_battle() {
    let mut sim = setup(1, |sc| {
        for i in 0..3 {
            sc.sides[0].units.push(squad(
                &format!("E-{}", i + 1),
                "engineer_squad_b",
                [600.0 + 60.0 * i as f64, 650.0],
                Some("E"),
                None,
            ));
        }
    });
    let eng = sim.perceived(BLUE).platoons.iter().find(|p| p.callsign == "E").unwrap().id;
    let build = |sim: &mut Sim, kind: &str, y: f64| {
        sim.submit_immediate(
            BLUE,
            Command::BuildObstacle { platoon: eng, kind: kind.into(), from: [500.0, y], to: [800.0, y] },
        );
    };
    build(&mut sim, "wire", 900.0);
    let mut built = Vec::new();
    for t in 0..5000 {
        for e in run(&mut sim, 1.0) {
            if let Event::PlatoonReport { report: sim::PlatoonReport::ObstacleBuilt { kind, .. }, .. } = e {
                built.push((kind, t));
            }
        }
        if !built.is_empty() {
            break;
        }
    }
    let own =
        |sim: &Sim| sim.perceived(BLUE).obstacles.iter().filter(|o| o.own).map(|o| o.kind.clone()).collect::<Vec<_>>();
    assert_eq!(built.len(), 1, "wire finished");
    // 300 m at 1200 s per 100 m, plus the walk out.
    assert!((3600..4200).contains(&built[0].1), "{built:?}");
    assert_eq!(own(&sim), vec!["wire".to_owned()]);
    assert!(sim.perceived(SideId(1)).obstacles.is_empty(), "Red has not seen it");

    build(&mut sim, "minefield", 1200.0);
    run(&mut sim, 600.0);
    assert_eq!(own(&sim).len(), 1, "not there until it is finished");
    run(&mut sim, 4500.0);
    assert_eq!(own(&sim), vec!["wire".to_owned(), "minefield".to_owned()]);
    let field = sim.truth_obstacles().list.last().unwrap();
    assert_eq!(field.mines.len(), 1);
    let ds = data();
    assert_eq!(ds.obstacles.mines[field.mines[0].0].fuze, sim_data::Fuze::Pressure);
}

/// TODO D8 (FM 3-34.2 (2000) ch. 2): a Bradley platoon carrying two engineer squads meets an
/// abatis across its route; carrying engineers it is a breach force (ON OBSTACLE: BREACH by
/// default), so with no plough the engineers dismount, cut a
/// lane through the felled trees by hand, and the carriers go on through it.
#[test]
fn engineers_riding_in_the_carriers_get_out_and_cut_a_lane_through_the_abatis() {
    let ds = data();
    let m = map(&ds, 400, 600, "cropland", |_, _| 0.0);
    let mut blue: Vec<_> = (0..2)
        .map(|i| unit(&format!("1-{}", i + 1), "m2_bradley", [700.0 + i as f64 * 40.0, 300.0], 0.0, Some("1")))
        .collect();
    for i in 0..2 {
        blue.push(squad(
            &format!("E-{}", i + 1),
            "engineer_squad_b",
            [700.0 + i as f64 * 40.0, 300.0],
            Some("1-D"),
            Some(&format!("1-{}", i + 1)),
        ));
    }
    // A T-72A: its sabot does not penetrate the M1A1's front, so the drills under test play out
    // (since NAT19 the T-72B's 3BM42 can, at about 1 km).
    let red = vec![unit("211", "t72a", [1500.0, 2300.0], 180.0, Some("21"))];
    let mut sc = scenario(10 * 3600, blue, red);
    sc.sides[1].obstacles.push(ObstacleDef { reported: true, ..obstacle("abatis", &[[0.0, 800.0], [1600.0, 800.0]]) });
    let mut sim = Sim::new(&sc, ds, m).unwrap();
    sim.set_ai_enabled(BLUE, false);
    sim.set_ai_enabled(RED, false);
    let carriers = sim.perceived(BLUE).platoons.iter().find(|p| p.callsign == "1").unwrap();
    assert_eq!(
        carriers.obstacle_reaction,
        ai::picture::ObstacleReaction::Breach,
        "carrying engineers: the breach force"
    );
    let carriers = carriers.id;
    run(&mut sim, 1.0);
    sim.submit(
        BLUE,
        Command::PlatoonMove {
            platoon: carriers,
            destination: [700.0, 1400.0],
            via: vec![],
            formation: Some(Formation::Column),
            technique: Technique::Traveling,
            speed_limit_mps: None,
        },
    );
    let ev = run(&mut sim, 2400.0);
    let r: Vec<_> = ev
        .iter()
        .filter_map(|e| match e {
            Event::PlatoonReport { side: BLUE, report, .. } => Some(report.clone()),
            _ => None,
        })
        .collect();
    assert!(r.iter().any(|x| matches!(x, sim::PlatoonReport::Dismounted)), "{r:?}");
    assert!(r.iter().any(|x| matches!(x, sim::PlatoonReport::LaneOpen { .. })), "{r:?}");
    assert!(!r.iter().any(|x| matches!(x, sim::PlatoonReport::NoBreachAsset)), "{r:?}");
    let ys: Vec<f64> = (0..2).map(|k| sim.truth().transform[k].pos[1]).collect();
    assert!(ys.iter().all(|y| *y > 1200.0), "the carriers are through: {ys:?} {r:?}");
}

/// TODO D9 (FM 5-34; ATP 3-90.4 gap crossing): a tank platoon with an M60 AVLB meets an
/// anti-tank ditch too wide for its tanks; the AVLB lays its bridge in about three minutes and the
/// tanks cross on it. A platoon with an M728 CEV meets an abatis: the blade pushes a lane through.
#[test]
fn a_bridge_layer_spans_the_ditch_and_a_cev_blade_clears_the_abatis() {
    let crossed = |obstacle_kind: &str, vehicle: &str, kit: &str| {
        let mut sim = setup(3, |sc| {
            sc.sides[1]
                .obstacles
                .push(ObstacleDef { reported: true, ..obstacle(obstacle_kind, &[[0.0, 800.0], [1600.0, 800.0]]) });
            let mut v = unit("1-4", vehicle, [820.0, 250.0], 0.0, Some("1"));
            v.kit = Some(kit.into());
            sc.sides[0].units.push(v);
        });
        assert_eq!(sim.perceived(BLUE).platoons[0].obstacle_reaction, ai::picture::ObstacleReaction::Breach);
        run(&mut sim, 1.0);
        sim.submit(BLUE, pmove([700.0, 1400.0]));
        let ev = run(&mut sim, 1500.0);
        let r = reports(&ev);
        assert!(r.iter().any(|x| matches!(x, sim::PlatoonReport::LaneOpen { .. })), "{obstacle_kind}: {r:?}");
        ys(&sim, 3).iter().filter(|y| **y > 900.0).count()
    };
    assert_eq!(crossed("ditch", "m60_avlb", "avlb_b"), 3, "the tanks crossed on the bridge");
    assert_eq!(crossed("abatis", "m728", "cev_blade_b"), 3, "the tanks went through the cleared lane");
}

/// TODO D13b (FM 5-34 risk crossings): a laid bridge carries its class. M1A1s (MLC 63 by
/// weight) are over the M60 AVLB's class 60 but within its caution class 70: they cross, slowly
/// (no faster than the caution speed while on the bridge). M1A2 SEPs (MLC 70) are over the
/// MTU-72's caution class (64): the bridge is laid but they stay on the near side; over the
/// AVLB's bridge they cross.
#[test]
fn a_laid_bridge_takes_vehicles_by_load_class() {
    let run_case = |tank: &str, layer: &str, kit: &str| {
        let mut sim = setup(3, |sc| {
            sc.date = (2005, 6, 1);
            for u in sc.sides[0].units.iter_mut() {
                u.vehicle = tank.into();
            }
            sc.sides[1]
                .obstacles
                .push(ObstacleDef { reported: true, ..obstacle("ditch", &[[0.0, 800.0], [1600.0, 800.0]]) });
            let mut v = unit("1-4", layer, [820.0, 250.0], 0.0, Some("1"));
            v.kit = Some(kit.into());
            sc.sides[0].units.push(v);
        });
        run(&mut sim, 1.0);
        sim.submit(BLUE, pmove([700.0, 1400.0]));
        // Fastest speed of a tank in the ditch band (on the bridge), sampled every second.
        let mut on_bridge = 0.0f64;
        let mut ev = Vec::new();
        for _ in 0..1500 {
            ev.extend(run(&mut sim, 1.0));
            for k in 0..3 {
                let t = &sim.truth().transform[k];
                if (t.pos[1] - 800.0).abs() < 1.5 {
                    on_bridge = on_bridge.max(sim.truth().mobility[k].as_ref().map_or(0.0, |m| m.speed));
                }
            }
        }
        let r = reports(&ev);
        assert!(r.iter().any(|x| matches!(x, sim::PlatoonReport::LaneOpen { .. })), "{tank}: {r:?}");
        (ys(&sim, 3).iter().filter(|y| **y > 900.0).count(), on_bridge)
    };
    let (n, v) = run_case("m1a1", "m60_avlb", "avlb_b");
    assert_eq!(n, 3, "the M1A1s crossed the class 60 bridge as a caution crossing");
    assert!(v > 0.0 && v <= 2.2 + 0.3, "no faster than the caution speed on the bridge: {v}");
    let (n, _) = run_case("m1a2_sep", "mtu72", "mtu72_r");
    assert_eq!(n, 0, "the M1A2 SEPs are too heavy for the MTU-72's bridge");
    let (n, _) = run_case("m1a2_sep", "m60_avlb", "avlb_b");
    assert_eq!(n, 3, "control: the same M1A2 SEPs cross the AVLB's bridge (caution class 70)");
}

/// TODO D13 (FM 5-34, FM 90-13 (1998) ch. 4): once the platoon is across, the AVLB takes its
/// bridge back up from the nearer bank (here the far one), the ditch is closed again, and the
/// bridge can be laid a second time to go back.
#[test]
fn the_bridge_layer_retrieves_its_bridge_and_lays_it_again() {
    let mut sim = setup(3, |sc| {
        sc.date = (2005, 6, 1);
        sc.sides[1]
            .obstacles
            .push(ObstacleDef { reported: true, ..obstacle("ditch", &[[0.0, 800.0], [1600.0, 800.0]]) });
        let mut v = unit("1-4", "m60_avlb", [820.0, 250.0], 0.0, Some("1"));
        v.kit = Some("avlb_b".into());
        sc.sides[0].units.push(v);
    });
    run(&mut sim, 1.0);
    sim.submit(BLUE, pmove([700.0, 1400.0]));
    let mut ev = Vec::new();
    for _ in 0..1500 {
        ev.extend(run(&mut sim, 1.0));
    }
    assert!(reports(&ev).iter().any(|x| matches!(x, sim::PlatoonReport::LaneOpen { .. })), "{:?}", reports(&ev));
    assert_eq!(ys(&sim, 4).iter().filter(|y| **y > 900.0).count(), 4, "all across: {:?}", ys(&sim, 4));
    let lanes = |sim: &Sim| sim.perceived(BLUE).obstacles[0].lanes.iter().filter(|l| !l.open).count();
    assert_eq!(lanes(&sim), 1);
    sim.submit(BLUE, Command::RetrieveBridge { platoon: P1 });
    let mut t_done = None;
    for t in 0..1500 {
        let ev = run(&mut sim, 1.0);
        if reports(&ev).iter().any(|x| matches!(x, sim::PlatoonReport::BridgeRetrieved { .. })) {
            t_done = Some(t);
            break;
        }
    }
    let t = t_done.expect("the bridge was retrieved");
    // retrieve_s 600 s plus the drive back to the far end of the bridge.
    assert!((600..900).contains(&t), "{t}");
    assert_eq!(lanes(&sim), 0, "the ditch is closed again");
    // Back across: the bridge is laid again.
    sim.submit(BLUE, pmove([700.0, 300.0]));
    let mut ev = Vec::new();
    for _ in 0..1500 {
        ev.extend(run(&mut sim, 1.0));
    }
    assert!(reports(&ev).iter().any(|x| matches!(x, sim::PlatoonReport::LaneOpen { .. })), "{:?}", reports(&ev));
    assert_eq!(ys(&sim, 4).iter().filter(|y| **y < 700.0).count(), 4, "all back: {:?}", ys(&sim, 4));
}

/// TODO D12 (FM 90-7 (1994) ch. 2, ATP 3-90.8 (2014) ch. 1): a defending task with engineers
/// riding in its Bradleys has them dismount and lay a hasty minefield across the facing, in front
/// of the battle position and within its direct fire, while the enemy is still far away.
#[test]
fn the_commander_has_its_engineers_lay_a_minefield_in_front_of_the_defence() {
    let ds = data();
    let m = map(&ds, 400, 800, "grassland", |_, _| 0.0);
    let mut blue: Vec<_> = (0..2)
        .map(|i| unit(&format!("1-{}", i + 1), "m1a1", [700.0 + i as f64 * 60.0, 600.0], 0.0, Some("1")))
        .collect();
    for i in 0..2 {
        blue.push(unit(&format!("3-{}", i + 1), "m2_bradley", [700.0 + i as f64 * 60.0, 450.0], 0.0, Some("3")));
        blue.push(squad(
            &format!("E-{}", i + 1),
            "engineer_squad_b",
            [700.0 + i as f64 * 60.0, 450.0],
            Some("3-D"),
            Some(&format!("3-{}", i + 1)),
        ));
    }
    let red = vec![unit("211", "t72b", [800.0, 3100.0], 180.0, Some("21"))];
    let mut sc = scenario(10 * 3600, blue, red);
    sc.sides[0].ai = Some(sim_data::AiPlan {
        tasks: vec![sim_data::AiTask {
            platoons: vec!["1".into(), "3".into()],
            mission: sim_data::Mission::Defend {
                centre: [800.0, 700.0],
                radius_m: 200.0,
                facing_deg: 0.0,
                alternates: vec![],
                counterattack: None,
            },
            start_s: 0.0,
            release_on_contact: false,
            latest_s: None,
        }],
    });
    let mut sim = Sim::new(&sc, ds, m).unwrap();
    sim.set_ai_enabled(RED, false);
    let mut built = None;
    for t in 0..3600 {
        for e in run(&mut sim, 1.0) {
            if let Event::PlatoonReport { report: sim::PlatoonReport::ObstacleBuilt { kind, .. }, .. } = e {
                built = Some((kind, t));
            }
        }
        if built.is_some() {
            break;
        }
    }
    let (kind, t) = built.expect("an obstacle was built");
    assert_eq!(kind, "MINEFIELD");
    // 100 m at 1500 s per 100 m, plus dismounting and the walk out (about 700 m on foot).
    assert!((1500..3000).contains(&t), "{t}");
    let field = sim.perceived(BLUE).obstacles.iter().find(|o| o.own).cloned().expect("on the map");
    let mid = [(field.points[0][0] + field.points[1][0]) / 2.0, (field.points[0][1] + field.points[1][1]) / 2.0];
    // In front of the position, across the facing.
    assert!((mid[1] - 700.0 - 500.0).abs() < 200.0 && (mid[0] - 800.0).abs() < 100.0, "{:?}", field.points);
    assert!((field.points[0][1] - field.points[1][1]).abs() < 5.0, "across the facing: {:?}", field.points);
}

/// TODO D13d (FM 20-32 (1998) ch. 7, FM 90-7 (1994) ch. 2: scatterable mines as a situational
/// obstacle): a defending commander with a RAAMS battery, once an enemy tank is seen coming on
/// 2.4 km out, has the battery fire a minefield across his approach 1.2 km in front of the
/// position, and only once.
#[test]
fn the_defending_commander_fires_scatterable_mines_across_the_approach() {
    let ds = data();
    let m = map(&ds, 400, 800, "grassland", |_, _| 0.0);
    let blue: Vec<_> = (0..2)
        .map(|i| unit(&format!("1-{}", i + 1), "m1a1", [760.0 + i as f64 * 60.0, 700.0], 0.0, Some("1")))
        .collect();
    let red = vec![unit("211", "t72b", [800.0, 3100.0], 180.0, Some("21"))];
    let mut sc = scenario(10 * 3600, blue, red);
    sc.sides[0].fire_support = vec![sim_data::BatteryAssign {
        callsign: "ARTY 1".into(),
        battery: "sph155_btry".into(),
        position: [800.0, -7000.0],
        he_rounds: None,
        smoke_rounds: None,
        resupplies: None,
    }];
    sc.sides[0].ai = Some(sim_data::AiPlan {
        tasks: vec![sim_data::AiTask {
            platoons: vec!["1".into()],
            mission: sim_data::Mission::Defend {
                centre: [800.0, 700.0],
                radius_m: 200.0,
                facing_deg: 0.0,
                alternates: vec![],
                counterattack: None,
            },
            start_s: 0.0,
            release_on_contact: false,
            latest_s: None,
        }],
    });
    let mut sim = Sim::new(&sc, ds, m).unwrap();
    sim.set_ai_enabled(RED, false);
    let tank = sim.truth().id[2];
    sim.submit(
        RED,
        Command::Move { unit: tank, destination: [800.0, 1500.0], via: vec![], speed_limit_mps: Some(3.0) },
    );
    let p1 = sim.perceived(BLUE).platoons.iter().find(|p| p.callsign == "1").unwrap().id;
    sim.submit_immediate(
        BLUE,
        Command::WeaponsControl { to: sim::Addressee::Platoon(p1), status: sim::view::WeaponsStatus::Hold },
    );
    run(&mut sim, 900.0);
    let fields: Vec<_> =
        sim.perceived(BLUE).obstacles.iter().filter(|o| o.own && o.kind == "scatterable").cloned().collect();
    assert_eq!(fields.len(), 1, "one field: {:?}", sim.perceived(BLUE).obstacles);
    let p = &fields[0].points;
    let mid = [(p[0][0] + p[1][0]) / 2.0, (p[0][1] + p[1][1]) / 2.0];
    assert!((mid[1] - 1900.0).abs() < 250.0 && (mid[0] - 800.0).abs() < 250.0, "in front of the position: {p:?}");
    assert!(sim.perceived(BLUE).fire_support[0].mine_rounds < 24);
}
