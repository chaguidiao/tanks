//! M8f2 commander AI: course-of-action choice (TODO F1) and the commander's plans (TODO F2).

mod common;

use ai::coa::{AttackInput, AttackMethod, DefendInput, DefendMethod};
use ai::picture::{Contact, ContactId, ContactKind, ContactLevel, EntityId, PerceivedWorld, SideId};
use ai::scheme::{AP_STEP, SBF_STEP};
use common::*;
use sim::{Command, Sim};
use sim_data::{AiPlan, AiTask, BattlePosition, Mission, ObjectiveDef};
use terrain::ground::Ground;

const BLUE: sim::SideId = sim::SideId(0);
const RED: sim::SideId = sim::SideId(1);

fn contact(id: u32, pos: [f64; 2]) -> Contact {
    Contact {
        id: ContactId(id),
        pos,
        level: ContactLevel::Recognised,
        kind: Some(ContactKind::Vehicle),
        type_name: None,
        first_report_s: 0.0,
        last_report_s: 0.0,
        reported_by: EntityId(0),
        destroyed: false,
        anti_armour: false,
    }
}

/// FM 3-90 ch. 3: with the frontal approach in the open and a ridge masking the right flank from
/// the objective, the commander envelops behind the ridge.
#[test]
fn an_exposed_frontal_approach_makes_the_attack_envelop_through_cover() {
    let ds = data();
    // 8 x 6 km; a 15 m ridge along x = 3.5 km from y = 1.7 to 5.2 km hides the west from the
    // objective at (4000, 1500).
    let m = map(&ds, 2000, 1500, "grassland", |x, y| {
        if (1700.0..5200.0).contains(&y) { 15.0 * (1.0 - ((x - 3500.0) / 120.0).powi(2)).max(0.0) } else { 0.0 }
    });
    let g = Ground::new(&m, &ds.terrain);
    let d = ds.doctrine_pack("generic-opfor").unwrap();
    let obj = ObjectiveDef { name: "OBJ".into(), centre: [4000.0, 1500.0], radius_m: 300.0 };
    let pic = PerceivedWorld::empty(SideId(1));
    let inp = AttackInput {
        g: &g,
        pic: &pic,
        d,
        coa: d.coa.as_ref().unwrap(),
        lead: [4000.0, 5800.0],
        axis: &[[4000.0, 5500.0]],
        obj: &obj,
        platoons: 3,
        own: 12,
        class: Some("t72b"),
    };
    let opts = ai::coa::attack_options(&inp);
    let of = |m: AttackMethod| opts.iter().find(|o| o.method == m).unwrap();
    assert_eq!(opts[0].method, AttackMethod::EnvelopRight, "{opts:#?}");
    assert!(of(AttackMethod::Frontal).features.exposure > of(AttackMethod::EnvelopRight).features.exposure + 0.3);
    assert!(opts[0].sbf.is_some(), "three platoons leave one in support by fire");
    assert!(opts.iter().all(|o| o.method != AttackMethod::Bypass), "nothing to bypass");
}

/// FM 3-90 ch. 6: a defender outnumbered on a forward slope takes the reverse slope; with nothing
/// known of the enemy he stays forward with the long field of fire.
#[test]
fn an_outnumbered_defender_takes_the_reverse_slope() {
    let ds = data();
    // A crest along y = 2000 m, 25 m high, falling away north (the enemy side) and south.
    let m = map(&ds, 1000, 1500, "grassland", |_, y| 25.0 * (1.0 - ((y - 2000.0) / 700.0).powi(2)).max(0.0));
    let g = Ground::new(&m, &ds.terrain);
    let d = ds.doctrine_pack("western-combined").unwrap();
    let bp = BattlePosition { centre: [2000.0, 2200.0], radius_m: 200.0, facing_deg: 0.0 };
    let mut pic = PerceivedWorld::empty(SideId(0));
    let inp = |pic: &PerceivedWorld| {
        ai::coa::defend_options(&DefendInput {
            g: &g,
            pic,
            coa: d.coa.as_ref().unwrap(),
            bp: &bp,
            alternates: &[],
            platoons: 1,
            own: 4,
        })
    };
    let calm = inp(&pic);
    assert_eq!(calm[0].method, DefendMethod::Forward, "{calm:#?}");
    let rev = calm.iter().find(|o| o.method == DefendMethod::ReverseSlope).expect("a reverse slope exists");
    assert!(rev.primary.centre[1] < 2000.0, "behind the crest: {:?}", rev.primary.centre);
    assert!(rev.features.far_view < calm[0].features.far_view);
    pic.contacts = (0..12).map(|k| contact(k, [1500.0 + 80.0 * k as f64, 5000.0])).collect();
    let pressed = inp(&pic);
    assert_eq!(pressed[0].method, DefendMethod::ReverseSlope, "{pressed:#?}");
}

