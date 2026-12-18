//! Generated battles on the built-in maps (plan QB-QUICK-BATTLE-WORKSHOP §7): every mission
//! on every map validates, places units on open ground with routes onto the objective, is
//! deterministic, and runs in the sim.

use std::path::PathBuf;
use std::sync::Arc;

use sim_data::{AutoForce, BattleMission, BattleParams, DataSet, Mission, Mix, PlatoonPick, ScenarioDef, Strength};
use terrain::bake::BakedMap;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn maps(ds: &DataSet) -> Vec<(sim_data::MapRef, BakedMap)> {
    DataSet::scenario_maps(&root())
        .into_iter()
        .map(|m| {
            let b = terragen::workflow::ensure_map(&root(), ds, &m, |_| {}).expect("map");
            (m, b)
        })
        .collect()
}

fn params(map: &sim_data::MapRef, mission: BattleMission, seed: u64, year: i32, mix: Mix) -> BattleParams {
    let mut p = BattleParams::example();
    p.map = map.clone();
    p.mission = mission;
    p.seed = seed;
    p.year = year;
    p.player.platoons = vec![
        PlatoonPick { template: "tank".into(), vehicle: None, count: None, crew: None },
        PlatoonPick { template: "tank".into(), vehicle: None, count: None, crew: None },
        PlatoonPick { template: "mech".into(), vehicle: None, count: None, crew: None },
    ];
    p.enemy.auto = Some(AutoForce { strength: Strength::Doctrinal, mix, tank: None, mech: None, scale_pct: None });
    p
}

fn ron(s: &ScenarioDef) -> String {
    sim_data::ron_options().to_string(s).unwrap()
}

fn check(s: &ScenarioDef, ds: &DataSet, map: &BakedMap) {
    assert!(sim_data::scenario_problems(s, ds).is_empty());
    let obj = &s.objectives[0];
    for side in &s.sides {
        for u in side.units.iter().filter(|u| u.squad.is_none()) {
            let speed = &map.mobility(&u.vehicle).unwrap().speed;
            assert!(battlegen::site::standable(map, speed, u.position), "{} {} at {:?}", s.id, u.callsign, u.position);
        }
        assert!(side.ai.as_ref().is_some_and(|a| !a.tasks.is_empty()), "both sides get a plan");
    }
    // Movers have an axis that ends at the objective; defenders a position near it.
    for side in &s.sides {
        for t in &side.ai.as_ref().unwrap().tasks {
            match &t.mission {
                Mission::Attack { objective, axis } => {
                    assert_eq!(objective, &obj.name);
                    assert!(!axis.is_empty());
                }
                Mission::Defend { centre, .. } => {
                    let d = ((centre[0] - obj.centre[0]).powi(2) + (centre[1] - obj.centre[1]).powi(2)).sqrt();
                    assert!(d < 1500.0, "{}: position {d:.0} m from the objective", s.id);
                }
                _ => {}
            }
        }
    }
}

#[test]
fn every_mission_generates_on_every_map() {
    let ds = DataSet::load(&root()).unwrap();
    let maps = maps(&ds);
    assert!(maps.len() >= 3, "demo, town and uplands");
    for (m, baked) in &maps {
        for mission in BattleMission::ALL {
            for seed in 1..=4 {
                for (year, mix) in [(1987, Mix::Combined), (2005, Mix::Tanks)] {
                    let p = params(m, mission, seed, year, mix);
                    let s = battlegen::generate(&p, &ds, baked)
                        .unwrap_or_else(|e| panic!("{} {mission:?} seed {seed} {year}: {e}", m.id));
                    check(&s, &ds, baked);
                }
            }
        }
    }
}

#[test]
fn same_parameters_give_the_same_scenario_and_seeds_vary_it() {
    let ds = DataSet::load(&root()).unwrap();
    let maps = maps(&ds);
    let (m, baked) = &maps[0];
    let p = params(m, BattleMission::Defend, 7, 1987, Mix::Combined);
    let a = battlegen::generate(&p, &ds, baked).unwrap();
    let b = battlegen::generate(&p, &ds, baked).unwrap();
    assert_eq!(ron(&a), ron(&b));
    let others: Vec<String> = (8..14)
        .map(|seed| {
            ron(&battlegen::generate(&params(m, BattleMission::Defend, seed, 1987, Mix::Combined), &ds, baked).unwrap())
        })
        .collect();
    assert!(others.iter().any(|o| o != &ron(&a)), "seeds change the battle");
    // The scenario round-trips through RON (SAVE AS SCENARIO, replays).
    let back: ScenarioDef = sim_data::ron_options().from_str(&ron(&a)).unwrap();
    assert_eq!(ron(&back), ron(&a));
}

