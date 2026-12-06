//! Electronic warfare and fire-support fratricide (TODO E9, E10 sim parts): direction finding
//! on emitters, jammers silenced by artillery, own bursts on own units counted.

mod common;

use common::*;
use sim::view::ContactKind;
use sim::{Command, Event, SideId, Sim};

const BLUE: SideId = SideId(0);
const RED: SideId = SideId(1);

/// Blue M1A1 platoon (two tanks) at the south, a Blue 155 mm battery off the map; Red has
/// nothing but `red`.
fn with_battery(red: Vec<sim_data::UnitDef>, date: (i32, u8, u8), seed: u64) -> Sim {
    let ds = data();
    let m = map(&ds, 1000, 1000, "grassland", |_, _| 0.0);
    let mut s = scenario(
        12 * 3600,
        vec![
            unit("1-1", "m1a1", [2000.0, 1000.0], 0.0, Some("1")),
            unit("1-2", "m1a1", [2060.0, 1000.0], 0.0, Some("1")),
        ],
        red,
    );
    s.date = date;
    s.seed = seed;
    s.sides[0].fire_support = vec![sim_data::BatteryAssign {
        callsign: "ARTY 1".into(),
        battery: "sph155_btry".into(),
        position: [2000.0, -9000.0],
        he_rounds: None,
        smoke_rounds: None,
        resupplies: None,
    }];
    let mut sim = Sim::new(&s, ds, m).unwrap();
    sim.set_ai_enabled(RED, false);
    sim
}

#[test]
fn fire_called_onto_own_tanks_is_reported_as_fratricide() {
    // E10: a mission on a "contact" that is really an own platoon hurts it, and every own vehicle
    // damaged is a FiresFratricide event (the AAR shows it); fire on empty ground is not.
    let mut own = 0;
    let mut elsewhere = 0;
    for seed in 1..=4 {
        let mut sim = with_battery(vec![], (1990, 6, 1), seed);
        sim.submit(
            BLUE,
            Command::CallForFire { battery: 0, at: [2030.0, 1000.0], kind: sim::FireKind::He, volleys: 4 },
        );
        own += run(&mut sim, 300.0).iter().filter(|e| matches!(e, Event::FiresFratricide { side: BLUE, .. })).count();
        let mut sim = with_battery(vec![], (1990, 6, 1), seed);
        sim.submit(
            BLUE,
            Command::CallForFire { battery: 0, at: [2030.0, 3000.0], kind: sim::FireKind::He, volleys: 4 },
        );
        elsewhere += run(&mut sim, 300.0).iter().filter(|e| matches!(e, Event::FiresFratricide { .. })).count();
    }
    assert!(own > 0, "own tanks under own fire are counted");
    assert_eq!(elsewhere, 0);
}

/// Red R-330B jammer 4 km north of the Blue platoon (1987, single-channel radios); with `df`,
/// Blue has two direction finders 4 km apart, 3 km short of it.
fn df_scenario(df: bool) -> Sim {
    let ds = data();
    let m = map(&ds, 1500, 2500, "grassland", |_, _| 0.0);
    let mut s = scenario(
        12 * 3600,
        vec![unit("1-1", "m1", [3000.0, 3000.0], 0.0, Some("1")), unit("1-2", "m1", [3050.0, 3000.0], 0.0, Some("1"))],
        vec![unit("2-1", "t72a", [3000.0, 9500.0], 180.0, Some("2"))],
    );
    s.date = (1987, 6, 1);
    s.sides[1].jammers = vec![sim_data::JammerAssign {
        class: "r330b".into(),
        callsign: "J1".into(),
        at: [3000.0, 7000.0],
        on_at_s: None,
        on_contact: false,
    }];
    if df {
        s.sides[0].jammers = ["DF1", "DF2"]
            .iter()
            .zip([[1000.0, 4000.0], [5000.0, 4000.0]])
            .map(|(cs, at)| sim_data::JammerAssign {
                class: "vhf_df_r".into(),
                callsign: (*cs).into(),
                at,
                on_at_s: None,
                on_contact: false,
            })
            .collect();
        // Blue's own class in 1987 would be none; the Red-class station stands in for it.
    }
    s.sides[0].fire_support = vec![sim_data::BatteryAssign {
        callsign: "ARTY 1".into(),
        battery: "sph155_btry".into(),
        position: [3000.0, -6000.0],
        he_rounds: None,
        smoke_rounds: None,
        resupplies: None,
    }];
    let mut sim = Sim::new(&s, ds, m).unwrap();
    sim.set_ai_enabled(RED, false);
    sim.set_ai_enabled(BLUE, false);
    sim
}

