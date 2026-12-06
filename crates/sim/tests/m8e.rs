//! M8e: bursts by line of sight, jamming, code-word acknowledgement
//! (plan docs/plans/M8E-RECON-COMMS.md).

mod common;

use common::*;
use sim::{Command, Event, SideId, Sim};

const BLUE: SideId = SideId(0);

/// Blue observer at the south edge; a ridge 40 m high crosses the map at y = 2000-2200.
fn burst_scenario() -> Sim {
    let ds = data();
    let m = map(&ds, 1000, 1000, "grassland", |_, y| if (2000.0..2200.0).contains(&y) { 40.0 } else { 0.0 });
    let mut s = scenario(12 * 3600, vec![unit("1-1", "m1a1", [2000.0, 100.0], 0.0, Some("1"))], vec![]);
    s.sides[0].fire_support = vec![sim_data::BatteryAssign {
        callsign: "ARTY 1".into(),
        battery: "sph155_btry".into(),
        position: [2000.0, -9000.0],
        he_rounds: None,
        smoke_rounds: None,
        resupplies: None,
    }];
    Sim::new(&s, ds, m).unwrap()
}

#[test]
fn bursts_beyond_the_old_radius_are_seen_with_a_line_of_sight() {
    // TODO E2: 1.8 km out in the open is seen; 3 km out behind the ridge is not.
    for (at, seen) in [([2000.0, 1900.0], true), ([2000.0, 3100.0], false)] {
        let mut sim = burst_scenario();
        sim.submit(BLUE, Command::CallForFire { battery: 0, at, kind: sim::FireKind::He, volleys: 1 });
        let mut any = false;
        for _ in 0..(400 * sim::TICK_HZ) {
            sim.step();
            any |= !sim.perceived(BLUE).impacts.is_empty();
        }
        assert_eq!(any, seen, "burst at {at:?}");
    }
}

/// Blue platoon 1 (two tanks) 2 km from a Red R-330B, platoon 2 out of reach behind a ridge;
/// 1987, so Blue has single-channel radios.
fn jam_scenario(on_at_s: Option<f64>) -> Sim {
    let ds = data();
    let m = map(&ds, 1500, 1000, "grassland", |x, _| if (3000.0..3200.0).contains(&x) { 60.0 } else { 0.0 });
    let mut s = scenario(
        12 * 3600,
        vec![
            unit("1-1", "m1", [1000.0, 1000.0], 0.0, Some("1")),
            unit("1-2", "m1", [1050.0, 1000.0], 0.0, Some("1")),
            unit("2-1", "m1", [5000.0, 1000.0], 0.0, Some("2")),
        ],
        vec![],
    );
    s.date = (1987, 6, 1);
    s.sides[1].jammers = vec![sim_data::JammerAssign {
        class: "r330b".into(),
        callsign: "J1".into(),
        at: [1000.0, 3000.0],
        on_at_s,
        on_contact: false,
    }];
    Sim::new(&s, ds, m).unwrap()
}

fn plt(sim: &Sim, cs: &str) -> sim::view::PlatoonView {
    sim.perceived(BLUE).platoons.iter().find(|p| p.callsign == cs).unwrap().clone()
}

#[test]
fn a_jammed_platoon_reports_it_and_its_orders_arrive_late_but_arrive() {
    let mut sim = jam_scenario(Some(10.0));
    let ev = run(&mut sim, 30.0);
    let jam: Vec<_> = ev
        .iter()
        .filter_map(|e| match e {
            Event::PlatoonReport { platoon, report: sim::PlatoonReport::Jamming { bearing }, .. } => {
                Some((*platoon, *bearing))
            }
            _ => None,
        })
        .collect();
    let p1 = plt(&sim, "1");
    assert!(p1.jammed && !plt(&sim, "2").jammed, "platoon 2 is behind the ridge");
    assert_eq!(jam.len(), 1, "{jam:?}");
    // The jammer is due north of platoon 1.
    assert!(jam[0].1.abs() < 0.4, "bearing {}", jam[0].1);
    // Orders to the jammed platoon get through, after repeats.
    let mut late = Vec::new();
    for _ in 0..10 {
        let t0 = sim.time_s();
        sim.submit(BLUE, Command::Halt { to: sim::Addressee::Platoon(p1.id) });
        let mut says = 0;
        let mut got = None;
        for _ in 0..(600 * sim::TICK_HZ) {
            for e in sim.step() {
                match e {
                    Event::PlatoonReport { report: sim::PlatoonReport::SayAgain, .. } => says += 1,
                    Event::OrderReceived { .. } if got.is_none() => got = Some(sim.time_s() - t0),
                    _ => {}
                }
            }
            if got.is_some() {
                break;
            }
        }
        late.push((got.expect("the order arrives"), says));
    }
    assert!(late.iter().any(|&(_, n)| n > 0), "some orders needed repeats: {late:?}");
}

#[test]
fn a_jammed_platoon_misses_a_code_word_and_hears_it_when_it_is_sent_again() {
    let mut sim = jam_scenario(None);
    run(&mut sim, 2.0);
    let p1 = plt(&sim, "1").id;
    let p2 = plt(&sim, "2").id;
    // Send until platoon 1 misses one (it does with about 2/3 chance each time).
    let mut missed_once = false;
    for _ in 0..12 {
        sim.submit_immediate(BLUE, Command::CodeWord { word: 0 });
        run(&mut sim, 30.0);
        let cw = sim.perceived(BLUE).code_words.iter().find(|c| c.word == 0).unwrap().clone();
        assert!(cw.acked.contains(&p2) && !cw.missed.contains(&p2), "platoon 2 always hears it");
        assert_ne!(cw.acked.contains(&p1), cw.missed.contains(&p1), "heard and acknowledged, or missed");
        if cw.missed.contains(&p1) {
            missed_once = true;
        } else if missed_once {
            return; // missed, then heard on a resend
        }
    }
    panic!("platoon 1 never missed then heard the word (missed once: {missed_once})");
}

#[test]
fn without_jammers_every_platoon_acknowledges_and_nothing_is_repeated() {
    let ds = data();
    let m = map(&ds, 500, 500, "grassland", |_, _| 0.0);
    let s = scenario(
        12 * 3600,
        vec![unit("1-1", "m1a1", [500.0, 500.0], 0.0, Some("1")), unit("2-1", "m1a1", [900.0, 500.0], 0.0, Some("2"))],
        vec![],
    );
    let mut sim = Sim::new(&s, ds, m).unwrap();
    sim.submit_immediate(BLUE, Command::CodeWord { word: 3 });
    let ev = run(&mut sim, 20.0);
    let wilco = ev
        .iter()
        .filter(|e| matches!(e, Event::PlatoonReport { report: sim::PlatoonReport::Wilco { .. }, .. }))
        .count();
    assert_eq!(wilco, 2);
    let cw = &sim.perceived(BLUE).code_words[0];
    assert_eq!(cw.acked.len(), 2);
    assert!(cw.missed.is_empty());
}