/// Generated battles run in the sim, with the same state hash twice (determinism, rule 2),
/// and the commander AI of the attacker moves.
#[test]
fn generated_battles_run_deterministically() {
    let ds = Arc::new(DataSet::load(&root()).unwrap());
    let maps = maps(&ds);
    for (m, baked) in maps {
        let map = Arc::new(baked);
        for mission in BattleMission::ALL {
            let p = params(&m, mission, 3, 1987, Mix::Combined);
            let s = battlegen::generate(&p, &ds, &map).unwrap();
            let run = || {
                let mut sim = sim::Sim::new(&s, ds.clone(), map.clone()).unwrap();
                for _ in 0..(120 * sim::TICK_HZ) {
                    sim.step();
                }
                let moved = {
                    let w = sim.truth();
                    let starts: Vec<(&str, [f64; 2])> = s
                        .sides
                        .iter()
                        .flat_map(|sd| {
                            sd.units.iter().filter(|u| u.squad.is_none()).map(|u| (u.callsign.as_str(), u.position))
                        })
                        .collect();
                    (0..w.len())
                        .filter(|&k| {
                            starts.iter().any(|(cs, p0)| {
                                *cs == w.callsign[k] && {
                                    let p = w.transform[k].pos;
                                    ((p[0] - p0[0]).powi(2) + (p[1] - p0[1]).powi(2)).sqrt() > 50.0
                                }
                            })
                        })
                        .count()
                };
                (sim.state_hash(), moved)
            };
            let (h1, moved) = run();
            let (h2, _) = run();
            assert_eq!(h1, h2, "{} {mission:?}", m.id);
            assert!(moved > 0, "{} {mission:?}: nobody moved in two minutes", m.id);
        }
    }
}

/// The briefing names the objective, its grid, the assists and the enemy as estimated.
#[test]
fn briefing_is_terse_and_complete() {
    let ds = DataSet::load(&root()).unwrap();
    let maps = maps(&ds);
    let (m, baked) = &maps[0];
    let mut p = params(m, BattleMission::Attack, 2, 1987, Mix::Combined);
    p.assists.fast_reports = true;
    let s = battlegen::generate(&p, &ds, baked).unwrap();
    let b = s.briefing.as_deref().unwrap();
    let obj = &s.objectives[0].name;
    assert!(b.starts_with("SITUATION: A RED FORCE OF ABOUT"), "{b}");
    assert!(b.contains(obj) && b.contains("GRID") && b.contains("ASSISTS: FAST REPORTS."), "{b}");
    assert!(b.contains("MISSION: PLATOONS 1, 2 AND 3"), "{b}");
    assert_eq!(b, b.to_uppercase());
}

/// A platoon of configured vehicles: the scenario carries the configuration it uses (and only
/// that one) and runs.
#[test]
fn configured_vehicles_travel_with_the_scenario() {
    let ds = Arc::new(DataSet::load(&root()).unwrap());
    let maps = maps(&ds);
    let (m, baked) = &maps[0];
    let mut p = params(m, BattleMission::Meeting, 5, 1993, Mix::Tanks);
    p.player.doctrine = "generic-opfor".into();
    p.player.platoons =
        vec![PlatoonPick { template: "tank".into(), vehicle: Some("t72b~K5".into()), count: None, crew: None }];
    p.configs = vec![
        sim_data::VehicleConfig {
            name: "K5".into(),
            base: "t72b".into(),
            modules: vec!["era_k5".into()],
            load: Vec::new(),
            what_if: false,
        },
        sim_data::VehicleConfig::stock("t72a", "UNUSED"),
    ];
    let s = battlegen::generate(&p, &ds, baked).unwrap();
    assert_eq!(s.configs.len(), 1);
    assert!(s.sides[0].units.iter().all(|u| u.vehicle == "t72b~K5"));
    assert_eq!(s.sides[1].name, "RED (ENEMY)", "both sides RED: the enemy is told apart");
    let map = Arc::new(terragen::workflow::ensure_map(&root(), &ds, m, |_| {}).unwrap());
    let mut sim = sim::Sim::new(&s, ds, map).unwrap();
    for _ in 0..(30 * sim::TICK_HZ) {
        sim.step();
    }
}

/// A played quick battle replays from its replay file alone (the scenario travels in it).
#[test]
fn a_generated_battle_replays_from_the_replay_alone() {
    let ds = Arc::new(DataSet::load(&root()).unwrap());
    let maps = maps(&ds);
    let (m, baked) = &maps[0];
    let s = battlegen::generate(&params(m, BattleMission::Attack, 4, 1987, Mix::Combined), &ds, baked).unwrap();
    let map = Arc::new(terragen::workflow::ensure_map(&root(), &ds, m, |_| {}).unwrap());
    let mut sim = sim::Sim::new(&s, ds.clone(), map.clone()).unwrap();
    sim.set_ai_enabled(sim::SideId(0), false);
    let unit = sim.perceived(sim::SideId(0)).own[0].id;
    sim.submit(
        sim::SideId(0),
        sim::Command::Move { unit, destination: s.objectives[0].centre, via: vec![], speed_limit_mps: None },
    );
    for _ in 0..(90 * sim::TICK_HZ) {
        sim.step();
    }
    let rep = sim::Replay::from_ron(&sim::Replay::record(&sim).to_ron()).unwrap();
    let sc = rep.scenario_def.clone().expect("a generated scenario travels with its replay");
    let mut again = sim::Sim::new(&sc, ds, map).unwrap();
    rep.play(&mut again, |_, _| {});
    assert_eq!(again.state_hash(), rep.final_hash);
}

