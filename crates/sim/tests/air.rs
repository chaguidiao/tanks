//! Air support and air defence on synthetic maps (docs/plans/AIR-SUPPORT.md §11).

mod common;

use common::*;
use sim::view::{AirMark, AirRequest, AirStatus};
use sim::{AirDeny, AirReport, Command, Event, Sim};
use sim_data::AirAssign;

const BLUE: sim::SideId = sim::SideId(0);
const RED: sim::SideId = sim::SideId(1);

/// A ridge running east-west at y = 2000 m, 15 m high: helicopters south of it hide from tanks
/// to the north.
fn ridge(x: f64, y: f64) -> f64 {
    let _ = x;
    15.0 * (-((y - 2000.0) / 60.0).powi(2)).exp()
}

fn assign(cs: &str, aircraft: &str, base: [f64; 2]) -> AirAssign {
    AirAssign {
        callsign: cs.into(),
        aircraft: aircraft.into(),
        count: 2,
        sorties: 2,
        from_s: 0.0,
        until_s: None,
        response_s: Some(30.0),
        base,
        load: None,
    }
}

fn helo_sim(year: i32, red: Vec<sim_data::UnitDef>) -> Sim {
    helo_sim_with("ah64a", year, red)
}

fn helo_sim_with(aircraft: &str, year: i32, red: Vec<sim_data::UnitDef>) -> Sim {
    let ds = data();
    let map = map(&ds, 1000, 1000, "grassland", ridge);
    let mut sc = scenario(12 * 3600, vec![unit("B1", "m1", [400.0, 400.0], 0.0, Some("1"))], red);
    sc.date = (year, 6, 1);
    sc.sides[0].air_support = vec![assign("SABRE", aircraft, [2000.0, -2000.0])];
    let mut sim = Sim::new(&sc, ds, map).unwrap();
    // The tank on our side holds fire: the helicopters do the killing.
    let id = sim.truth().id[0];
    sim.submit_immediate(
        BLUE,
        Command::WeaponsControl { to: sim::Addressee::Unit(id), status: sim::view::WeaponsStatus::Hold },
    );
    sim
}

fn air_reports(ev: &[Event]) -> Vec<AirReport> {
    ev.iter()
        .filter_map(|e| match e {
            Event::Air { report, .. } => Some(report.clone()),
            _ => None,
        })
        .collect()
}

/// A helicopter hovering masked behind a crest is not seen by a tank beyond it; once it unmasks
/// the tank sees it (plan §2.3, §11).
#[test]
fn a_masked_helicopter_is_hidden_and_seen_once_unmasked() {
    let mut sim = helo_sim(1990, vec![unit("R1", "t72a", [2000.0, 3600.0], 180.0, Some("1"))]);
    // Weapons hold: the team only hovers, unmasks and remasks.
    let req = AirRequest::AttackByFire { centre: [2000.0, 3500.0], radius_m: 400.0, bp: Some([2000.0, 1780.0]) };
    sim.submit_immediate(BLUE, Command::RequestAir { asset: 0, request: req });
    let red_tank = 1usize; // world index: B1 = 0, R1 = 1, aircraft after
    let mut seen_masked = 0;
    let mut seen_up = 0;
    let mut up_ticks = 0;
    let mut masked_ticks = 0;
    for _ in 0..(400 * 20) {
        sim.step();
        let w = sim.truth();
        for k in 0..w.len() {
            let Some(a) = w.air[k].as_ref() else { continue };
            if !a.active {
                continue;
            }
            let tracked = w.sensors[red_tank]
                .as_ref()
                .and_then(|s| s.track(k))
                .is_some_and(|t| t.last_seen_tick == sim.tick() - 1 || t.last_seen_tick + 5 >= sim.tick());
            match a.heli {
                sim::air::HeliPhase::Masked { since, .. } if sim.tick() - since > 100 => {
                    masked_ticks += 1;
                    seen_masked += tracked as u32;
                }
                sim::air::HeliPhase::Up { since, .. } if sim.tick() - since > 100 => {
                    up_ticks += 1;
                    seen_up += tracked as u32;
                }
                _ => {}
            }
        }
    }
    assert!(masked_ticks > 100, "the team hovered masked ({masked_ticks})");
    assert!(up_ticks > 100, "the team unmasked ({up_ticks})");
    assert_eq!(seen_masked, 0, "a masked helicopter is not seen");
    assert!(seen_up > 0, "an unmasked helicopter is seen");
}

