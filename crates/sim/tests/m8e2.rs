//! M8e2: misidentification and fratricide (TODO E5), own-position lag (TODO E6); both are
//! realism options, off by default.

mod common;

use common::*;
use sim::view::WeaponsStatus;
use sim::{Addressee, Command, Event, SideId, Sim};

const BLUE: SideId = SideId(0);

/// Blue platoon 1 holds at the south; platoon 2 starts 3 km north and drives south towards it
/// (1987: voice position reports from the map, every ten minutes).
fn two_platoons(fratricide: bool, lag: bool) -> Sim {
    // Crews here allow no movement since the last report, so the test shows the mechanism
    // rather than the tuning (combat_id.ron drift_mps).
    let mut d = (*data()).clone();
    d.combat_id.drift_mps.value = 0.0;
    let ds = std::sync::Arc::new(d);
    let m = map(&ds, 1000, 1200, "grassland", |_, _| 0.0);
    let mut s = scenario(
        12 * 3600,
        vec![
            unit("1-1", "m1", [2000.0, 500.0], 0.0, Some("1")),
            unit("1-2", "m1", [2060.0, 500.0], 0.0, Some("1")),
            unit("2-1", "m1", [2000.0, 3800.0], 180.0, Some("2")),
            unit("2-2", "m1", [2060.0, 3800.0], 180.0, Some("2")),
        ],
        vec![],
    );
    s.date = (1987, 6, 1);
    s.realism.fratricide = fratricide;
    s.realism.position_lag = lag;
    let mut sim = Sim::new(&s, ds, m).unwrap();
    let p2 = sim.perceived(BLUE).platoons.iter().find(|p| p.callsign == "2").unwrap().id;
    sim.submit_immediate(
        BLUE,
        Command::PlatoonMove {
            platoon: p2,
            destination: [2000.0, 1700.0],
            via: vec![],
            formation: None,
            technique: sim_data::Technique::Traveling,
            speed_limit_mps: None,
        },
    );
    sim
}

fn fratricides(sim: &mut Sim, seconds: f64) -> usize {
    run(sim, seconds).iter().filter(|e| matches!(e, Event::Fratricide { .. })).count()
}

#[test]
fn without_the_option_own_vehicles_are_never_targets() {
    let mut sim = two_platoons(false, false);
    assert_eq!(fratricides(&mut sim, 400.0), 0);
    assert!(sim.perceived(BLUE).contacts.is_empty());
}

#[test]
fn a_friend_driving_out_of_where_it_was_reported_is_engaged_under_weapons_free() {
    let mut sim = two_platoons(true, false);
    let n = fratricides(&mut sim, 400.0);
    assert!(n > 0, "platoon 1 fires on the unreported platoon coming at it");
    assert!(!sim.perceived(BLUE).contacts.is_empty(), "and reports it as a contact");
}

#[test]
fn weapons_tight_holds_fire_until_identified_and_identified_friends_are_safe() {
    let mut sim = two_platoons(true, false);
    let p1 = sim.perceived(BLUE).platoons.iter().find(|p| p.callsign == "1").unwrap().id;
    sim.submit_immediate(BLUE, Command::WeaponsControl { to: Addressee::Platoon(p1), status: WeaponsStatus::Tight });
    assert_eq!(fratricides(&mut sim, 400.0), 0);
}

#[test]
fn position_lag_shows_own_units_where_they_last_reported() {
    let mut sim = two_platoons(false, true);
    let id = sim.perceived(BLUE).own.iter().find(|u| u.callsign == "2-1").unwrap().id;
    let start = sim.perceived(BLUE).unit(id).unwrap().pos;
    assert!(dist(start, [2000.0, 3800.0]) < 1.0, "exact at the start");
    run(&mut sim, 120.0);
    let shown = sim.perceived(BLUE).unit(id).unwrap().pos;
    let k = sim.truth().index_of(id).unwrap();
    let truth = sim.truth().transform[k].pos;
    assert!(dist(truth, start) > 300.0, "it has driven on");
    assert!(dist(shown, truth) > 300.0, "the picture still has it near its last report: {shown:?} vs {truth:?}");
}
