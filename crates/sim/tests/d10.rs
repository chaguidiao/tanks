//! TODO D10: the commander AI plans the breach (FM 3-34.2 SOSRA) of a known obstacle on its
//! approach, defenders fire on the enemy held at their obstacles first, and the quick-battle
//! generator prepares bridges on the attacker's route for demolition.

mod common;

use ai::picture::PlatoonId;
use ai::scheme::{BREACH_FAR_STEP, BREACH_NEAR_STEP};
use common::*;
use sim::{Event, FireReport, PlatoonReport, SideId, Sim};
use sim_data::{AiPlan, AiTask, BatteryAssign, Mission, ObjectiveDef, ObstacleDef, ScenarioDef};

const BLUE: SideId = SideId(0);
const OBJ: [f64; 2] = [1800.0, 4200.0];
/// The minefield runs across the whole map here, so there is no way round.
const FIELD_Y: f64 = 2800.0;

/// Blue: platoon 1 with a mine plough on 1-1, platoon 2 without, a 155 mm battery; an attack
/// north onto OBJ through a dense Red minefield. Red has no troops.
fn attack(plough: bool) -> ScenarioDef {
    let mut blue = Vec::new();
    for (k, pl) in ["1", "2"].iter().enumerate() {
        for i in 0..4 {
            let at = [1400.0 + k as f64 * 600.0 + i as f64 * 50.0, 300.0];
            blue.push(unit(&format!("{pl}-{}", i + 1), "m1a1", at, 0.0, Some(pl)));
        }
    }
    if plough {
        blue[0].kit = Some("plough_b".into());
    }
    let mut sc = scenario(10 * 3600, blue, vec![]);
    sc.objectives = vec![ObjectiveDef { name: "OBJ".into(), centre: OBJ, radius_m: 250.0 }];
    sc.sides[0].ai = Some(AiPlan {
        tasks: vec![AiTask {
            platoons: vec!["1".into(), "2".into()],
            mission: Mission::Attack { axis: vec![[1800.0, 1500.0]], objective: "OBJ".into() },
            start_s: 0.0,
            release_on_contact: false,
            latest_s: None,
        }],
    });
    sc.sides[0].fire_support = vec![BatteryAssign {
        callsign: "ARTY 1".into(),
        battery: "sph155_btry".into(),
        position: [1800.0, -2000.0],
        he_rounds: None,
        smoke_rounds: None,
        resupplies: None,
    }];
    sc.sides[1].obstacles = vec![ObstacleDef {
        kind: "minefield".into(),
        points: vec![[0.0, FIELD_Y], [3600.0, FIELD_Y]],
        width_m: None,
        height_m: None,
        mines: vec![("at_pressure".into(), 0.6), ("at_full_width".into(), 0.3)],
        reported: true,
    }];
    sc
}

fn platoon(sim: &Sim, cs: &str) -> PlatoonId {
    sim.perceived(BLUE).platoons.iter().find(|p| p.callsign == cs).unwrap().id
}

#[test]
fn the_commander_breaches_with_its_plough_platoon_and_the_other_follows_through_the_lane() {
    let ds = data();
    let m = map(&ds, 900, 1200, "cropland", |_, _| 0.0);
    let mut sim = Sim::new(&attack(true), ds, m).unwrap();
    let (p1, p2) = (platoon(&sim, "1"), platoon(&sim, "2"));
    let (mut waited, mut breach_plan, mut lane_open, mut smoke_at) = (false, false, false, None);
    for _ in 0..1800 {
        for e in run(&mut sim, 1.0) {
            match e {
                Event::PlatoonReport { platoon, report: PlatoonReport::LaneOpen { .. }, .. } if platoon == p1 => {
                    lane_open = true
                }
                Event::FireSupport { side: BLUE, at, report: FireReport::Accepted { .. }, .. }
                    if smoke_at.is_none() && at[1] > FIELD_Y =>
                {
                    smoke_at = Some(at)
                }
                _ => {}
            }
        }
        let pic = sim.perceived(BLUE);
        if let Some(pl) = pic.platoon(p1).and_then(|v| v.plan.as_ref()) {
            breach_plan |= pl.plan.index_of(BREACH_FAR_STEP).is_some();
        }
        if let Some(pl) = pic.platoon(p2).and_then(|v| v.plan.as_ref()) {
            // Platoon 2 overwatches the breach, waiting for platoon 1 to be through.
            waited |= pl.cursor_id == BREACH_NEAR_STEP && pl.waiting.is_some() && !lane_open;
        }
        let through = |p| {
            pic.platoon(p).is_some_and(|v| {
                v.members.iter().filter_map(|m| pic.unit(*m)).filter(|u| u.pos[1] > FIELD_Y + 100.0).count() >= 2
            })
        };
        if through(p1) && through(p2) {
            break;
        }
    }
    assert!(breach_plan, "the breach force has breach legs in its plan");
    assert!(waited, "the support force waited in overwatch short of the field");
    assert!(lane_open, "the plough platoon opened a lane");
    let smoke = smoke_at.expect("a mission was called beyond the point of breach");
    assert!((smoke[1] - FIELD_Y).abs() < 600.0, "obscuration beyond the breach: {smoke:?}");
    let pic = sim.perceived(BLUE);
    let beyond = pic.own.iter().filter(|u| u.pos[1] > FIELD_Y + 100.0).count();
    assert!(beyond >= 4, "both platoons are through the lane: {beyond}");
}