/// The team arrives after its response time, kills from its battle position and goes home at
/// winchester or bingo, then rearms (plan §4.4).
#[test]
fn an_attack_helicopter_team_engages_from_its_battle_position_and_returns() {
    let red: Vec<_> =
        (0..4).map(|i| unit(&format!("R{i}"), "t72a", [1700.0 + 200.0 * i as f64, 3400.0], 180.0, Some("1"))).collect();
    let mut sim = helo_sim(1990, red);
    // The company holds fire: this test is about the engagement cycle, not about ground fire.
    for k in 1..5 {
        let id = sim.truth().id[k];
        sim.submit_immediate(
            RED,
            Command::WeaponsControl { to: sim::Addressee::Unit(id), status: sim::view::WeaponsStatus::Hold },
        );
    }
    let req = AirRequest::AttackByFire { centre: [2000.0, 3400.0], radius_m: 500.0, bp: Some([2000.0, 1780.0]) };
    sim.submit_immediate(BLUE, Command::RequestAir { asset: 0, request: req });
    let ev = run(&mut sim, 3000.0);
    let reports = air_reports(&ev);
    assert!(matches!(reports.first(), Some(AirReport::Accepted { .. })), "{reports:?}");
    assert!(reports.contains(&AirReport::OnStation), "{reports:?}");
    let kills = (1..5).filter(|&k| sim.truth().condition[k] != sim::view::Condition::Operational).count();
    assert!(kills >= 1, "the team hurt the company from stand-off: {kills}");
    assert!(
        reports.iter().any(|r| matches!(r, AirReport::Winchester | AirReport::Bingo | AirReport::Returning)),
        "{reports:?}"
    );
    assert!(reports.iter().any(|r| matches!(r, AirReport::Rearming { .. })), "{reports:?}");
}

fn cas_sim(blue_at: [f64; 2], with_battery: bool) -> Sim {
    let ds = data();
    let map = map(&ds, 1000, 1000, "grassland", |_, _| 0.0);
    let red: Vec<_> =
        (0..3).map(|i| unit(&format!("R{i}"), "t72a", [1800.0 + 150.0 * i as f64, 3000.0], 180.0, Some("1"))).collect();
    let mut sc = scenario(12 * 3600, vec![unit("B1", "m1", blue_at, 0.0, Some("1"))], red);
    sc.date = (1987, 6, 1);
    let mut a = assign("HOG", "a10a", [2000.0, -9000.0]);
    a.sorties = 1;
    sc.sides[0].air_support = vec![a];
    if with_battery {
        sc.sides[0].fire_support = vec![sim_data::BatteryAssign {
            callsign: "STEEL".into(),
            battery: "sph155_btry".into(),
            position: [3800.0, 200.0],
            he_rounds: None,
            smoke_rounds: None,
            resupplies: None,
        }];
    }
    // Both sides hold fire: the test is about the pass.
    let mut sim = Sim::new(&sc, ds, map).unwrap();
    for k in 0..4 {
        let id = sim.truth().id[k];
        sim.submit_immediate(
            if k == 0 { BLUE } else { RED },
            Command::WeaponsControl { to: sim::Addressee::Unit(id), status: sim::view::WeaponsStatus::Hold },
        );
    }
    sim
}

fn cas(target: [f64; 2], danger_close: bool) -> Command {
    Command::RequestAir {
        asset: 0,
        request: AirRequest::Cas { target, mark: AirMark::None, heading_deg: None, danger_close },
    }
}

/// Danger close (ATP 3-09.32 risk-estimate distances, JP 3-09.3): an own unit inside the
/// distance refuses the request unless the commander accepts it.
#[test]
fn danger_close_is_refused_unless_accepted() {
    let mut sim = cas_sim([2000.0, 2900.0], false);
    sim.submit_immediate(BLUE, cas([2000.0, 3000.0], false));
    let ev = run(&mut sim, 2.0);
    assert!(air_reports(&ev).contains(&AirReport::Denied(AirDeny::DangerClose)), "{:?}", air_reports(&ev));
    sim.submit_immediate(BLUE, cas([2000.0, 3000.0], true));
    let ev = run(&mut sim, 2.0);
    assert!(matches!(air_reports(&ev).first(), Some(AirReport::Accepted { .. })), "{:?}", air_reports(&ev));
}

/// A pass arrives after the response time, the crew acquires the target and the gun or a
/// missile hurts the tanks (plan §3.2–3.4).
#[test]
fn a_cas_pass_arrives_acquires_and_strikes() {
    let mut sim = cas_sim([2000.0, 600.0], false);
    sim.submit_immediate(BLUE, cas([2000.0, 3000.0], false));
    let ev = run(&mut sim, 600.0);
    let r = air_reports(&ev);
    assert!(r.iter().any(|x| matches!(x, AirReport::In { .. })), "{r:?}");
    assert!(r.iter().any(|x| matches!(x, AirReport::Tally { .. })), "{r:?}");
    let hurt = (1..4).filter(|&k| sim.truth().condition[k] != sim::view::Condition::Operational).count();
    assert!(hurt >= 1, "{r:?}");
}

/// ABORT before release means no impact (JP 3-09.3).
#[test]
fn abort_before_release_means_no_impact() {
    let mut sim = cas_sim([2000.0, 600.0], false);
    sim.submit_immediate(BLUE, cas([2000.0, 3000.0], false));
    // Response 30 s, then about 9 km at 160 m/s: abort while the flight runs in.
    let ev = run(&mut sim, 40.0);
    assert!(air_reports(&ev).iter().any(|x| matches!(x, AirReport::In { .. })));
    sim.submit_immediate(BLUE, Command::AbortAir { asset: 0 });
    let ev = run(&mut sim, 300.0);
    assert!(!ev.iter().any(|e| matches!(e, Event::Hit { .. })), "no strike after the abort");
    assert!(!air_reports(&ev).iter().any(|x| matches!(x, AirReport::Tally { .. })));
}