#[test]
fn bridges_on_the_attackers_route_are_prepared_for_demolition() {
    // TODO D10: a defender with obstacles prepares the bridges the attacker's route crosses inside
    // its depth as reserve demolitions (FM 3-34.214 ch. 4); each is a real bridge and the battle
    // starts with it.
    let ds = Arc::new(DataSet::load(&root()).unwrap());
    let mut found = 0;
    for (m, baked) in &maps(&ds) {
        for mission in [BattleMission::Attack, BattleMission::Defend] {
            for seed in 1..=8 {
                let mut p = params(m, mission, seed, 1987, Mix::Combined);
                p.player.obstacles = true;
                p.enemy.obstacles = true;
                let s = battlegen::generate(&p, &ds, baked).unwrap();
                for side in &s.sides {
                    for d in &side.demolitions {
                        assert!(
                            baked.bridges.iter().any(|b| {
                                ((b.centre[0] as f64 - d.at[0]).powi(2) + (b.centre[1] as f64 - d.at[1]).powi(2)).sqrt()
                                    < 1.0
                            }),
                            "{} {mission:?} {seed}: demolition off a bridge",
                            m.id
                        );
                        found += 1;
                    }
                }
                // Every prepared bridge blown, the attacker still has a way onto the objective
                // (a ford or another bridge): the demolitions never cut his only crossing.
                for (k, side) in s.sides.iter().enumerate() {
                    if side.demolitions.is_empty() {
                        continue;
                    }
                    let att = &s.sides[1 - k];
                    let lead = att.units.iter().find(|u| u.squad.is_none()).expect("an attacking vehicle");
                    let mut speed = (*baked.mobility(&lead.vehicle).unwrap().speed).clone();
                    for d in &side.demolitions {
                        let b = baked
                            .bridges
                            .iter()
                            .find(|b| {
                                ((b.centre[0] as f64 - d.at[0]).powi(2) + (b.centre[1] as f64 - d.at[1]).powi(2)).sqrt()
                                    < 1.0
                            })
                            .unwrap();
                        for &i in &b.cells {
                            speed.data[i as usize] = 0;
                        }
                    }
                    let route = terrain::path::Pathfinder::new().find(
                        &speed,
                        baked.elevation.cell,
                        lead.position,
                        s.objectives[0].centre,
                    );
                    assert!(route.is_some(), "{} {mission:?} {seed}: demolitions cut the attacker off", m.id);
                }
                if s.sides.iter().any(|x| !x.demolitions.is_empty()) {
                    let map = Arc::new(baked.clone());
                    sim::Sim::new(&s, ds.clone(), map).expect("the battle starts with its demolitions");
                }
            }
        }
    }
    println!("demolitions prepared: {found}");
}

#[test]
fn radars_are_offered_by_year_and_start_in_the_sim() {
    // F14: a side with `radar` gets the pack's first radar in service at its year, facing
    // the enemy; none when the option is off.
    let ds = Arc::new(DataSet::load(&root()).unwrap());
    let (m, baked) = maps(&ds).into_iter().next().unwrap();
    let mut p = params(&m, BattleMission::Attack, 3, 1987, Mix::Combined);
    p.player.radar = true;
    p.enemy.radar = true;
    let s = battlegen::generate(&p, &ds, &baked).unwrap();
    assert_eq!(s.sides[0].radars.len(), 1);
    assert_eq!(s.sides[1].radars.len(), 1);
    assert!(s.sides[0].radars[0].radar.starts_with("tpq"));
    assert_eq!(s.sides[1].radars[0].radar, "ark1", "Zoopark-1 is from 1989");
    sim::Sim::new(&s, ds.clone(), Arc::new(baked.clone())).expect("starts with its radars");
    p.year = 2015;
    let s = battlegen::generate(&p, &ds, &baked).unwrap();
    assert_eq!(s.sides[1].radars[0].radar, "zoopark1", "Zoopark-1 preferred once in service");
    // Off by default: no radar.
    let p = params(&m, BattleMission::Attack, 3, 1987, Mix::Combined);
    let s = battlegen::generate(&p, &ds, &baked).unwrap();
    assert!(s.sides.iter().all(|x| x.radars.is_empty()), "no radar unless asked for");
}

