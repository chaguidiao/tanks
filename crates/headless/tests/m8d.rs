//! M8d exit (plan docs/plans/M8D-ENGINEERS.md §8 #9): in `m8d-deliberate-breach` Blue attacks the
//! uplands village through a minefield and wire belt that recce has reported (TODO D10:
//! `reported`, so Blue's commander plans the breach from the start). Played by both commander
//! AIs, Blue wins with its plough and roller platoons (seed 1: the defence is destroyed from the
//! near side before a lane is needed); without the kits, into an unreported belt, nobody can open
//! a lane and the attack stalls at it with NO BYPASS (the batch over seeds 1-8 is in DESIGN.md
//! §13.1).

use std::path::PathBuf;
use std::sync::Arc;

use sim::{Event, PlatoonReport, SideId, Sim};
use sim_data::{DataSet, ScenarioDef};

/// Play to the end: the winner and Blue's reports.
fn play(sc: &ScenarioDef, ds: &Arc<DataSet>, dir: &std::path::Path) -> (Option<SideId>, Vec<PlatoonReport>) {
    let m = Arc::new(terragen::workflow::ensure_map(dir, ds, &sc.map, |_| {}).expect("map"));
    let mut sim = Sim::new(sc, ds.clone(), m).expect("sim");
    sim.set_ai_enabled(SideId(0), true);
    let limit = sc.victory.as_ref().unwrap().time_limit_s + 60.0;
    let (mut winner, mut reports) = (None, Vec::new());
    for _ in 0..(limit * sim::TICK_HZ as f64) as u64 {
        for e in sim.step() {
            match e {
                Event::ScenarioEnd { winner: w, .. } => winner = Some(w),
                Event::PlatoonReport { side: SideId(0), report, .. } => reports.push(report),
                _ => {}
            }
        }
        if sim.ended() {
            break;
        }
    }
    (winner.expect("the scenario ended"), reports)
}

#[test]
fn the_plough_and_roller_platoons_breach_the_belt_and_win() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let ds = Arc::new(DataSet::load(&dir).expect("data"));
    let mut sc = DataSet::load_scenario(&dir, "m8d-deliberate-breach").expect("scenario");
    sc.seed = 1;
    let (winner, reports) = play(&sc, &ds, &dir);
    assert!(!reports.contains(&PlatoonReport::NoBypass), "the breach force does not stall: {reports:?}");
    assert_eq!(winner, Some(SideId(0)), "Blue wins: {reports:?}");

    // The same attack without the kits into a belt nobody has reported (the M8d exit as first
    // built): the platoons find it by mine strikes, cannot open a lane and have no acceptable
    // bypass, so the attack stalls at the belt and Red holds. (With the belt reported and no
    // kits, the attack halts short of it and seed 1 is won by fire from the near side.)
    for u in &mut sc.sides[0].units {
        u.kit = None;
    }
    for o in &mut sc.sides[1].obstacles {
        o.reported = false;
    }
    let (winner, reports) = play(&sc, &ds, &dir);
    assert!(!reports.iter().any(|r| matches!(r, PlatoonReport::LaneOpen { .. })));
    assert!(reports.contains(&PlatoonReport::NoBypass), "{reports:?}");
    assert_eq!(winner, Some(SideId(1)), "Red holds the village");
}