/// A laser mark (JP 3-09.3) needs the side's designator in service; with it the A-10C drops its
/// laser-guided bombs on the spot (plan §3.3, §3.4).
#[test]
fn a_laser_mark_needs_a_designator_and_brings_guided_bombs() {
    let laser = |year: i32, aircraft: &str| {
        let ds = data();
        let map = map(&ds, 1000, 1000, "grassland", |_, _| 0.0);
        let red: Vec<_> = (0..3)
            .map(|i| unit(&format!("R{i}"), "t72a", [1800.0 + 150.0 * i as f64, 3000.0], 180.0, Some("1")))
            .collect();
        let mut sc = scenario(12 * 3600, vec![unit("B1", "m1", [2000.0, 600.0], 0.0, Some("1"))], red);
        sc.date = (year, 6, 1);
        let mut a = assign("HOG", aircraft, [2000.0, -9000.0]);
        a.sorties = 1;
        a.load = Some("GENERAL".into());
        sc.sides[0].air_support = vec![a];
        let mut sim = Sim::new(&sc, ds.clone(), map).unwrap();
        for k in 0..4 {
            let id = sim.truth().id[k];
            sim.submit_immediate(
                if k == 0 { BLUE } else { RED },
                Command::WeaponsControl { to: sim::Addressee::Unit(id), status: sim::view::WeaponsStatus::Hold },
            );
        }
        sim.submit_immediate(
            BLUE,
            Command::RequestAir {
                asset: 0,
                request: AirRequest::Cas {
                    target: [2000.0, 3000.0],
                    mark: AirMark::Laser,
                    heading_deg: None,
                    danger_close: false,
                },
            },
        );
        let ev = run(&mut sim, 400.0);
        let gbu = ds.ammo.iter().position(|a| a.id == "bomb_gbu12").unwrap();
        let w = sim.truth();
        let left: u32 =
            w.air.iter().flatten().flat_map(|s| s.stores.iter()).filter(|(i, _)| *i == gbu).map(|(_, n)| *n).sum();
        (air_reports(&ev), left)
    };
    let (r, left) = laser(2010, "a10c");
    assert!(matches!(r.first(), Some(AirReport::Accepted { .. })), "{r:?}");
    assert!(r.iter().any(|x| matches!(x, AirReport::Tally { .. })), "{r:?}");
    assert!(left < 8, "a guided bomb was dropped ({left} of 8 left)");
    // The designator date in data/combat/air.ron is 1982: none in 1980.
    let (r, _) = laser(1980, "a10a");
    assert_eq!(r.first(), Some(&AirReport::Denied(AirDeny::NoLaser)), "{r:?}");
}

/// A battery mission whose line of fire crosses the pass is held while the aircraft are in the
/// airspace, then fired (JP 3-09.3 informal airspace coordination area; plan §6).
#[test]
fn a_battery_mission_across_the_pass_is_held_then_fired() {
    let mut sim = cas_sim([2000.0, 600.0], true);
    sim.submit_immediate(BLUE, cas([2000.0, 3000.0], false));
    run(&mut sim, 1.0);
    sim.submit_immediate(
        BLUE,
        Command::CallForFire { battery: 0, at: [2300.0, 3100.0], kind: sim::FireKind::He, volleys: 1 },
    );
    let ev = run(&mut sim, 400.0);
    let held = ev.iter().position(|e| matches!(e, Event::FireSupport { report: sim::FireReport::CheckFireAir, .. }));
    let shot = ev.iter().position(|e| matches!(e, Event::FireSupport { report: sim::FireReport::Shot, .. }));
    assert!(held.is_some(), "the mission is held");
    assert!(shot.is_some_and(|s| s > held.unwrap()), "and fired afterwards");
}

/// The asset views show on call, then en route, then on station (plan §9).
#[test]
fn the_air_view_follows_the_asset() {
    let mut sim = cas_sim([2000.0, 600.0], false);
    assert_eq!(sim.perceived(BLUE).air[0].status, AirStatus::OnCall);
    assert!(sim.perceived(RED).air.is_empty(), "the enemy does not see our assets");
    sim.submit_immediate(BLUE, cas([2000.0, 3000.0], false));
    run(&mut sim, 1.0);
    assert!(matches!(sim.perceived(BLUE).air[0].status, AirStatus::EnRoute { .. }));
    run(&mut sim, 40.0);
    assert!(matches!(sim.perceived(BLUE).air[0].status, AirStatus::OnStation { .. }));
}