/// Quick-battle air (plan AIR-SUPPORT §8, AS6): with AIR SUPPORT on for both sides each side
/// gets the first helicopter and jet in service from its order of battle and the side facing
/// air its organic air defence; the year decides the types; the battle validates and runs the
/// same twice.
#[test]
fn quick_battle_air_follows_the_year_and_brings_air_defence() {
    let ds = Arc::new(DataSet::load(&root()).unwrap());
    let (m, baked) = maps(&ds).into_iter().next().unwrap();
    let map = Arc::new(baked);
    let types = |year: i32| {
        let mut p = params(&m, BattleMission::Attack, 5, year, Mix::Combined);
        p.player.air = true;
        p.enemy.air = true;
        let s = battlegen::generate(&p, &ds, &map).unwrap();
        check(&s, &ds, &map);
        let air: Vec<Vec<String>> =
            s.sides.iter().map(|sd| sd.air_support.iter().map(|a| a.aircraft.clone()).collect()).collect();
        let ad = s
            .sides
            .iter()
            .map(|sd| {
                sd.units
                    .iter()
                    .filter(|u| {
                        ds.vehicle(&u.vehicle).is_some_and(|v| v.air_defence.is_some())
                            || u.squad.as_ref().and_then(|q| ds.squad(q)).is_some_and(|q| !q.anti_air.is_empty())
                    })
                    .count()
            })
            .collect::<Vec<_>>();
        (s, air, ad)
    };
    let (s, air, ad) = types(1987);
    assert_eq!(air[0], ["ah64a", "a10a"], "{air:?}");
    assert_eq!(air[1], ["mi24v", "su25"], "{air:?}");
    assert!(ad.iter().all(|&n| n >= 1), "both sides face air: {ad:?}");
    let (_, air, _) = types(2015);
    assert_eq!(air[0], ["ah64d", "a10c"], "{air:?}");
    // Off by default: no aircraft and no added air defence.
    let p = params(&m, BattleMission::Attack, 5, 1987, Mix::Combined);
    assert!(battlegen::generate(&p, &ds, &map).unwrap().sides.iter().all(|sd| sd.air_support.is_empty()));
    let run = || {
        let mut sim = sim::Sim::new(&s, ds.clone(), map.clone()).unwrap();
        for _ in 0..(300 * sim::TICK_HZ) {
            sim.step();
        }
        sim.state_hash()
    };
    assert_eq!(run(), run());
}

/// TODO I6: a national doctrine pack from a mod (`data/mods/soviet-1985`) loads beside the
/// built-in ones and fields its own order of battle (T-64B and T-80B first in 1985).
#[test]
fn a_doctrine_pack_from_a_mod_fields_its_own_force() {
    let ds = DataSet::load(&root()).unwrap();
    let pack = ds.doctrine_pack("soviet-1985").expect("the mod's pack");
    assert_eq!(pack.fire_support.as_ref().unwrap().volleys, 5);
    assert!(ds.orbat("soviet-1985").is_some());
    let maps = maps(&ds);
    let (m, baked) = &maps[0];
    let mut p = params(m, BattleMission::Defend, 3, 1985, Mix::Tanks);
    p.enemy.doctrine = "soviet-1985".into();
    let s = battlegen::generate(&p, &ds, baked).unwrap();
    check(&s, &ds, baked);
    assert_eq!(s.sides[1].doctrine, "soviet-1985");
    let tanks: Vec<&str> = s.sides[1].units.iter().map(|u| u.vehicle.as_str()).filter(|v| v.starts_with('t')).collect();
    assert!(!tanks.is_empty() && tanks.iter().all(|v| *v == "t80b" || *v == "t64b"), "{tanks:?}");
}

/// TODO NAT6: the Russian and Chinese packs are the generic OPFOR with the differences their public
/// ATPs (7-100.1, 7-100.3) support, and keep everything else.
#[test]
fn national_doctrine_packs_differ_from_their_base_where_sourced() {
    let ds = DataSet::load(&root()).unwrap();
    let base = ds.doctrine_pack("generic-opfor").unwrap();
    let rus = ds.doctrine_pack("russian-army").unwrap();
    let chn = ds.doctrine_pack("chinese-army").unwrap();
    let volleys = |d: &sim_data::DoctrinePack| d.fire_support.as_ref().unwrap().volleys;
    let coa = |d: &sim_data::DoctrinePack| d.coa.clone().unwrap();
    assert_eq!((volleys(base), volleys(rus), volleys(chn)), (3, 5, 4));
    assert!(rus.spacing_m.get() > base.spacing_m.get());
    assert!(rus.assault.as_ref().unwrap().sync_timeout_s.get() < base.assault.as_ref().unwrap().sync_timeout_s.get());
    let (bd, rd) = (base.defence.as_ref().unwrap(), rus.defence.as_ref().unwrap());
    assert!(rd.displace_contact_range_m.get() > bd.displace_contact_range_m.get());
    assert!(rd.reserve_commit_losses.get() < bd.reserve_commit_losses.get());
    assert!(coa(chn).attack.envelop.get() > coa(base).attack.envelop.get());
    for d in [rus, chn] {
        assert!(coa(d).defend.in_depth.get() > coa(base).defend.in_depth.get());
        assert!(d.source.contains("ATP 7-100") && d.source.contains("generic-opfor"), "{}", d.source);
        // Unchanged where the ATPs say nothing different.
        assert_eq!(d.engagement_range_m.get(), base.engagement_range_m.get());
        assert_eq!(d.halt_on_contact, base.halt_on_contact);
    }
    assert_eq!(chn.spacing_m.get(), base.spacing_m.get());
}

