//! M8h1b towns in play (plan `docs/plans/M8H1B-TOWNS.md` §5), on the `town` map of the
//! `m8h-town` scenario: tank platoons route round the town unless told BUILT-UP ENTER, a column
//! sent through it gets across (Z4 re-check), and a slab block takes at most four squads.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sim::view::{BuiltUp, PlatoonId};
use sim::{Addressee, Command, SideId, Sim};
use sim_data::{BuildingClass, DataSet, Formation, ScenarioDef, Technique, UnitDef};

const BLUE: SideId = SideId(0);
/// Two points beyond the town (its square is at 4200, 3400), south and north of it.
const SOUTH: [f64; 2] = [4200.0, 2500.0];
const NORTH: [f64; 2] = [4200.0, 4400.0];

fn data() -> (PathBuf, Arc<DataSet>) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let ds = DataSet::load(&dir).expect("data");
    (dir, Arc::new(ds))
}

fn map(dir: &Path, ds: &DataSet) -> Arc<terrain::BakedMap> {
    let sc = DataSet::load_scenario(dir, "m8h-town").expect("scenario");
    Arc::new(terragen::workflow::ensure_map(dir, ds, &sc.map, |_| {}).expect("map"))
}

fn unit(cs: &str, vehicle: &str, at: [f64; 2], heading_deg: f64, platoon: &str) -> UnitDef {
    UnitDef {
        callsign: cs.into(),
        vehicle: vehicle.into(),
        position: at,
        heading_deg,
        platoon: Some(platoon.into()),
        squad: None,
        mounted_in: None,
        cargo: None,
        ammo_fraction: None,
        fuel_fraction: None,
        kit: None,
    }
}

fn squad(cs: &str, at: [f64; 2], platoon: &str) -> UnitDef {
    UnitDef {
        callsign: cs.into(),
        vehicle: String::new(),
        position: at,
        heading_deg: 0.0,
        platoon: Some(platoon.into()),
        squad: Some("rifle_squad_b".into()),
        mounted_in: None,
        cargo: None,
        ammo_fraction: None,
        fuel_fraction: None,
        kit: None,
    }
}

/// The scenario with its units replaced: Blue `blue`, Red one tank far away, no AI tasks.
fn sim(dir: &Path, ds: &Arc<DataSet>, m: &Arc<terrain::BakedMap>, blue: Vec<UnitDef>) -> Sim {
    let mut sc: ScenarioDef = DataSet::load_scenario(dir, "m8h-town").expect("scenario");
    sc.victory = None;
    sc.sides[0].units = blue;
    sc.sides[0].ai = None;
    sc.sides[1].units = vec![unit("211", "t72b", [7600.0, 7600.0], 225.0, "21")];
    sc.sides[1].ai = None;
    let mut s = Sim::new(&sc, ds.clone(), m.clone()).expect("sim");
    s.set_ai_enabled(BLUE, false);
    s.set_ai_enabled(SideId(1), false);
    s
}

fn tanks(dir: &Path, ds: &Arc<DataSet>, m: &Arc<terrain::BakedMap>) -> Sim {
    let blue = (0..4)
        .map(|i| unit(&format!("1-{}", i + 1), "m1a1", [SOUTH[0] - 60.0 + 40.0 * i as f64, SOUTH[1]], 0.0, "1"))
        .collect();
    sim(dir, ds, m, blue)
}

fn platoon(sim: &Sim, cs: &str) -> PlatoonId {
    sim.perceived(BLUE).platoons.iter().find(|p| p.callsign == cs).expect(cs).id
}