/// TODO D10 (FM 90-7 ch. 1: obstacles are covered by observed fire): an own minefield on the far
/// slope, seen from the forward slope and not from behind the crest, counts for the forward
/// position.
#[test]
fn a_defender_prefers_the_position_that_watches_its_own_obstacle() {
    let ds = data();
    let m = map(&ds, 1000, 1500, "grassland", |_, y| 25.0 * (1.0 - ((y - 2000.0) / 700.0).powi(2)).max(0.0));
    let g = Ground::new(&m, &ds.terrain);
    let d = ds.doctrine_pack("western-combined").unwrap();
    let bp = BattlePosition { centre: [2000.0, 2200.0], radius_m: 200.0, facing_deg: 0.0 };
    let mut pic = PerceivedWorld::empty(SideId(0));
    pic.contacts = (0..12).map(|k| contact(k, [1500.0 + 80.0 * k as f64, 5000.0])).collect();
    let inp = |pic: &PerceivedWorld| {
        ai::coa::defend_options(&DefendInput {
            g: &g,
            pic,
            coa: d.coa.as_ref().unwrap(),
            bp: &bp,
            alternates: &[],
            platoons: 1,
            own: 4,
        })
    };
    let without = inp(&pic);
    pic.obstacles = vec![ai::picture::ObstacleView {
        id: 1,
        kind: "minefield".into(),
        name: "MINEFIELD".into(),
        points: vec![[1500.0, 2800.0], [2500.0, 2800.0]],
        width_m: 100.0,
        own: true,
        blocks: true,
        breachable: true,
        kit_breach: true,
        blade_breach: false,
        gap: false,
        hand_breach: true,
        lanes: Vec::new(),
    }];
    let with = inp(&pic);
    let of = |o: &[ai::coa::DefendCoa], m: DefendMethod| o.iter().find(|c| c.method == m).unwrap().clone();
    let (fw, rv) = (of(&with, DefendMethod::Forward), of(&with, DefendMethod::ReverseSlope));
    assert!(fw.features.obstacle_view > 0.9, "{fw:#?}");
    assert!(rv.features.obstacle_view < fw.features.obstacle_view - 0.5, "{rv:#?}");
    let gain = |m: DefendMethod| of(&with, m).utility - of(&without, m).utility;
    assert!(gain(DefendMethod::Forward) > gain(DefendMethod::ReverseSlope) + 0.2);
}

/// TODO F2: the commander's attack is a set of checkpoint plans: the assault platoons wait at
/// the assault position for the code word, one platoon goes into support by fire, and the
/// commander sends the word once they are in position.
#[test]
fn the_commander_attacks_with_plans_and_a_code_word() {
    let ds = data();
    let m = map(&ds, 500, 2000, "cropland", |_, _| 0.0);
    let blue = vec![unit("1-1", "m1a1", [1000.0, 300.0], 0.0, Some("1"))];
    let mut red = Vec::new();
    for (k, pl) in ["21", "22", "23"].iter().enumerate() {
        for i in 0..3 {
            let at = [700.0 + k as f64 * 300.0 + i as f64 * 60.0, 7200.0];
            red.push(unit(&format!("{pl}{}", i + 1), "t72b", at, 180.0, Some(pl)));
        }
    }
    let mut sc = scenario(10 * 3600, blue, red);
    sc.objectives = vec![ObjectiveDef { name: "OBJ".into(), centre: [1000.0, 1000.0], radius_m: 300.0 }];
    sc.sides[1].ai = Some(AiPlan {
        tasks: vec![AiTask {
            platoons: vec!["21".into(), "22".into(), "23".into()],
            mission: Mission::Attack { axis: vec![[1000.0, 6000.0]], objective: "OBJ".into() },
            start_s: 0.0,
            release_on_contact: false,
            latest_s: None,
        }],
    });
    let mut sim = Sim::new(&sc, ds, m).unwrap();
    // Blue holds its fire so that only arrival releases the assault.
    let p = sim.perceived(BLUE).platoons[0].id;
    sim.submit_immediate(
        BLUE,
        Command::WeaponsControl { to: sim::Addressee::Platoon(p), status: sim::view::WeaponsStatus::Hold },
    );
    run(&mut sim, 60.0);
    let pic = sim.perceived(RED);
    let plans: Vec<_> = pic.platoons.iter().filter_map(|v| v.plan.as_ref()).collect();
    assert_eq!(plans.len(), 3, "every platoon has a plan");
    assert_eq!(plans.iter().filter(|p| p.plan.index_of(SBF_STEP).is_some()).count(), 1, "one in support by fire");
    assert_eq!(plans.iter().filter(|p| p.plan.index_of(AP_STEP).is_some()).count(), 2);
    assert!(sim.commander_coas(RED)[0].is_some());
    let mut word = None;
    for _ in 0..1200 {
        run(&mut sim, 1.0);
        if sim.command_log().iter().any(|c| c.side == RED && matches!(c.cmd, Command::CodeWord { .. })) {
            word = Some(sim.time_s());
            break;
        }
    }
    assert!(word.is_some(), "the assault was released by code word");
    let ap: Vec<_> = sim
        .perceived(RED)
        .platoons
        .iter()
        .filter_map(|v| v.plan.as_ref())
        .filter(|p| p.plan.index_of(AP_STEP).is_some())
        .map(|p| p.passed.contains(&AP_STEP))
        .collect();
    run(&mut sim, 5.0);
    let gone = sim
        .perceived(RED)
        .platoons
        .iter()
        .filter_map(|v| v.plan.as_ref())
        .filter(|p| p.plan.index_of(AP_STEP).is_some())
        .all(|p| p.passed.contains(&AP_STEP) || p.cursor_id > AP_STEP);
    assert!(gone, "both assault platoons left the assault position on the word ({ap:?})");
}