/// A ZSU-23-4 and a Strela-10 covering the target make low passes costly (plan §5, §11): over a
/// few seeds the flight takes hits, and none without the air defence.
#[test]
fn air_defence_over_the_target_makes_low_passes_costly() {
    let mut hit_with = 0;
    let mut hit_without = 0;
    for seed in 1..=4u64 {
        for with_ad in [true, false] {
            let ds = data();
            let map = map(&ds, 1000, 1000, "grassland", |_, _| 0.0);
            let mut red: Vec<_> = (0..3)
                .map(|i| unit(&format!("R{i}"), "t72a", [1800.0 + 150.0 * i as f64, 3000.0], 180.0, Some("1")))
                .collect();
            if with_ad {
                red.push(unit("AD1", "zsu23_4", [2000.0, 3300.0], 180.0, Some("AD")));
                red.push(unit("AD2", "strela10", [1700.0, 3300.0], 180.0, Some("AD")));
            }
            let mut sc = scenario(12 * 3600, vec![unit("B1", "m1", [2000.0, 300.0], 0.0, Some("1"))], red);
            sc.date = (1987, 6, 1);
            sc.seed = seed;
            let mut a = assign("HOG", "a10a", [2000.0, -9000.0]);
            a.sorties = 1;
            sc.sides[0].air_support = vec![a];
            let mut sim = Sim::new(&sc, ds, map).unwrap();
            sim.submit_immediate(BLUE, cas([2000.0, 3000.0], false));
            let ev = run(&mut sim, 900.0);
            let n = air_reports(&ev)
                .iter()
                .filter(|r| matches!(r, AirReport::Hit { .. } | AirReport::ShotDown { .. }))
                .count();
            if with_ad {
                hit_with += n;
            } else {
                hit_without += n;
            }
        }
    }
    assert_eq!(hit_without, 0);
    assert!(hit_with >= 1, "air defence hit the flight {hit_with} times in 4 battles");
    assert!(hit_with <= 12, "but does not wipe it out every time: {hit_with}");
}

/// Tanks engage an unmasked helicopter with their guns (plan §2.4), and a Stinger team fires at
/// helicopters (plan §5).
#[test]
fn ground_fire_and_missile_teams_engage_helicopters() {
    let ds = data();
    let map = map(&ds, 1000, 1000, "grassland", ridge);
    let blue = vec![
        unit("B1", "m1", [1900.0, 3500.0], 180.0, Some("1")),
        unit("B2", "m1", [2100.0, 3500.0], 180.0, Some("1")),
        squad("S1", "manpads_b", [2000.0, 3300.0], Some("AD"), None),
    ];
    let mut sc = scenario(12 * 3600, blue, vec![unit("R1", "t72a", [400.0, 400.0], 0.0, Some("1"))]);
    sc.date = (1987, 6, 1);
    sc.sides[1].air_support = vec![assign("ROTOR", "mi24v", [2000.0, -3000.0])];
    let mut sim = Sim::new(&sc, ds, map).unwrap();
    let id = sim.truth().id[3];
    sim.submit_immediate(
        RED,
        Command::WeaponsControl { to: sim::Addressee::Unit(id), status: sim::view::WeaponsStatus::Hold },
    );
    let req = AirRequest::AttackByFire { centre: [2000.0, 3500.0], radius_m: 400.0, bp: Some([2000.0, 1780.0]) };
    sim.submit_immediate(RED, Command::RequestAir { asset: 0, request: req });
    let ev = run(&mut sim, 1500.0);
    let w = sim.truth();
    let tank_ids = [w.id[0], w.id[1]];
    let team = w.id[2];
    // Shots towards the battle position south of the ridge are shots at the helicopters.
    let at_heli = |unit: sim::EntityId| {
        ev.iter().any(|e| matches!(e, Event::Fired { unit: u, to, .. } if *u == unit && to[1] < 2300.0))
    };
    assert!(tank_ids.iter().any(|&t| at_heli(t)), "a tank fired at the helicopters");
    assert!(at_heli(team), "the Stinger team fired");
}

/// React to air attack (plan §5): a platoon struck from the air reports it, and a moving one
/// set to DISPERSE sidesteps off the attack line.
#[test]
fn a_platoon_under_air_attack_reports_and_disperses() {
    let ds = data();
    let map = map(&ds, 1000, 1000, "grassland", |_, _| 0.0);
    let red: Vec<_> =
        (0..3).map(|i| unit(&format!("R{i}"), "t72a", [1800.0 + 150.0 * i as f64, 3200.0], 180.0, Some("1"))).collect();
    let mut sc = scenario(12 * 3600, vec![unit("B1", "m1", [2000.0, 300.0], 0.0, Some("1"))], red);
    sc.date = (1987, 6, 1);
    sc.sides[0].air_support = vec![assign("HOG", "a10a", [2000.0, -9000.0])];
    let mut sim = Sim::new(&sc, ds, map).unwrap();
    for k in 0..4 {
        let id = sim.truth().id[k];
        sim.submit_immediate(
            if k == 0 { BLUE } else { RED },
            Command::WeaponsControl { to: sim::Addressee::Unit(id), status: sim::view::WeaponsStatus::Hold },
        );
    }
    let platoon = sim.perceived(RED).platoons[0].id;
    sim.submit_immediate(
        RED,
        Command::PlatoonMove {
            platoon,
            destination: [1950.0, 2000.0],
            via: vec![],
            formation: None,
            technique: sim_data::Technique::Traveling,
            speed_limit_mps: Some(2.0),
        },
    );
    sim.submit_immediate(BLUE, cas([1950.0, 3100.0], false));
    let ev = run(&mut sim, 400.0);
    let report =
        ev.iter().find_map(|e| match e {
            Event::PlatoonReport {
                side, report: sim::PlatoonReport::AirAttack { reaction, helicopters, .. }, ..
            } if *side == RED => Some((*reaction, *helicopters)),
            _ => None,
        });
    assert_eq!(report, Some((sim::view::AirReaction::Disperse, false)));
    assert!(sim.perceived(RED).platoons[0].air_attack_tick.is_some());
}

