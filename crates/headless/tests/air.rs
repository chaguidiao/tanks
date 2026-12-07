//! AIR exit (plan docs/plans/AIR-SUPPORT.md §11, slice 9): the two exit scenarios on `uplands`,
//! played by both commander AIs. `air-cas-attack`: the Blue commander asks for the A-10A pair on
//! the defended village, the battery marks it with smoke, the pass comes in after the response
//! time, the crews find targets on some seeds, and the Red ZSU-23-4 / Strela-10 shoot at the
//! jets. `air-helo-defence`: the Apache team, sent by the player to a battle position, hits from
//! stand-off; the Red Mi-24 pair comes in and is engaged by Blue's Stinger team or ground fire.
//! The batch over seeds 1-8 with and without air is in DESIGN.md §13.1.

use std::path::PathBuf;
use std::sync::Arc;

use sim::{AirReport, Event, SideId, Sim};
use sim_data::{DataSet, ScenarioDef};

struct Run {
    /// (time s, side, report)
    air: Vec<(f64, SideId, AirReport)>,
    /// Blue fire missions accepted, at these points.
    fires: Vec<[f64; 2]>,
    /// Blue CAS targets asked for.
    cas_targets: Vec<[f64; 2]>,
    /// Shots fired: (callsign of the shooter, range m, hit).
    fired_by: Vec<(String, f64, bool)>,
    /// Aircraft hit (callsigns).
    aircraft_hit: Vec<String>,
    hash: u64,
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

/// Play for `seconds`; `request` is sent by Blue at the start (the player's request).
fn play(sc: &ScenarioDef, ds: &Arc<DataSet>, seconds: f64, request: Option<sim::Command>) -> Run {
    let m = Arc::new(terragen::workflow::ensure_map(&dir(), ds, &sc.map, |_| {}).expect("map"));
    let mut sim = Sim::new(sc, ds.clone(), m).expect("sim");
    sim.set_ai_enabled(SideId(0), true);
    if let Some(c) = request {
        sim.submit(SideId(0), c);
    }
    let mut r = Run {
        air: Vec::new(),
        fires: Vec::new(),
        cas_targets: Vec::new(),
        fired_by: Vec::new(),
        aircraft_hit: Vec::new(),
        hash: 0,
    };
    for _ in 0..(seconds * sim::TICK_HZ as f64) as u64 {
        let t = sim.time_s();
        for e in sim.step() {
            let w = sim.truth();
            let k_of = |id: sim::EntityId| (0..w.len()).find(|&k| w.id[k] == id);
            match e {
                Event::Air { side, report, .. } => r.air.push((t, side, report)),
                Event::FireSupport { side: SideId(0), at, report: sim::FireReport::Accepted { .. }, .. } => {
                    r.fires.push(at)
                }
                Event::Fired { unit, range_m, hit, .. } => {
                    if let Some(k) = k_of(unit) {
                        r.fired_by.push((w.callsign[k].clone(), range_m, hit));
                    }
                }
                Event::Hit { unit, kill: Some(_), .. } => {
                    if let Some(k) = k_of(unit)
                        && w.aircraft(k)
                    {
                        r.aircraft_hit.push(w.callsign[k].clone());
                    }
                }
                _ => {}
            }
        }
        for a in &sim.perceived(SideId(0)).air {
            if let Some(sim::view::AirRequest::Cas { target, .. }) = a.task
                && !r.cas_targets.contains(&target)
            {
                r.cas_targets.push(target);
            }
        }
        if sim.ended() {
            break;
        }
    }
    r.hash = sim.state_hash();
    r
}

#[test]
fn cas_in_the_attack_arrives_marks_and_meets_air_defence() {
    let ds = Arc::new(DataSet::load(&dir()).expect("data"));
    let base = DataSet::load_scenario(&dir(), "air-cas-attack").expect("scenario");
    let response = base.sides[0].air_support[0].response_s.expect("response");
    let (mut tally, mut ad_fired) = (0, 0);
    for seed in 1..=4 {
        let mut sc = base.clone();
        sc.seed = seed;
        let r = play(&sc, &ds, 1300.0, None);
        let blue: Vec<_> = r.air.iter().filter(|a| a.1 == SideId(0)).collect();
        let accepted = blue.iter().find(|a| matches!(a.2, AirReport::Accepted { .. })).expect("CAS requested").0;
        let first_in = blue.iter().find(|a| matches!(a.2, AirReport::In { .. })).expect("a pass").0;
        // The pass comes after the response time plus the run from the IP (about a minute).
        assert!(first_in >= accepted + response - 1.0 && first_in <= accepted + response + 120.0, "seed {seed}");
        tally += blue.iter().filter(|a| matches!(a.2, AirReport::Tally { .. })).count();
        ad_fired += r.fired_by.iter().filter(|c| c.0 == "281" || c.0 == "282").count();
    }
    assert!(tally >= 1, "the flight acquired a target on some seed");
    assert!(ad_fired >= 1, "the Red air defence engaged the jets");
}

#[test]
fn the_cas_battery_marks_the_target_with_smoke() {
    let ds = Arc::new(DataSet::load(&dir()).expect("data"));
    let mut sc = DataSet::load_scenario(&dir(), "air-cas-attack").expect("scenario");
    sc.seed = 1;
    // The battery holds no HE: every mission it fires is a mark.
    sc.sides[0].fire_support[0].he_rounds = Some(0);
    let r = play(&sc, &ds, 800.0, None);
    assert!(
        r.fires.iter().any(|f| r.cas_targets.contains(f)),
        "a smoke marking round on the CAS target: {:?} {:?}",
        r.fires,
        r.cas_targets
    );
    let again = play(&sc, &ds, 800.0, None);
    assert_eq!(r.hash, again.hash, "deterministic");
}

#[test]
fn attack_helicopters_in_the_defence_fight_from_their_battle_position() {
    let ds = Arc::new(DataSet::load(&dir()).expect("data"));
    let mut sc = DataSet::load_scenario(&dir(), "air-helo-defence").expect("scenario");
    sc.seed = 1;
    // The player sends the team at once onto an engagement area on Red's approach, with a battle
    // position behind the village that overlooks it.
    let ea =
        sim::view::AirRequest::AttackByFire { centre: [4800.0, 4400.0], radius_m: 500.0, bp: Some([3600.0, 3200.0]) };
    let r = play(&sc, &ds, 2400.0, Some(sim::Command::RequestAir { asset: 0, request: ea }));
    let blue: Vec<_> = r.air.iter().filter(|a| a.1 == SideId(0)).map(|a| &a.2).collect();
    assert!(blue.iter().any(|a| matches!(a, AirReport::Accepted { .. })), "{blue:?}");
    assert!(blue.contains(&&AirReport::OnStation), "the team occupied its battle position: {blue:?}");
    // Hits from stand-off: beyond the reach of the T-72's gun fire control (2 km).
    let standoff = r.fired_by.iter().filter(|f| f.0.starts_with("SABRE") && f.2 && f.1 > 2000.0).count();
    assert!(
        standoff >= 1,
        "the Apaches hit from stand-off: {:?}",
        r.fired_by.iter().filter(|f| f.0.starts_with("SABRE")).collect::<Vec<_>>()
    );
    let red: Vec<_> = r.air.iter().filter(|a| a.1 == SideId(1)).map(|a| &a.2).collect();
    assert!(red.contains(&&AirReport::OnStation), "the Mi-24 pair came in: {red:?}");
    // The Stinger team or ground fire engages helicopters that show themselves; since TODO AS9
    // the Red commander gives its Mi-24s a battle position at stand-off (3 km), so they may fire
    // from beyond the Stinger and the guns instead.
    let stinger = r.fired_by.iter().filter(|f| f.0 == "AD 1").count();
    let hind_standoff = r.fired_by.iter().filter(|f| f.0.starts_with("HIND") && f.1 > 2500.0).count();
    assert!(
        stinger >= 1 || hind_standoff >= 1 || r.aircraft_hit.iter().any(|c| c.starts_with("HIND")),
        "{:?} {:?}",
        r.aircraft_hit,
        r.fired_by.iter().filter(|f| f.0.starts_with("HIND")).collect::<Vec<_>>()
    );
}
