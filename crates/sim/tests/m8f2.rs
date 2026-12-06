//! M8f2 commander AI: adjusting fire from observed bursts (TODO F7).

mod common;

use common::*;
use sim::view::WeaponsStatus;
use sim::{Addressee, Command, SideId, Sim};
use sim_data::{AiPlan, AiTask, BatteryAssign, Mission};

const BLUE: SideId = SideId(0);
const RED: SideId = SideId(1);

#[test]
fn the_commander_adjusts_a_mission_from_the_bursts_it_sees() {
    let ds = data();
    let m = map(&ds, 1000, 1000, "cropland", |_, _| 0.0);
    // A Blue tank parked in the open 2.5 km from a Red platoon defending; Red has a battery.
    let blue = vec![unit("1-1", "m1a1", [2000.0, 1000.0], 0.0, Some("1"))];
    let red = vec![
        unit("211", "t72b", [1950.0, 3500.0], 180.0, Some("21")),
        unit("212", "t72b", [2050.0, 3500.0], 180.0, Some("21")),
    ];
    let mut sc = scenario(12 * 3600, blue, red);
    sc.sides[1].fire_support = vec![BatteryAssign {
        callsign: "ARTY 2".into(),
        battery: "sph152_btry".into(),
        position: [2000.0, 12000.0],
        he_rounds: None,
        smoke_rounds: None,
        resupplies: None,
    }];
    sc.sides[1].ai = Some(AiPlan {
        tasks: vec![AiTask {
            platoons: vec!["21".into()],
            mission: Mission::Defend {
                centre: [2000.0, 3500.0],
                radius_m: 150.0,
                facing_deg: 180.0,
                alternates: vec![],
                counterattack: None,
            },
            start_s: 0.0,
            release_on_contact: false,
            latest_s: None,
        }],
    });
    let mut sim = Sim::new(&sc, ds, m).unwrap();
    for (side, cs) in [(BLUE, "1"), (RED, "21")] {
        let p = sim.perceived(side).platoons.iter().find(|p| p.callsign == cs).unwrap().id;
        sim.submit_immediate(side, Command::WeaponsControl { to: Addressee::Platoon(p), status: WeaponsStatus::Hold });
    }
    run(&mut sim, 900.0);
    let log = sim.command_log();
    let calls = log.iter().filter(|c| c.side == RED && matches!(c.cmd, Command::CallForFire { .. })).count();
    let adjusts = log.iter().filter(|c| c.side == RED && matches!(c.cmd, Command::AdjustFire { .. })).count();
    assert!(calls >= 1, "Red called fire on the tank it sees");
    assert!(adjusts >= 1, "and adjusted from the bursts ({calls} calls)");
}
