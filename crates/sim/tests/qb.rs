//! Quick battle and workshop (plan QB-QUICK-BATTLE-WORKSHOP §7): a configured vehicle is an
//! ordinary vehicle to the sim.

mod common;

use common::*;
use sim::Sim;
use sim_data::VehicleConfig;

fn duel(blue: &str, red: &str, configs: Vec<VehicleConfig>) -> (u64, Vec<String>) {
    let ds = data();
    let m = map(&ds, 300, 1000, "cropland", |_, _| 0.0);
    let b = vec![unit("1-1", blue, [1500.0, 1000.0], 0.0, Some("1"))];
    let r = vec![unit("211", red, [1500.0, 2800.0], 180.0, Some("21"))];
    let mut sc = scenario(12 * 3600, b, r);
    sc.date = (1993, 6, 1);
    sc.configs = configs;
    let mut sim = Sim::new(&sc, ds, m).unwrap();
    let mut log = Vec::new();
    for _ in 0..(180 * sim::TICK_HZ) {
        for e in sim.step() {
            if let sim::Event::Hit { penetrated, kill, .. } = e {
                log.push(format!("{:.1} {penetrated} {kill:?}", sim.time_s()));
            }
        }
    }
    (sim.state_hash(), log)
}

/// A configuration that keeps every stock block plays exactly as the plain vehicle: same
/// hits at the same times, same state.
#[test]
fn a_stock_configuration_plays_exactly_as_the_plain_vehicle() {
    let plain = duel("bulwark_a1", "kurgan_b", vec![]);
    let cfgs = vec![VehicleConfig::stock("bulwark_a1", "S"), VehicleConfig::stock("kurgan_b", "S")];
    let configured = duel("bulwark_a1~S", "kurgan_b~S", cfgs);
    assert!(!plain.1.is_empty(), "they fight");
    assert_eq!(plain.1, configured.1);
    assert_eq!(plain.0, configured.0);
}

/// A configured vehicle carries its modules into the sim: the T-72B with Kontakt-5 class ERA
/// has the T-90A's tiles, plans on the T-72B's raster and is refused before its kit's date.
#[test]
fn modules_reach_the_sim_and_dates_hold() {
    let ds = data();
    let m = map(&ds, 300, 1000, "cropland", |_, _| 0.0);
    let k5 = VehicleConfig {
        name: "K5".into(),
        base: "kurgan_b".into(),
        modules: vec!["era_k5".into()],
        load: Vec::new(),
        what_if: false,
    };
    let b = vec![unit("1-1", "bulwark_a1", [1500.0, 1000.0], 0.0, Some("1"))];
    let r = vec![unit("211", "kurgan_b~K5", [1500.0, 2800.0], 180.0, Some("21"))];
    let mut sc = scenario(12 * 3600, b, r);
    sc.date = (1993, 6, 1);
    sc.configs = vec![k5];
    let sim = Sim::new(&sc, ds.clone(), m.clone()).unwrap();
    let v = sim.vehicle_defs().iter().find(|v| v.id == "kurgan_b~K5").unwrap();
    assert_eq!(
        v.armour.era.as_ref().unwrap().tiles,
        ds.vehicle("kurgan_c").unwrap().armour.era.as_ref().unwrap().tiles
    );
    sc.date = (1990, 6, 1);
    let e = Sim::new(&sc, ds, m).err().unwrap();
    assert!(e.contains("not in service in 1990"), "{e}");
}