/// National orders of battle (mods with `inherit.ron`): each keeps its base doctrine and fields
/// its own tanks in a year they are in service.
#[test]
fn national_packs_field_their_own_tanks() {
    let ds = DataSet::load(&root()).unwrap();
    let maps = maps(&ds);
    let (m, baked) = &maps[0];
    for (pack, base, year, tanks) in [
        ("german-army", "western-combined", 2005, &["leopard2a6"][..]),
        ("french-army", "western-combined", 1987, &["amx30b2"][..]),
        ("british-army", "western-combined", 2003, &["challenger2"][..]),
        ("chinese-army", "generic-opfor", 2015, &["type99a"][..]),
        ("israeli-army", "western-combined", 1995, &["merkava3"][..]),
        ("turkish-army", "western-combined", 2015, &["m60t"][..]),
        ("pakistani-army", "western-combined", 2010, &["al_khalid"][..]),
        ("iranian-army", "generic-opfor", 2000, &["zulfiqar1"][..]),
        // TODO NAT9: the older fleets fill the years before the national tanks.
        ("israeli-army", "western-combined", 1980, &["m60a3"][..]),
        ("chinese-army", "generic-opfor", 1986, &["type69_ii"][..]),
        ("pakistani-army", "western-combined", 1990, &["t80ud"][..]),
        ("pakistani-army", "western-combined", 1995, &["type85_iiap"][..]),
        ("iranian-army", "generic-opfor", 1982, &["t72a"][..]),
        ("british-army", "western-combined", 1984, &["chieftain"][..]),
        // TODO NAT10: batch B packs.
        ("german-army", "western-combined", 2020, &["leopard2a7"][..]),
        ("russian-army", "generic-opfor", 2021, &["t90m"][..]),
        ("korean-army", "western-combined", 2016, &["k2"][..]),
        ("japanese-army", "western-combined", 2015, &["type10"][..]),
        ("swedish-army", "western-combined", 2000, &["strv122"][..]),
        ("italian-army", "western-combined", 2000, &["ariete"][..]),
        ("polish-army", "western-combined", 2000, &["pt91"][..]),
        ("ukrainian-army", "generic-opfor", 2015, &["t84_oplot_m"][..]),
        ("indian-army", "generic-opfor", 2010, &["arjun"][..]),
        // TODO NAT4: the older fleets of the years before.
        ("german-army", "western-combined", 1980, &["leopard1a3"][..]),
        ("french-army", "western-combined", 1980, &["amx30b"][..]),
        ("british-army", "western-combined", 1980, &["chieftain_mk5"][..]),
        ("italian-army", "western-combined", 1982, &["leopard1a2_it"][..]),
        ("japanese-army", "western-combined", 1985, &["type74"][..]),
        ("korean-army", "western-combined", 1990, &["k1"][..]),
        ("chinese-army", "generic-opfor", 1990, &["type88b"][..]),
        ("israeli-army", "western-combined", 1982, &["magach6b"][..]),
    ] {
        let p = ds.doctrine_pack(pack).unwrap_or_else(|| panic!("{pack}"));
        let b = ds.doctrine_pack(base).unwrap();
        // TODO NAT6: the Russian and Chinese packs carry their own sourced doctrine.
        if !matches!(pack, "russian-army" | "chinese-army") {
            assert_eq!(p.spacing_m.get(), b.spacing_m.get(), "{pack} keeps {base}'s doctrine");
        }
        assert!(p.source.contains(base), "{pack}: {}", p.source);
        let mut prm = params(m, BattleMission::Defend, 3, year, Mix::Tanks);
        prm.enemy.doctrine = pack.into();
        let s = battlegen::generate(&prm, &ds, baked).unwrap_or_else(|e| panic!("{pack}: {e}"));
        check(&s, &ds, baked);
        let tank_ids: Vec<&str> = s.sides[1]
            .units
            .iter()
            .filter(|u| {
                u.squad.is_none() && ds.vehicle(&u.vehicle).is_some_and(|v| v.class == sim_data::VehicleClass::Mbt)
            })
            .map(|u| u.vehicle.as_str())
            .collect();
        assert!(!tank_ids.is_empty() && tank_ids.iter().all(|v| tanks.contains(v)), "{pack}: {tank_ids:?}");
    }
}

