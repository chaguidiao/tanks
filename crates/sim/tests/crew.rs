//! Crew quality (TODO Q7; `data/combat/crew.ron`).

mod common;

use common::*;
use sim::{SideId, Sim};

/// A side's crew level makes its vehicles variants with the level's multipliers: a veteran
/// gunner lays faster and aims better, a green one the reverse; trained is the data as written.
#[test]
fn crew_levels_scale_laying_aim_and_sights() {
    let ds = data();
    let base = ds.vehicle("m1a1").unwrap().clone();
    for (level, faster) in [("veteran", true), ("green", false)] {
        let m = map(&ds, 100, 100, "grassland", |_, _| 0.0);
        let mut sc = scenario(
            36000,
            vec![unit("1-1", "m1a1", [200.0, 200.0], 0.0, None)],
            vec![unit("211", "t72b", [200.0, 350.0], 180.0, None)],
        );
        sc.sides[0].crew = Some(level.into());
        let sim = Sim::new(&sc, ds.clone(), m).unwrap();
        let own = &sim.perceived(SideId(0)).own[0];
        assert_eq!(own.vehicle_id, format!("m1a1~crew-{level}"));
        let v = sim.data().vehicle(&own.vehicle_id).unwrap();
        let l = ds.crew.level(level).unwrap();
        assert!((v.fire_control.lay_time_s.get() - base.fire_control.lay_time_s.get() * l.lay_time.get()).abs() < 1e-9);
        assert_eq!(v.fire_control.lay_time_s.get() < base.fire_control.lay_time_s.get(), faster);
        assert_eq!(v.fire_control.aim_error_mrad.get() < base.fire_control.aim_error_mrad.get(), faster);
        assert_eq!(v.sensors[0].cycles_per_mrad.get() > base.sensors[0].cycles_per_mrad.get(), faster);
        // Red, without a level, is the data as written.
        assert_eq!(sim.perceived(SideId(1)).own[0].vehicle_id, "t72b");
    }
    // An unknown level is refused.
    let m = map(&ds, 100, 100, "grassland", |_, _| 0.0);
    let mut sc = scenario(36000, vec![unit("1-1", "m1a1", [200.0, 200.0], 0.0, None)], vec![]);
    sc.sides[0].crew = Some("elite".into());
    assert!(Sim::new(&sc, ds.clone(), m).is_err());
}