/// The side's own air requests as accepted over the net, with the request each answers.
fn accepted(ev: &[Event], side: sim::SideId) -> usize {
    ev.iter()
        .filter(|e| matches!(e, Event::Air { side: s, report: AirReport::Accepted { .. }, .. } if *s == side))
        .count()
}

/// AS6, commander AI in the attack (plan §8; FM 100-2-1 / FM 90-21 aviation in support of the
/// attack): CAS on the fresh contacts on the objective, never danger close.
#[test]
fn the_commander_requests_cas_on_the_defended_objective() {
    let ds = data();
    let map = map(&ds, 1000, 1000, "grassland", |_, _| 0.0);
    let mut sc = scenario(
        12 * 3600,
        vec![unit("1-1", "m1", [2000.0, 600.0], 0.0, Some("1"))],
        vec![unit("211", "t72a", [2000.0, 3000.0], 180.0, Some("21"))],
    );
    sc.date = (1987, 6, 1);
    sc.objectives = vec![sim_data::ObjectiveDef { name: "OBJ".into(), centre: [2000.0, 3000.0], radius_m: 300.0 }];
    sc.sides[0].air_support = vec![assign("HOG", "a10a", [2000.0, -9000.0])];
    sc.sides[0].ai = Some(sim_data::AiPlan {
        tasks: vec![sim_data::AiTask {
            platoons: vec!["1".into()],
            mission: sim_data::Mission::Attack {
                axis: vec![[2000.0, 1200.0], [2000.0, 3000.0]],
                objective: "OBJ".into(),
            },
            start_s: 10.0,
            release_on_contact: false,
            latest_s: None,
        }],
    });
    let mut sim = Sim::new(&sc, ds, map).unwrap();
    for k in 0..2 {
        let id = sim.truth().id[k];
        sim.submit_immediate(
            if k == 0 { BLUE } else { RED },
            Command::WeaponsControl { to: sim::Addressee::Unit(id), status: sim::view::WeaponsStatus::Hold },
        );
    }
    let ev = run(&mut sim, 120.0);
    assert_eq!(accepted(&ev, BLUE), 1, "one CAS request on the objective: {:?}", air_reports(&ev));
    let task = sim.perceived(BLUE).air[0].task.clone();
    assert!(
        matches!(task, Some(AirRequest::Cas { target, danger_close: false, .. }) if dist(target, [2000.0, 3000.0]) < 300.0),
        "{task:?}"
    );
}