/// TODO NAT11: national packs carry their infantry in their own carriers.
#[test]
fn national_packs_field_their_own_carriers() {
    let ds = DataSet::load(&root()).unwrap();
    let maps = maps(&ds);
    let (m, baked) = &maps[0];
    for (pack, year, carriers) in [
        ("german-army", 2018, &["puma"][..]),
        ("german-army", 1995, &["marder1a3"][..]),
        ("french-army", 2010, &["vbci"][..]),
        ("british-army", 2000, &["warrior"][..]),
        ("chinese-army", 2015, &["zbd04a"][..]),
        ("israeli-army", 2012, &["namer"][..]),
        ("turkish-army", 2000, &["acv15"][..]),
        ("pakistani-army", 2005, &["m113a2"][..]),
    ] {
        let mut prm = params(m, BattleMission::Defend, 3, year, Mix::Mech);
        prm.enemy.doctrine = pack.into();
        let s = battlegen::generate(&prm, &ds, baked).unwrap_or_else(|e| panic!("{pack}: {e}"));
        check(&s, &ds, baked);
        let ids: Vec<&str> = s.sides[1]
            .units
            .iter()
            .filter(|u| u.squad.is_none() && ds.vehicle(&u.vehicle).is_some_and(|v| v.troops.is_some()))
            .map(|u| u.vehicle.as_str())
            .collect();
        assert!(!ids.is_empty() && ids.iter().all(|v| carriers.contains(v)), "{pack} {year}: {ids:?}");
    }
}

/// TODO NAT13: with AIR SUPPORT on, a national pack's helicopter team flies its own nation's type
/// for the year (a pack with none in service gets no helicopter), with a load for the year whose
/// rounds are all in service; the battle validates.
#[test]
fn national_packs_fly_their_own_helicopters() {
    let ds = DataSet::load(&root()).unwrap();
    let maps = maps(&ds);
    let (m, baked) = &maps[0];
    for (pack, year, helo) in [
        ("german-army", 1990, Some("pah1")),
        ("german-army", 2020, Some("tiger_uht")),
        ("german-army", 1979, None),
        ("french-army", 1990, Some("gazelle_hot")),
        ("french-army", 2020, Some("tiger_had")),
        ("british-army", 1990, Some("lynx_ah7")),
        ("british-army", 2010, Some("apache_ah1")),
        ("british-army", 2023, Some("ah64e_uk")),
        ("indian-army", 2015, Some("rudra")),
        ("indian-army", 2023, Some("prachand")),
        ("italian-army", 2000, Some("a129")),
        ("turkish-army", 2000, Some("ah1w")),
        ("turkish-army", 2018, Some("t129")),
        ("japanese-army", 2010, Some("ah1s")),
        ("swedish-army", 1990, Some("hkp9a")),
        ("swedish-army", 2005, None),
        ("chinese-army", 2007, Some("z9w")),
        ("chinese-army", 2015, Some("z10")),
        ("chinese-army", 1990, None),
        ("iranian-army", 1990, Some("ah1j")),
        ("russian-army", 2010, Some("mi28n")),
        ("ukrainian-army", 1995, Some("mi24p")),
    ] {
        let mut prm = params(m, BattleMission::Defend, 3, year, Mix::Tanks);
        prm.enemy.doctrine = pack.into();
        prm.enemy.air = true;
        let s = battlegen::generate(&prm, &ds, baked).unwrap_or_else(|e| panic!("{pack}: {e}"));
        check(&s, &ds, baked);
        let got = s.sides[1]
            .air_support
            .iter()
            .filter_map(|a| ds.aircraft(&a.aircraft))
            .find(|a| a.kind == sim_data::AirKind::Helicopter);
        assert_eq!(got.map(|a| a.id.as_str()), helo, "{pack} {year}");
        if let Some(a) = got {
            let load = a.load_for(None, year).unwrap_or_else(|| panic!("{pack} {year}: no load"));
            for l in &load.items {
                assert!(
                    ds.ammo(&l.ammo).unwrap().in_service.contains(year),
                    "{pack} {year}: {} out of service",
                    l.ammo
                );
            }
        }
    }
}

/// TODO NAT14: a national side facing enemy aircraft takes its own nation's air defence for the
/// year (vehicle or missile team).
#[test]
fn national_packs_field_their_own_air_defence() {
    let ds = DataSet::load(&root()).unwrap();
    let maps = maps(&ds);
    let (m, baked) = &maps[0];
    for (pack, year, ad) in [
        ("german-army", 1990, "gepard"),
        ("german-army", 2015, "manpads_b"),
        ("french-army", 1985, "roland_amx30"),
        ("french-army", 2000, "manpads_fr"),
        ("british-army", 1980, "manpads_uk"),
        ("british-army", 1987, "tracked_rapier"),
        ("british-army", 2005, "stormer_hvm"),
        ("italian-army", 2000, "sidam25"),
        ("japanese-army", 1990, "type87"),
        ("korean-army", 2005, "k30"),
        ("swedish-army", 1990, "manpads_se"),
        ("chinese-army", 1995, "manpads_cn"),
        ("chinese-army", 2010, "pgz95"),
        ("pakistani-army", 2000, "manpads_pk"),
        ("iranian-army", 2010, "manpads_ir"),
        ("polish-army", 2020, "manpads_pl"),
    ] {
        let mut prm = params(m, BattleMission::Defend, 3, year, Mix::Tanks);
        prm.enemy.doctrine = pack.into();
        prm.player.air = true;
        let s = battlegen::generate(&prm, &ds, baked).unwrap_or_else(|e| panic!("{pack} {year}: {e}"));
        check(&s, &ds, baked);
        let got: Vec<&str> = s.sides[1]
            .units
            .iter()
            .filter(|u| u.platoon.as_deref() == Some("AD"))
            .map(|u| u.squad.as_deref().unwrap_or(u.vehicle.as_str()))
            .collect();
        assert_eq!(got, [ad], "{pack} {year}");
    }
}