#[test]
fn direction_finders_fix_a_jammer_which_artillery_can_silence() {
    // E9: two stations' bearings cross on the jammer on the air; the fix is an emitter contact
    // within a few hundred metres (3.5 deg at 3.6 km, crossing at 67 deg), and missions fired at
    // the fix knock it out, which ends the jamming. Without stations there is no fix.
    let mut sim = df_scenario(false);
    run(&mut sim, 60.0);
    assert!(!sim.perceived(BLUE).contacts.iter().any(|c| c.kind == Some(ContactKind::Emitter)));

    let mut sim = df_scenario(true);
    run(&mut sim, 60.0);
    let fix = sim
        .perceived(BLUE)
        .contacts
        .iter()
        .find(|c| c.kind == Some(ContactKind::Emitter))
        .map(|c| c.pos)
        .expect("the jammer is fixed");
    let err = dist(fix, [3000.0, 7000.0]);
    assert!(err < 800.0, "fix {fix:?} is {err:.0} m off");
    // Missions at the latest fix until the jammer is knocked out (each fix has its own error).
    let mut silenced = false;
    for _ in 0..10 {
        let at = sim
            .perceived(BLUE)
            .contacts
            .iter()
            .find(|c| c.kind == Some(ContactKind::Emitter))
            .map(|c| c.pos)
            .unwrap_or(fix);
        sim.submit(BLUE, Command::CallForFire { battery: 0, at, kind: sim::FireKind::He, volleys: 3 });
        if run(&mut sim, 150.0).iter().any(|e| matches!(e, Event::JammerSilenced { .. })) {
            silenced = true;
            break;
        }
    }
    assert!(silenced, "fire on the jammer's position silences it");
    let jammed = run(&mut sim, 60.0)
        .iter()
        .any(|e| matches!(e, Event::PlatoonReport { report: sim::PlatoonReport::Jamming { .. }, .. }));
    assert!(!jammed, "no jamming once it is silenced");
}

#[test]
fn a_platoon_on_the_air_is_fixed_by_enemy_direction_finders() {
    // E9: the Blue platoon's reports on the net (contact, jamming) give Red's stations bearings;
    // its headquarters shows as an emitter contact near where it is.
    let ds = data();
    let m = map(&ds, 1500, 2500, "grassland", |_, _| 0.0);
    let mut s = scenario(
        12 * 3600,
        vec![unit("1-1", "m1", [3000.0, 3000.0], 0.0, Some("1")), unit("1-2", "m1", [3050.0, 3000.0], 0.0, Some("1"))],
        vec![unit("2-1", "t72a", [3000.0, 5000.0], 180.0, Some("2"))],
    );
    s.date = (1987, 6, 1);
    s.sides[1].jammers = [("DF1", [1000.0, 9000.0]), ("DF2", [5000.0, 9000.0])]
        .iter()
        .map(|(cs, at)| sim_data::JammerAssign {
            class: "vhf_df_r".into(),
            callsign: (*cs).into(),
            at: *at,
            on_at_s: None,
            on_contact: false,
        })
        .collect();
    let mut sim = Sim::new(&s, ds, m).unwrap();
    sim.set_ai_enabled(RED, false);
    run(&mut sim, 120.0);
    let fixes: Vec<_> =
        sim.perceived(RED).contacts.iter().filter(|c| c.kind == Some(ContactKind::Emitter)).map(|c| c.pos).collect();
    assert!(!fixes.is_empty(), "the platoon's traffic is fixed");
    assert!(fixes.iter().all(|&p| dist(p, [3025.0, 3000.0]) < 1500.0), "near the platoon: {fixes:?}");
}