/// TODO E7 (FM 3-98 ch. 4, actions on contact): a reconnaissance platoon that finds the enemy
/// reports a bypass round him and has the side's battery fire on him.
#[test]
fn reconnaissance_reports_a_bypass_and_calls_fire_on_its_contact() {
    let ds = data();
    let m = map(&ds, 1000, 2000, "cropland", |_, _| 0.0);
    let blue = vec![
        unit("1-1", "m1a1", [1900.0, 1000.0], 0.0, Some("1")),
        unit("1-2", "m1a1", [2000.0, 1000.0], 0.0, Some("1")),
    ];
    let red: Vec<_> = (0..2)
        .map(|i| unit(&format!("31{}", i + 1), "brdm2", [1900.0 + i as f64 * 80.0, 7300.0], 180.0, Some("31")))
        .collect();
    let mut sc = scenario(10 * 3600, blue, red);
    sc.sides[1].fire_support = vec![sim_data::BatteryAssign {
        callsign: "ARTY 2".into(),
        battery: "sph152_btry".into(),
        position: [2000.0, 14000.0],
        he_rounds: None,
        smoke_rounds: None,
        resupplies: None,
    }];
    sc.sides[1].ai = Some(AiPlan {
        tasks: vec![AiTask {
            platoons: vec!["31".into()],
            mission: Mission::Recon {
                axis: vec![[2000.0, 5500.0]],
                observe: BattlePosition { centre: [2000.0, 3200.0], radius_m: 120.0, facing_deg: 180.0 },
            },
            start_s: 0.0,
            release_on_contact: false,
            latest_s: None,
        }],
    });
    let mut sim = Sim::new(&sc, ds, m).unwrap();
    let p = sim.perceived(BLUE).platoons[0].id;
    sim.submit_immediate(
        BLUE,
        Command::WeaponsControl { to: sim::Addressee::Platoon(p), status: sim::view::WeaponsStatus::Hold },
    );
    let ev = run(&mut sim, 900.0);
    let bypass = ev.iter().find_map(|e| match e {
        sim::Event::PlatoonReport { report: sim::PlatoonReport::Bypass { enemy, via }, .. } => Some((*enemy, *via)),
        _ => None,
    });
    let (enemy, via) = bypass.expect("the recon reported a bypass");
    assert!(dist(enemy, [1950.0, 1000.0]) < 800.0, "enemy reported at Blue (with the report error): {enemy:?}");
    assert!(dist(via, enemy) > 1000.0, "the bypass passes him at a distance: {via:?}");
    let fire = sim.command_log().iter().find_map(|c| match c.cmd {
        Command::CallForFire { at, .. } if c.side == RED => Some(at),
        _ => None,
    });
    assert!(fire.is_some_and(|at| dist(at, enemy) < 800.0), "fire on the contact: {fire:?}");
}