/// TODO NAT15: a national side's battery is its own nation's for the year.
#[test]
fn national_packs_fire_their_own_artillery() {
    let ds = DataSet::load(&root()).unwrap();
    let maps = maps(&ds);
    let (m, baked) = &maps[0];
    for (pack, year, battery) in [
        ("german-army", 1990, "m109a3g_btry"),
        ("german-army", 2010, "pzh2000_btry"),
        ("french-army", 1990, "auf1_btry"),
        ("french-army", 2015, "caesar_btry"),
        ("british-army", 2000, "as90_btry"),
        ("british-army", 2025, "archer_btry"),
        ("turkish-army", 2010, "firtina_btry"),
        ("korean-army", 2005, "k9_btry"),
        ("japanese-army", 1990, "type75_btry"),
        ("japanese-army", 2010, "type99_btry"),
        ("swedish-army", 2000, "fh77_btry"),
        ("swedish-army", 2020, "archer_btry"),
        ("chinese-army", 2015, "plz05_btry"),
        ("russian-army", 2000, "msta_btry"),
        ("polish-army", 1990, "dana_btry"),
        ("polish-army", 2020, "krab_btry"),
    ] {
        let mut prm = params(m, BattleMission::Defend, 3, year, Mix::Tanks);
        prm.enemy.doctrine = pack.into();
        let s = battlegen::generate(&prm, &ds, baked).unwrap_or_else(|e| panic!("{pack} {year}: {e}"));
        check(&s, &ds, baked);
        let got: Vec<&str> = s.sides[1].fire_support.iter().map(|b| b.battery.as_str()).collect();
        assert_eq!(got.first(), Some(&battery), "{pack} {year}: the brigade's battery first");
    }
}

/// TODO NAT20: the battalion's mortars join the side's fire support by year, behind its start
/// and closer than the brigade's battery.
#[test]
fn sides_bring_their_battalion_mortars() {
    let ds = DataSet::load(&root()).unwrap();
    let maps = maps(&ds);
    let (m, baked) = &maps[0];
    for (pack, year, mortars) in [
        ("western-combined", 1985, None),
        ("western-combined", 1988, Some("m252_sect")),
        ("western-combined", 2000, Some("m120_sect")),
        ("generic-opfor", 1980, None),
        ("generic-opfor", 1990, Some("2b11_btry")),
    ] {
        let mut prm = params(m, BattleMission::Defend, 3, year, Mix::Tanks);
        prm.enemy.doctrine = pack.into();
        let s = battlegen::generate(&prm, &ds, baked).unwrap_or_else(|e| panic!("{pack} {year}: {e}"));
        check(&s, &ds, baked);
        let fs = &s.sides[1].fire_support;
        let got = fs.iter().find(|b| b.callsign.starts_with("MORTARS")).map(|b| b.battery.as_str());
        assert_eq!(got, mortars, "{pack} {year}");
        if let (Some(arty), Some(mort)) = (fs.first(), fs.iter().find(|b| b.callsign.starts_with("MORTARS"))) {
            let obj = s.objectives[0].centre;
            let d = |p: [f64; 2]| (p[0] - obj[0]).hypot(p[1] - obj[1]);
            assert!(d(mort.position) < d(arty.position), "{pack} {year}: mortars forward of the guns");
        }
    }
}

/// TODO NAT16: a national side's jet pair is its own nation's type for the year; a Western pack with
/// no national type in service falls back on its base pack's A-10.
#[test]
fn national_packs_call_their_own_jets() {
    let ds = DataSet::load(&root()).unwrap();
    let maps = maps(&ds);
    let (m, baked) = &maps[0];
    for (pack, year, jet) in [
        ("german-army", 1990, Some("alphajet")),
        ("german-army", 2005, Some("a10a")),
        ("french-army", 1990, Some("jaguar_a")),
        ("british-army", 1985, Some("harrier_gr3")),
        ("british-army", 2000, Some("harrier_gr7")),
        ("italian-army", 2000, Some("amx")),
        ("israeli-army", 1979, Some("a4n")),
        ("israeli-army", 1995, Some("f16")),
        ("japanese-army", 1990, Some("f1_jp")),
        ("japanese-army", 2010, Some("f2_jp")),
        ("polish-army", 2000, Some("su22m4")),
        ("swedish-army", 1990, Some("aj37")),
        ("swedish-army", 2010, Some("jas39")),
        ("chinese-army", 1990, Some("q5")),
        ("chinese-army", 2020, None),
        ("indian-army", 1995, Some("mig27ml")),
        ("indian-army", 2022, Some("jaguar_is")),
        ("iranian-army", 1990, Some("f5e")),
        ("russian-army", 2015, Some("su25sm")),
    ] {
        let mut prm = params(m, BattleMission::Defend, 3, year, Mix::Tanks);
        prm.enemy.doctrine = pack.into();
        prm.enemy.air = true;
        let s = battlegen::generate(&prm, &ds, baked).unwrap_or_else(|e| panic!("{pack} {year}: {e}"));
        check(&s, &ds, baked);
        let got = s.sides[1]
            .air_support
            .iter()
            .filter_map(|a| ds.aircraft(&a.aircraft))
            .find(|a| a.kind == sim_data::AirKind::FixedWing)
            .map(|a| a.id.as_str());
        assert_eq!(got, jet, "{pack} {year}");
    }
}