/// AS6, commander AI in the defence (plan §8): attack helicopters on the enemy closing on the
/// battle position.
#[test]
fn the_commander_requests_attack_helicopters_on_a_breakthrough() {
    let ds = data();
    let map = map(&ds, 1000, 1000, "grassland", |_, _| 0.0);
    let mut sc = scenario(
        12 * 3600,
        vec![unit("1-1", "m1", [2000.0, 600.0], 0.0, Some("1"))],
        vec![unit("211", "t72a", [2000.0, 2600.0], 180.0, Some("21"))],
    );
    sc.date = (1987, 6, 1);
    sc.sides[0].air_support = vec![assign("SABRE", "ah64a", [2000.0, -3000.0])];
    sc.sides[0].ai = Some(sim_data::AiPlan {
        tasks: vec![sim_data::AiTask {
            platoons: vec!["1".into()],
            mission: sim_data::Mission::Defend {
                centre: [2000.0, 600.0],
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
    let mut sim = Sim::new(&sc, ds, map).unwrap();
    for k in 0..2 {
        let id = sim.truth().id[k];
        sim.submit_immediate(
            if k == 0 { BLUE } else { RED },
            Command::WeaponsControl { to: sim::Addressee::Unit(id), status: sim::view::WeaponsStatus::Hold },
        );
    }
    let ev = run(&mut sim, 120.0);
    assert_eq!(accepted(&ev, BLUE), 1, "{:?}", air_reports(&ev));
    let task = sim.perceived(BLUE).air[0].task.clone();
    assert!(
        matches!(task, Some(AirRequest::AttackByFire { centre, .. }) if dist(centre, [2000.0, 2600.0]) < 300.0),
        "{task:?}"
    );
    // TODO AS9: the team gets a battle position behind the defence, at stand-off from the target.
    let Some(AirRequest::AttackByFire { centre, bp: Some(bp), .. }) = task else { panic!("a battle position") };
    assert!((dist(bp, centre) - 3000.0).abs() < 1.0 && bp[1] < 600.0, "{bp:?}");
}

/// TODO AS9: without a battle position the aircrew pick firing positions that see the
/// engagement area within the sight's identification range (3 km), not at missile reach.
#[test]
fn a_team_without_a_battle_position_fires_from_within_identification_range() {
    let red: Vec<_> =
        (0..4).map(|i| unit(&format!("R{i}"), "t72a", [1700.0 + 200.0 * i as f64, 3400.0], 180.0, Some("1"))).collect();
    let mut sim = helo_sim(1990, red);
    for k in 1..5 {
        let id = sim.truth().id[k];
        sim.submit_immediate(
            RED,
            Command::WeaponsControl { to: sim::Addressee::Unit(id), status: sim::view::WeaponsStatus::Hold },
        );
    }
    let req = AirRequest::AttackByFire { centre: [2000.0, 3400.0], radius_m: 500.0, bp: None };
    sim.submit_immediate(BLUE, Command::RequestAir { asset: 0, request: req });
    let ev = run(&mut sim, 1500.0);
    let ranges: Vec<f64> = ev
        .iter()
        .filter_map(|e| match e {
            Event::Fired { unit, range_m, .. } if *unit != sim.truth().id[0] => Some(*range_m),
            _ => None,
        })
        .collect();
    assert!(!ranges.is_empty(), "the team fired: {:?}", air_reports(&ev));
    assert!(ranges.iter().all(|r| *r <= 3600.0), "{ranges:?}");
    let kills = (1..5).filter(|&k| sim.truth().condition[k] != sim::view::Condition::Operational).count();
    assert!(kills >= 1, "{kills}");
}

/// No request while the enemy is far from the defended position (outside the trigger).
#[test]
fn the_defending_commander_waits_for_the_trigger() {
    let ds = data();
    let map = map(&ds, 1000, 1000, "grassland", |_, _| 0.0);
    let mut sc = scenario(
        12 * 3600,
        vec![unit("1-1", "m1", [2000.0, 600.0], 0.0, Some("1"))],
        vec![unit("211", "t72a", [2000.0, 3600.0], 180.0, Some("21"))],
    );
    sc.date = (1987, 6, 1);
    sc.sides[0].air_support = vec![assign("SABRE", "ah64a", [2000.0, -3000.0])];
    sc.sides[0].ai = Some(sim_data::AiPlan {
        tasks: vec![sim_data::AiTask {
            platoons: vec!["1".into()],
            mission: sim_data::Mission::Defend {
                centre: [2000.0, 600.0],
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
    let mut sim = Sim::new(&sc, ds, map).unwrap();
    let ev = run(&mut sim, 60.0);
    assert_eq!(accepted(&ev, BLUE), 0, "{:?}", air_reports(&ev));
}

/// AS7 power lines (plan §7): a helicopter crossing a line climbs over the wires, never under
/// them, and its firing positions keep clear of the line.
#[test]
fn helicopters_climb_over_power_lines() {
    let ds = data();
    let wire = 20.0f32;
    let map = map_with(&ds, 1000, 1000, "grassland", |p| {
        p.features.power_lines.push(terrain::features::PowerLine {
            id: 900,
            points: vec![[0.0, 1000.0], [2000.0, 1000.0], [4000.0, 1000.0]],
            props: terrain::features::PowerLineProps { wire_height_m: wire, pylon_height_m: 30.0 },
        });
    });
    assert_eq!(sim::air::wire_height(&map, [2000.0, 900.0], [2000.0, 1100.0]), Some(wire as f64));
    assert_eq!(sim::air::wire_height(&map, [2000.0, 900.0], [2000.0, 990.0]), None);
    let mut sc = scenario(12 * 3600, vec![unit("B1", "m1", [400.0, 400.0], 0.0, Some("1"))], vec![]);
    sc.date = (1990, 6, 1);
    sc.sides[0].air_support = vec![assign("SABRE", "ah64a", [2000.0, -2000.0])];
    let mut sim = Sim::new(&sc, ds, map).unwrap();
    let req = AirRequest::AttackByFire { centre: [2000.0, 3000.0], radius_m: 500.0, bp: Some([2000.0, 1050.0]) };
    sim.submit_immediate(BLUE, Command::RequestAir { asset: 0, request: req });
    let mut crossed = 0;
    let mut prev: Vec<Option<[f64; 2]>> = vec![None; sim.truth().len()];
    for _ in 0..(400 * sim::TICK_HZ) {
        sim.step();
        let w = sim.truth();
        prev.resize(w.len(), None);
        for (k, last) in prev.iter_mut().enumerate() {
            let Some(s) = w.air[k].as_ref().filter(|s| s.active) else { continue };
            let p = w.transform[k].pos;
            if let Some(q) = *last
                && (q[1] - 1000.0).signum() != (p[1] - 1000.0).signum()
            {
                crossed += 1;
                assert!(s.alt >= wire as f64, "under the wires at {:.1} m", s.alt);
            }
            *last = Some(p);
        }
    }
    assert!(crossed >= 2, "both helicopters crossed the line: {crossed}");
    let pos = &sim.perceived(BLUE).air[0].positions;
    assert!(!pos.is_empty());
    assert!(pos.iter().all(|p| (p[1] - 1000.0).abs() >= 60.0), "firing positions clear of the wires: {pos:?}");
}

/// TODO NAT13: every attack helicopter in the data, in the first year of each of its loads, flies
/// an attack by fire on a tank platoon: a load with guided missiles strikes home, a gun and rocket
/// load at least fires (the national types use the same mechanism as the AH-64; a load whose
/// rounds are out of service, or a missile the crew cannot fire from its positions, would leave
/// it silent).
#[test]
fn every_attack_helicopter_fights() {
    let ds = data();
    let mut silent = Vec::new();
    for a in ds.aircraft.iter().filter(|a| a.kind == sim_data::AirKind::Helicopter) {
        let mut years: Vec<i32> =
            a.loads.iter().map(|l| (l.in_service.from.max(a.in_service.from) + 1).max(1980)).collect();
        years.sort();
        years.dedup();
        for year in years {
            let load = a.load_for(None, year).unwrap();
            let guided = load.items.iter().any(|l| ds.ammo(&l.ammo).is_some_and(|x| x.guided));
            let red: Vec<_> = (0..4)
                .map(|i| unit(&format!("R{i}"), "t72a", [1700.0 + 200.0 * i as f64, 3400.0], 180.0, Some("1")))
                .collect();
            let mut sim = helo_sim_with(&a.id, year, red);
            for k in 1..5 {
                let id = sim.truth().id[k];
                sim.submit_immediate(
                    RED,
                    Command::WeaponsControl { to: sim::Addressee::Unit(id), status: sim::view::WeaponsStatus::Hold },
                );
            }
            let req = AirRequest::AttackByFire { centre: [2000.0, 3400.0], radius_m: 500.0, bp: None };
            sim.submit_immediate(BLUE, Command::RequestAir { asset: 0, request: req });
            let ev = run(&mut sim, 1500.0);
            let tank = sim.truth().id[0];
            let shots = ev.iter().filter(|e| matches!(e, Event::Fired { unit, .. } if *unit != tank)).count();
            let hits = ev.iter().filter(|e| matches!(e, Event::Fired { unit, hit: true, .. } if *unit != tank)).count();
            eprintln!("{} {year} {}: {shots} shots, {hits} hits", a.id, load.name);
            if (guided && hits == 0) || shots == 0 {
                silent.push(format!("{} {year}: {shots} shots, {hits} hits", a.id));
            }
        }
    }
    assert!(silent.is_empty(), "{silent:?}");
}

/// TODO NAT14: every national air defence vehicle and missile team, in the first year of each of
/// its weapons, engages aircraft attacking the position it covers. A unit with a missile is tried
/// against an A-10 pass on a tank platoon beside it (as
/// `air_defence_over_the_target_makes_low_passes_costly`), up to four seeds; a gun-only unit
/// against Mi-24s firing from a battle position within its gun range, since a gun's reaction is
/// longer than a low jet pass lasts (the ZSU-23-4 control behaves the same). The national types use
/// the same mechanism as the ZSU-23-4 and the Stinger team.
#[test]
fn every_national_air_defence_unit_engages_attacking_aircraft() {
    let ds = data();
    let vehicles = [
        "zsu23_4",
        "gepard",
        "type87",
        "roland_marder",
        "roland_amx30",
        "tracked_rapier",
        "stormer_hvm",
        "avenger",
        "tor_m1",
        "k30",
        "pgz95",
        "sidam25",
    ];
    let teams = [
        "manpads_fr",
        "manpads_uk",
        "manpads_se",
        "manpads_cn",
        "manpads_pk",
        "manpads_ir",
        "manpads_pl",
        "manpads_jp",
        "manpads_kr",
    ];
    let mut cases: Vec<(&str, bool, i32)> = Vec::new();
    for v in vehicles {
        let d = ds.vehicle(v).unwrap_or_else(|| panic!("{v}"));
        for w in &d.air_defence.as_ref().unwrap().weapons {
            cases.push((v, false, w.in_service.from.max(d.in_service.from).max(1981)));
        }
    }
    for t in teams {
        let d = ds.squad(t).unwrap_or_else(|| panic!("{t}"));
        for w in &d.anti_air {
            cases.push((t, true, w.in_service.from.max(1981)));
        }
    }
    cases.sort();
    cases.dedup();
    let ad_unit = |id: &str, team: bool, at: [f64; 2]| {
        if team { squad("AD1", id, at, Some("AD"), None) } else { unit("AD1", id, at, 180.0, Some("AD")) }
    };
    // An A-10 pass on three tanks with the unit beside them; shots by the unit.
    let jet = |id: &str, team: bool, year: i32, seed: u64| {
        let map = map(&ds, 1000, 1000, "grassland", |_, _| 0.0);
        let mut red: Vec<_> = (0..3)
            .map(|i| unit(&format!("R{i}"), "t72a", [1800.0 + 150.0 * i as f64, 3000.0], 180.0, Some("1")))
            .collect();
        red.push(ad_unit(id, team, [2000.0, 3300.0]));
        let mut sc = scenario(12 * 3600, vec![unit("B1", "m1", [2000.0, 300.0], 0.0, Some("1"))], red);
        sc.date = (year, 6, 1);
        sc.seed = seed;
        let mut a = assign("HOG", if year <= 2010 { "a10a" } else { "a10c" }, [2000.0, -9000.0]);
        a.sorties = 1;
        sc.sides[0].air_support = vec![a];
        let mut sim = Sim::new(&sc, ds.clone(), map).unwrap_or_else(|e| panic!("{id} {year}: {e:?}"));
        sim.submit_immediate(BLUE, cas([2000.0, 3000.0], false));
        let ev = run(&mut sim, 900.0);
        let ad = sim.truth().id[4];
        ev.iter().filter(|e| matches!(e, Event::Fired { unit, .. } if *unit == ad)).count()
    };
    // Mi-24s attacking two tanks from behind a ridge; the unit 1 km from their battle position.
    let helo = |id: &str, team: bool, year: i32| {
        let map = map(&ds, 1000, 1000, "grassland", ridge);
        let blue = vec![
            unit("B1", "m1", [1900.0, 3500.0], 180.0, Some("1")),
            unit("B2", "m1", [2100.0, 3500.0], 180.0, Some("1")),
            ad_unit(id, team, [2000.0, 2800.0]),
        ];
        let mut sc = scenario(12 * 3600, blue, vec![unit("R1", "t72a", [400.0, 400.0], 0.0, Some("1"))]);
        sc.date = (year, 6, 1);
        sc.sides[1].air_support = vec![assign("ROTOR", "mi24v", [2000.0, -3000.0])];
        let mut sim = Sim::new(&sc, ds.clone(), map).unwrap_or_else(|e| panic!("{id} {year}: {e:?}"));
        let ids: Vec<_> = (0..4).map(|k| sim.truth().id[k]).collect();
        for (k, &u) in ids.iter().enumerate().filter(|(k, _)| *k != 2) {
            sim.submit_immediate(
                if k < 3 { BLUE } else { RED },
                Command::WeaponsControl { to: sim::Addressee::Unit(u), status: sim::view::WeaponsStatus::Hold },
            );
        }
        let req = AirRequest::AttackByFire { centre: [2000.0, 3500.0], radius_m: 400.0, bp: Some([2000.0, 1780.0]) };
        sim.submit_immediate(RED, Command::RequestAir { asset: 0, request: req });
        let ev = run(&mut sim, 1500.0);
        ev.iter().filter(|e| matches!(e, Event::Fired { unit, to, .. } if *unit == ids[2] && to[1] < 2300.0)).count()
    };
    let mut silent = Vec::new();
    for (id, team, year) in cases {
        let missile = if team {
            true
        } else {
            ds.vehicle(id)
                .unwrap()
                .air_defence
                .as_ref()
                .unwrap()
                .weapons
                .iter()
                .any(|w| w.in_service.contains(year) && w.kind == sim_data::AirWeaponKind::Missile)
        };
        let shots = if missile {
            (1..=4u64).map(|s| jet(id, team, year, s)).find(|&n| n > 0).unwrap_or(0)
        } else {
            helo(id, team, year)
        };
        eprintln!("{id} {year} ({}): {shots} shots", if missile { "jet pass" } else { "helicopters" });
        if shots == 0 {
            silent.push(format!("{id} {year}"));
        }
    }
    assert!(silent.is_empty(), "{silent:?}");
}

/// TODO NAT16: every attack jet in the data, with each of its loads in the load's first year,
/// flies a close air support pass on a tank platoon: it runs in and acquires the target (up to
/// three seeds). The national types use the same mechanism as the A-10 and Su-25.
#[test]
fn every_attack_jet_flies_a_pass_with_each_load() {
    let ds = data();
    let mut failed = Vec::new();
    for a in ds.aircraft.iter().filter(|a| a.kind == sim_data::AirKind::FixedWing) {
        for l in &a.loads {
            let year = l.in_service.from.max(a.in_service.from).max(1981);
            if !a.in_service.contains(year) || !l.in_service.contains(year) {
                continue;
            }
            let mut ok = false;
            for seed in 1..=3u64 {
                let map = map(&ds, 1000, 1000, "grassland", |_, _| 0.0);
                let red: Vec<_> = (0..3)
                    .map(|i| unit(&format!("R{i}"), "t72a", [1800.0 + 150.0 * i as f64, 3000.0], 180.0, Some("1")))
                    .collect();
                let mut sc = scenario(12 * 3600, vec![unit("B1", "m1", [2000.0, 600.0], 0.0, Some("1"))], red);
                sc.date = (year, 6, 1);
                sc.seed = seed;
                let mut asg = assign("HOG", &a.id, [2000.0, -9000.0]);
                asg.sorties = 1;
                asg.load = Some(l.name.clone());
                sc.sides[0].air_support = vec![asg];
                let mut sim = Sim::new(&sc, ds.clone(), map).unwrap_or_else(|e| panic!("{} {year}: {e:?}", a.id));
                for k in 0..4 {
                    let id = sim.truth().id[k];
                    sim.submit_immediate(
                        if k == 0 { BLUE } else { RED },
                        Command::WeaponsControl {
                            to: sim::Addressee::Unit(id),
                            status: sim::view::WeaponsStatus::Hold,
                        },
                    );
                }
                sim.submit_immediate(BLUE, cas([2000.0, 3000.0], false));
                let ev = run(&mut sim, 600.0);
                let r = air_reports(&ev);
                let hurt = (1..4).filter(|&k| sim.truth().condition[k] != sim::view::Condition::Operational).count();
                if r.iter().any(|x| matches!(x, AirReport::In { .. }))
                    && r.iter().any(|x| matches!(x, AirReport::Tally { .. }))
                {
                    eprintln!("{} {} {year}: pass flown (seed {seed}), {hurt} of 3 tanks hurt", a.id, l.name);
                    ok = true;
                    break;
                }
            }
            if !ok {
                failed.push(format!("{} {} {year}", a.id, l.name));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}