#[test]
fn without_a_breach_force_the_platoons_keep_their_drill() {
    let ds = data();
    let m = map(&ds, 900, 1200, "cropland", |_, _| 0.0);
    let mut sim = Sim::new(&attack(false), ds, m).unwrap();
    let p2 = platoon(&sim, "2");
    for _ in 0..600 {
        run(&mut sim, 1.0);
        let pl = sim.perceived(BLUE).platoon(p2).and_then(|v| v.plan.clone());
        assert!(pl.is_none_or(|p| p.plan.index_of(BREACH_NEAR_STEP).is_none()), "no breach planned without a plough");
    }
}

#[test]
fn a_defender_fires_first_on_the_enemy_held_at_its_obstacle() {
    // ATP 3-90.8 (2014) ch. 1: obstacles are integrated with fires. Blue tank A sits at Red's
    // minefield 1.5 km out; Blue tank B is nearer the Red tank (1 km) but away from the field.
    // Without the rule the nearest threat (B) would be fired on.
    let ds = data();
    let m = map(&ds, 900, 1200, "cropland", |_, _| 0.0);
    let red_tank = [1000.0, 3000.0];
    let (a, b) = ([1000.0, 1430.0], [1800.0, 2400.0]);
    let mut sc = scenario(
        10 * 3600,
        vec![unit("A", "m1a1", a, 0.0, Some("1")), unit("B", "m1a1", b, 0.0, Some("2"))],
        vec![unit("211", "t72b", red_tank, 180.0, Some("21"))],
    );
    sc.sides[1].ai = Some(AiPlan { tasks: vec![] });
    sc.sides[1].fire_support = vec![BatteryAssign {
        callsign: "ARTY 2".into(),
        battery: "sph152_btry".into(),
        position: [1000.0, 4600.0],
        he_rounds: None,
        smoke_rounds: None,
        resupplies: None,
    }];
    sc.sides[1].obstacles = vec![ObstacleDef {
        kind: "minefield".into(),
        points: vec![[0.0, 1500.0], [3600.0, 1500.0]],
        width_m: None,
        height_m: None,
        mines: vec![("at_pressure".into(), 0.6)],
        reported: false,
    }];
    let mut sim = Sim::new(&sc, ds, m).unwrap();
    for (side, k) in [(BLUE, 0), (BLUE, 1), (SideId(1), 2)] {
        let id = sim.truth().id[k];
        sim.submit_immediate(
            side,
            sim::Command::WeaponsControl { to: sim::Addressee::Unit(id), status: sim::view::WeaponsStatus::Hold },
        );
    }
    let ev = run(&mut sim, 60.0);
    let first = ev
        .iter()
        .find_map(|e| match e {
            Event::FireSupport { side: SideId(1), at, report: FireReport::Accepted { .. }, .. } => Some(*at),
            _ => None,
        })
        .expect("Red calls a mission");
    assert!(dist(first, a) < 100.0, "first mission at {first:?}: on A at the minefield {a:?}, not B {b:?}");
}