/// TODO V1: a platoon short of its losses takes the field with fewer vehicles.
#[test]
fn a_platoon_count_fields_that_many_vehicles() {
    let ds = DataSet::load(&root()).unwrap();
    let maps = maps(&ds);
    let (m, baked) = &maps[0];
    let mut p = params(m, BattleMission::Defend, 2, 1987, Mix::Tanks);
    p.player.platoons[0].count = Some(2);
    p.player.platoons[1].count = Some(1);
    let s = battlegen::generate(&p, &ds, baked).unwrap();
    check(&s, &ds, baked);
    let vehicles = s.sides[0].units.iter().filter(|u| u.squad.is_none()).count();
    let full: usize = p.player.platoons[2..]
        .iter()
        .map(|pk| ds.orbat("western-combined").unwrap().template(&pk.template).unwrap().vehicles as usize)
        .sum();
    assert_eq!(vehicles, 2 + 1 + full);
}

/// TODO V1: a picked platoon's crew level goes onto the scenario by its placed callsign, and the
/// game gives that platoon's vehicles the level's variant (the others keep the data as written).
#[test]
fn a_platoon_crew_level_reaches_its_vehicles_only() {
    let ds = DataSet::load(&root()).unwrap();
    let maps = maps(&ds);
    let (m, baked) = &maps[0];
    let mut p = params(m, BattleMission::Defend, 2, 1987, Mix::Tanks);
    p.player.platoons[0].crew = Some("veteran".into());
    let s = battlegen::generate(&p, &ds, baked).unwrap();
    check(&s, &ds, baked);
    let first = s.sides[0].units[0].platoon.clone().unwrap();
    assert_eq!(s.sides[0].platoon_crew, vec![(first.clone(), "veteran".to_owned())]);
    let sim = sim::Sim::new(&s, std::sync::Arc::new(ds.clone()), std::sync::Arc::new(baked.clone())).unwrap();
    let pic = sim.perceived(sim::SideId(0));
    let mut seen = (0, 0);
    for u in pic.own.iter().filter(|u| u.squad.is_none()) {
        let pc = pic.platoon(u.platoon.unwrap()).unwrap().callsign.clone();
        let vet = u.vehicle_id.contains("crew-veteran");
        assert_eq!(vet, pc == first, "{} in {pc}: {}", u.callsign, u.vehicle_id);
        if vet { seen.0 += 1 } else { seen.1 += 1 }
    }
    assert!(seen.0 > 0 && seen.1 > 0, "{seen:?}");
}

/// TODO D13e (FM 3-34.2 (2000) ch. 2; FM 100-2-1 (1984) ch. 11): a side given engineers takes the
/// pack's engineer platoon (engineer squads in their carriers) and its breaching kits on the first
/// tank platoon, by year: in 1987 Blue gets the line charge, plough and roller, Red the KMT-6 and
/// KMT-7; in 1983 Blue's kits are not yet in service.
#[test]
fn engineers_bring_their_squads_and_the_breaching_kits() {
    let ds = DataSet::load(&root()).unwrap();
    let maps = maps(&ds);
    let (m, baked) = &maps[0];
    for (year, blue_kits) in [(1987, vec!["miclic_b", "plough_b", "roller_b"]), (1983, vec![])] {
        let mut p = params(m, BattleMission::Attack, 3, year, Mix::Combined);
        p.player.engineers = true;
        p.enemy.engineers = true;
        let s = battlegen::generate(&p, &ds, baked).unwrap();
        check(&s, &ds, baked);
        let kits = |side: usize| -> Vec<String> { s.sides[side].units.iter().filter_map(|u| u.kit.clone()).collect() };
        assert_eq!(kits(0), blue_kits, "{year}");
        let first_tank = s.sides[0].units.iter().find(|u| u.vehicle.starts_with("m1")).unwrap().platoon.clone();
        assert!(
            s.sides[0].units.iter().filter(|u| u.kit.is_some()).all(|u| u.platoon == first_tank),
            "on the first tank platoon"
        );
        assert_eq!(kits(1), vec!["plough_r", "roller_r"], "{year}");
        for (side, squad) in [(0, "engineer_squad_b"), (1, "engineer_squad_r")] {
            let n = s.sides[side].units.iter().filter(|u| u.squad.as_deref() == Some(squad)).count();
            assert_eq!(n, 2, "side {side} {year}: two engineer squads");
        }
    }
}