fn move_north(sim: &mut Sim, formation: Option<Formation>) {
    let p = platoon(sim, "1");
    sim.submit_immediate(
        BLUE,
        Command::PlatoonMove {
            platoon: p,
            destination: NORTH,
            via: vec![],
            formation,
            technique: Technique::Traveling,
            speed_limit_mps: None,
        },
    );
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn run(sim: &mut Sim, s: f64) {
    for _ in 0..(s * sim::TICK_HZ as f64) as u64 {
        sim.step();
    }
}

/// Length of the planned route on built-up ground (`sim::builtup::mask`: built-up land cover
/// and 30 m round buildings, the doctrine margin), sampled every 4 m.
fn route_in_town(sim: &mut Sim, m: &terrain::BakedMap, ds: &DataSet) -> f64 {
    run(sim, 3.0);
    let v = sim.perceived(BLUE);
    let r = &v.platoon(platoon(sim, "1")).unwrap().route;
    assert!(!r.is_empty(), "a route is planned");
    let mask = sim::builtup::mask(m, &ds.terrain, 30.0);
    let cell = m.manifest.cell_size_m;
    let mut on = 0.0;
    for w in r.windows(2) {
        let n = (dist(w[0], w[1]) / 4.0).ceil().max(1.0) as usize;
        for k in 0..n {
            let t = (k as f64 + 0.5) / n as f64;
            let q = [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t];
            if mask.get((q[0] / cell) as usize, (q[1] / cell) as usize) {
                on += dist(w[0], w[1]) / n as f64;
            }
        }
    }
    on
}

#[test]
fn tanks_route_round_the_town_unless_told_to_enter() {
    let (dir, ds) = data();
    let m = map(&dir, &ds);
    let mut s = tanks(&dir, &ds, &m);
    move_north(&mut s, None);
    let round = route_in_town(&mut s, &m, &ds);
    let mut s = tanks(&dir, &ds, &m);
    let p = platoon(&s, "1");
    s.submit_immediate(BLUE, Command::SetBuiltUp { platoon: p, built_up: BuiltUp::Enter });
    move_north(&mut s, None);
    let through = route_in_town(&mut s, &m, &ds);
    println!("route on built-up ground: default {round:.0} m, ENTER {through:.0} m");
    assert!(round < 50.0, "by default the route keeps off built-up ground ({round:.0} m on it)");
    assert!(through > 300.0, "BUILT-UP ENTER drives through the town ({through:.0} m on built-up ground)");
}

#[test]
fn column_and_wedge_get_through_the_town() {
    // Z4 re-check on a town: BUILT-UP ENTER, south edge to north edge (1.9 km, 1.2 km of it in
    // the town). Formations follow the route by arc length (H10), so a wedge folds into the
    // street rather than re-planning trailing slots.
    let (dir, ds) = data();
    let m = map(&dir, &ds);
    for formation in [Formation::Column, Formation::Wedge] {
        let mut s = tanks(&dir, &ds, &m);
        let p = platoon(&s, "1");
        s.submit_immediate(BLUE, Command::SetBuiltUp { platoon: p, built_up: BuiltUp::Enter });
        move_north(&mut s, Some(formation));
        let members: Vec<usize> = (0..s.truth().len()).filter(|&k| s.truth().side[k] == BLUE).collect();
        let mut arrived = None;
        for t in 0..900 {
            run(&mut s, 1.0);
            // The tail stays its spacing behind the leader: arrived when the leader is in.
            if members.iter().any(|&k| dist(s.truth().transform[k].pos, NORTH) < 50.0)
                && s.perceived(BLUE).platoon(p).is_some_and(|v| v.route.is_empty())
            {
                arrived = Some(t + 1);
                break;
            }
        }
        println!("{formation:?} through the town: {arrived:?} s");
        assert!(arrived.is_some_and(|t| t < 600), "{formation:?} crosses the town in under 10 minutes ({arrived:?} s)");
    }
}

#[test]
fn a_slab_block_takes_at_most_four_squads() {
    let (dir, ds) = data();
    let m = map(&dir, &ds);
    let slab = m
        .buildings
        .iter()
        .filter(|b| b.class == BuildingClass::Concrete && !b.entrances.is_empty())
        .max_by(|a, b| a.footprint_m2.total_cmp(&b.footprint_m2))
        .expect("a slab block");
    assert!(slab.footprint_m2 > 500.0, "a large slab ({} m²)", slab.footprint_m2);
    // Five squads 15 m outside the slab's first entrance.
    let (e, c) = (slab.entrances[0], slab.centroid);
    let (dx, dy) = ((e[0] - c[0]) as f64, (e[1] - c[1]) as f64);
    let l = (dx * dx + dy * dy).sqrt();
    let out = [e[0] as f64 + dx / l * 15.0, e[1] as f64 + dy / l * 15.0];
    let blue = (0..5).map(|i| squad(&format!("1-{}", i + 1), [out[0] + 3.0 * i as f64, out[1]], "1-D")).collect();
    let mut s = sim(&dir, &ds, &m, blue);
    let p = platoon(&s, "1-D");
    s.submit_immediate(BLUE, Command::OccupyBuilding { to: Addressee::Platoon(p), building: slab.id });
    run(&mut s, 600.0);
    let w = s.truth();
    let inside = (0..w.len()).filter(|&k| w.squad[k].as_ref().is_some_and(|q| q.in_building == Some(slab.id))).count();
    assert_eq!(inside, 4, "the slab holds four squads, not the 36 its floor area would");
}

/// TODO B37, F12: Red's commander attack on the town with its BMPs and tanks, unopposed (Blue
/// keeps one tank far away and holds fire). The squads get a block-by-block clearing plan across
/// the town, the tanks a column plan from intersection to intersection behind them; the squads
/// clear past the first bound and the tanks never get ahead of them; the objective is cleared by
/// sectors (TODO I11), so a squad platoon done with its sector takes the third one; after
/// consolidation the squads remount.
#[test]
fn red_clears_the_town_block_by_block_with_tanks_behind_the_squads() {
    use ai::scheme::{CLEAR_STEP, TOWN_STEP};
    let (dir, ds) = data();
    let m = map(&dir, &ds);
    let mut sc: ScenarioDef = DataSet::load_scenario(&dir, "m8h-town").expect("scenario");
    sc.sides[0].units = vec![unit("1-1", "m1a1", [300.0, 300.0], 0.0, "1")];
    sc.sides[0].ai = None;
    sc.victory = None;
    // One tank platoon and both BMP platoons, from 2 km north of the town.
    sc.sides[1].units.retain(|u| !u.callsign.starts_with("25") && !u.callsign.starts_with("22"));
    for u in &mut sc.sides[1].units {
        u.position[1] -= 1800.0;
    }
    if let Some(ai) = sc.sides[1].ai.as_mut() {
        ai.tasks[0].platoons = vec!["21".into(), "23".into(), "24".into()];
        ai.tasks[0].start_s = 0.0;
        ai.tasks[0].mission = sim_data::Mission::Attack { axis: vec![], objective: "TOWN".into() };
    }
    let mut sim = Sim::new(&sc, ds, m).expect("sim");
    let red = SideId(1);
    let p = platoon(&sim, "1");
    sim.submit_immediate(
        BLUE,
        Command::WeaponsControl { to: Addressee::Platoon(p), status: sim::view::WeaponsStatus::Hold },
    );
    let (mut cleared_one, mut town_tanks, mut remounted, mut third) = (false, false, false, false);
    let mut tanks_ahead = 0;
    for _ in 0..400 {
        run(&mut sim, 30.0);
        let pic = sim.perceived(red);
        let squads: Vec<_> = pic.platoons.iter().filter(|v| v.callsign.ends_with("-D")).collect();
        let tank = pic.platoons.iter().find(|v| v.callsign == "21").expect("tank platoon");
        for v in &squads {
            if let Some(pl) = &v.plan {
                assert!(pl.plan.steps.len() >= 3, "several clearing bounds");
                cleared_one |= pl.passed.contains(&CLEAR_STEP);
                third |= pl.plan.steps.first().is_some_and(|st| st.id >= CLEAR_STEP + 40);
            }
        }
        if let Some(pl) = &tank.plan
            && pl.plan.index_of(TOWN_STEP).is_some()
        {
            town_tanks = true;
            // The tanks are never past a bound the squads have not reached.
            let tank_bound = pl.cursor_id.saturating_sub(TOWN_STEP + 1);
            // A squad platoon done with its sectors counts as at its far edge.
            let squad_bound = squads
                .iter()
                .filter_map(|v| match &v.plan {
                    Some(q) => Some((q.cursor_id - CLEAR_STEP) % 20),
                    None => v.plan_done.iter().any(|d| *d >= CLEAR_STEP && *d < TOWN_STEP).then_some(u16::MAX),
                })
                .max();
            if pl.cursor_id > TOWN_STEP + 1 && squad_bound.is_some_and(|b| tank_bound > b) {
                tanks_ahead += 1;
            }
        }
        remounted |= pic
            .own
            .iter()
            .filter(|u| u.callsign.starts_with("23") || u.callsign.starts_with("24"))
            .filter_map(|u| u.squad.as_ref())
            .any(|s| s.posture == sim::view::SquadPosture::Mounted)
            && cleared_one
            && sim.commander_phases(red)[0] == ai::commander::Phase::Consolidate;
        if remounted {
            break;
        }
    }
    assert!(town_tanks, "the tanks have a town plan behind the squads");
    assert!(cleared_one, "the squads cleared their first bound");
    assert!(third, "a squad platoon went on to clear the third sector");
    assert_eq!(tanks_ahead, 0, "the tanks stayed behind the squads");
    assert!(remounted, "after consolidation the squads remounted");
}

/// TODO H11 (TERRAIN.md §5.4): does street LOS on the 4 m building raster read right, or does it
/// need the 1 m urban surface layer? Sight lines between street points (eye and target 2.3 m, a
/// tank's sight height) are checked against the exact footprints: a line that passes through a
/// footprint taller than the line there must be blocked ("no seeing through blocks"), and a line
/// that stays at least `CLEAR_M` from every footprint must be clear ("no blocked views along
/// open streets"). Lines grazing a wall closer than that are the raster's resolution and are not
/// scored.
#[test]
fn street_sight_lines_match_the_footprints() {
    use terrain::features::RoadClass;
    use terrain::{ground::Ground, los, raster::seg_dist};
    const CLEAR_M: f64 = 3.0;
    const EYE: f64 = 2.3;
    let (dir, ds) = data();
    let m = map(&dir, &ds);
    let g = Ground::new(&m, &ds.terrain);
    // Street points every 10 m along every street.
    let mut pts = Vec::new();
    for r in m.features.roads.iter().filter(|r| r.props.class == RoadClass::Street) {
        for w in r.points.windows(2) {
            let len = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            let n = (len / 10.0).ceil() as usize;
            for k in 0..n {
                let t = k as f64 / n as f64;
                pts.push([w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t]);
            }
        }
    }
    assert!(pts.len() > 500, "{} street points", pts.len());
    // Exact test: does segment a-b pass through a footprint, and how close does it come to one?
    let inside = |ring: &[[f64; 2]], p: [f64; 2]| {
        let mut c = false;
        for k in 0..ring.len() {
            let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
                c = !c;
            }
        }
        c
    };
    let (mut through, mut through_blocked, mut open, mut open_clear) = (0, 0, 0, 0);
    let mut k = 0u64;
    while through < 300 || open < 300 {
        k += 1;
        assert!(k < 200_000, "not enough pairs: {through} through, {open} open");
        let r = |s: i64| terrain::noise::hash01(k as i64, s, 11);
        let a = pts[(r(1) * pts.len() as f64) as usize % pts.len()];
        let b = pts[(r(2) * pts.len() as f64) as usize % pts.len()];
        let d = (b[0] - a[0]).hypot(b[1] - a[1]);
        if !(40.0..=400.0).contains(&d) {
            continue;
        }
        // Skip lines a ground fold could block: only built-up flats count.
        let (za, zb) = (g.height(a[0], a[1]), g.height(b[0], b[1]));
        let mut hits_bldg = false;
        let mut min_clear = f64::INFINITY;
        let mut terrain_block = false;
        for bl in &m.features.buildings {
            let ring = &bl.ring;
            let cx = ring.iter().map(|p| p[0]).sum::<f64>() / ring.len() as f64;
            let cy = ring.iter().map(|p| p[1]).sum::<f64>() / ring.len() as f64;
            if seg_dist([cx, cy], a, b) > 60.0 {
                continue;
            }
            for e in 0..ring.len() {
                let (p, q) = (ring[e], ring[(e + 1) % ring.len()]);
                // distance between segments, approximated by sampling the wall at 0.5 m
                let n = ((q[0] - p[0]).hypot(q[1] - p[1]) / 0.5).ceil().max(1.0) as usize;
                for s in 0..=n {
                    let t = s as f64 / n as f64;
                    let w = [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t];
                    min_clear = min_clear.min(seg_dist(w, a, b));
                }
            }
            // Passing through: a sample of the line 1 m apart lies inside the footprint below
            // its top.
            let n = (d / 1.0).ceil() as usize;
            for s in 1..n {
                let t = s as f64 / n as f64;
                let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                let ray = za + EYE + (zb - za) * t;
                if inside(ring, p) && g.macro_height(p[0], p[1]) + bl.props.height_m as f64 > ray + 0.5 {
                    hits_bldg = true;
                }
            }
        }
        let n = (d / 2.0).ceil() as usize;
        for s in 1..n {
            let t = s as f64 / n as f64;
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            if g.height(p[0], p[1]) > za + EYE + (zb - za) * t - 0.5 {
                terrain_block = true;
            }
        }
        if terrain_block {
            continue;
        }
        let s = los::sight(&g, a, EYE, b, &[EYE]);
        if hits_bldg {
            through += 1;
            through_blocked += usize::from(!s.any());
        } else if min_clear >= CLEAR_M {
            open += 1;
            open_clear += usize::from(s.any());
        }
    }
    let blocked = through_blocked as f64 / through as f64;
    let clear = open_clear as f64 / open as f64;
    eprintln!("through a block: {through_blocked}/{through} blocked; open street: {open_clear}/{open} clear");
    assert!(blocked >= 0.99, "sight passes through buildings: {blocked:.3}");
    assert!(clear >= 0.97, "open streets blocked: {clear:.3}");
}
