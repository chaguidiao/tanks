//! Scheme of manoeuvre as checkpoint plans (TODO F2): the commander AI turns its chosen course of
//! action into the same `Plan`s a player builds (DESIGN.md §8.3, §14 #22-#24), with leg settings,
//! waits on code words and branches, so its intent is visible in the plan view, the AAR and the
//! replay reports. Step ids are fixed per role so the commander can read progress from the
//! platoon's `PlanView`.
//!
//! - March legs in the march formation, traveling (FM 100-2-1 (1984) ch. 5; ATP 3-20.15 ch. 3).
//! - Assault position: the platoons close up abreast in pre-battle formation and wait for the
//!   assault code word (FM 3-90 (2023) ch. 3, attack position and line of departure; FM 6-0
//!   execution by code word). A platoon still marching when the word comes branches straight to
//!   the assault.
//! - Assault onto the objective in battle formation and consolidation in a battle position on it
//!   (FM 3-90 ch. 3, consolidate on the objective).
//! - Carriers stop at the dismount point and overwatch their squads, then come up on the
//!   consolidation code word (ATP 3-21.71 (2010) ch. 3; plan M8F1-INFANTRY-AI §4).
//! - Support by fire: march to a position short of the objective on the axis and occupy it
//!   facing the objective (FM 3-90 ch. 3).

use sim_data::{DoctrinePack, ObjectiveDef, Technique};

use crate::coa::AttackCoa;
use crate::formation::slot_position;
use crate::picture::{
    Branch, ConditionSet, LegSettings, Plan, PlanStep, PositionKind, StepAction, TriggerCondition, Vec2,
};

/// Step ids of the attack plans.
pub const AP_STEP: u16 = 100;
pub const DISMOUNT_STEP: u16 = 110;
pub const OBJ_STEP: u16 = 120;
pub const SBF_STEP: u16 = 130;

/// Lateral spacing of platoons at the assault position and on the objective (m).
pub const PREBATTLE_SPREAD_M: f64 = 450.0;

/// Code words the commander uses (indices into the doctrine's list).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Words {
    pub assault: Option<u8>,
    pub consolidate: Option<u8>,
}

impl Words {
    pub fn of(d: &DoctrinePack) -> Self {
        let find = |w: &str| d.code_words.iter().position(|x| x == w).map(|i| i as u8);
        d.coa.as_ref().map_or(Self::default(), |c| Self {
            assault: find(&c.assault_word),
            consolidate: find(&c.consolidate_word),
        })
    }
}

fn leg(formation: sim_data::Formation) -> LegSettings {
    LegSettings { formation: Some(formation), technique: Some(Technique::Traveling), ..LegSettings::default() }
}

fn on_word(word: u8, goto: u16) -> Branch {
    Branch { when: ConditionSet { all: false, conditions: vec![TriggerCondition::CodeWord { word }] }, goto }
}

/// The assault element's plan for the platoon at lateral position `lateral` (−1..1 × count):
/// march, assault position, (carriers: dismount point), objective.
pub fn assault_plan(
    coa: &AttackCoa,
    d: &DoctrinePack,
    obj: &ObjectiveDef,
    lateral: f64,
    words: Words,
    dismount_m: Option<f64>,
) -> Plan {
    let mut steps = Vec::new();
    let after_ap = if dismount_m.is_some() { DISMOUNT_STEP } else { OBJ_STEP };
    let branch = |s: &mut PlanStep| {
        if let Some(w) = words.assault {
            s.branch = Some(on_word(w, after_ap));
        }
    };
    for (i, &at) in coa.route.iter().enumerate() {
        let mut s = PlanStep::new(i as u16 + 1, at);
        s.leg = leg(d.march_formation);
        branch(&mut s);
        steps.push(s);
    }
    let ap_m = crate::coa::assault_distance(d);
    let ap = slot_position(obj.centre, coa.dir, (lateral * PREBATTLE_SPREAD_M, -ap_m));
    let mut s = PlanStep::new(AP_STEP, ap);
    s.leg = leg(d.prebattle_formation);
    if let Some(w) = words.assault {
        s.wait = Some(ConditionSet { all: false, conditions: vec![TriggerCondition::CodeWord { word: w }] });
        s.actions = vec![StepAction::Face { bearing: coa.dir }];
    }
    branch(&mut s);
    steps.push(s);
    if let Some(dm) = dismount_m {
        let at = slot_position(obj.centre, coa.dir, (lateral * 300.0, -(dm + obj.radius_m)));
        let mut s = PlanStep::new(DISMOUNT_STEP, at);
        s.leg = leg(d.battle_formation);
        // The carriers stop for the ramp drill and overwatch from there (a battle position
        // order would drive them off before the squads are out).
        s.actions = vec![StepAction::Dismount, StepAction::Face { bearing: coa.dir }];
        match words.consolidate {
            Some(w) => {
                s.wait = Some(ConditionSet { all: false, conditions: vec![TriggerCondition::CodeWord { word: w }] })
            }
            None => {
                // Without a word the carriers stay in overwatch and the commander brings them up.
                steps.push(s);
                return Plan { steps };
            }
        }
        steps.push(s);
    }
    let mut s = PlanStep::new(OBJ_STEP, objective_slot(obj, coa.dir, lateral));
    s.leg = leg(d.battle_formation);
    s.actions =
        vec![StepAction::OccupyBp { radius_m: obj.radius_m * 0.8, facing: coa.dir, kind: PositionKind::HullDown }];
    steps.push(s);
    Plan { steps }
}

/// Where a platoon at lateral position `lateral` consolidates on the objective.
pub fn objective_slot(obj: &ObjectiveDef, dir: f64, lateral: f64) -> Vec2 {
    slot_position(obj.centre, dir, (lateral * obj.radius_m, 0.0))
}

/// The support-by-fire element's plan: along the axis to its position, set facing the objective.
pub fn sbf_plan(coa: &AttackCoa, d: &DoctrinePack, radius_m: f64) -> Option<Plan> {
    let (at, facing) = coa.sbf?;
    let mut steps: Vec<PlanStep> = coa
        .sbf_route
        .iter()
        .filter(|p| libm::hypot(p[0] - at[0], p[1] - at[1]) > 300.0)
        .enumerate()
        .map(|(i, &p)| {
            let mut s = PlanStep::new(i as u16 + 1, p);
            s.leg = leg(d.march_formation);
            s
        })
        .collect();
    let mut s = PlanStep::new(SBF_STEP, at);
    s.leg = leg(d.prebattle_formation);
    s.actions = vec![StepAction::OccupyBp { radius_m, facing, kind: PositionKind::HullDown }];
    steps.push(s);
    Some(Plan { steps })
}

/// First step ids of the squads' clearing bounds and the tanks' town legs (TODO B37, F12).
pub const CLEAR_STEP: u16 = 200;
pub const TOWN_STEP: u16 = 300;

/// The objective is built-up: enough buildings inside its radius (TODO B37).
pub fn built_up(map: &terrain::bake::BakedMap, obj: &ObjectiveDef, u: &sim_data::UrbanDoctrine) -> bool {
    let r2 = obj.radius_m * obj.radius_m;
    map.buildings
        .iter()
        .filter(|b| b.cells > 0)
        .filter(|b| {
            let (dx, dy) = (b.centroid[0] as f64 - obj.centre[0], b.centroid[1] as f64 - obj.centre[1]);
            dx * dx + dy * dy <= r2
        })
        .count() as u32
        >= u.min_buildings
}

/// Clearing bound points across the objective along `dir`, from the near edge to the far edge,
/// each on the street nearest the bound line (a point inside a block may have no foot route).
pub fn clearing_bounds(map: &terrain::bake::BakedMap, obj: &ObjectiveDef, dir: f64, bound_m: f64) -> Vec<Vec2> {
    let r = obj.radius_m * 0.85;
    let n = ((2.0 * r) / bound_m).ceil().max(1.0) as usize;
    let street: Vec<Vec2> = map
        .features
        .roads
        .iter()
        .flat_map(|rd| rd.points.iter().copied())
        .filter(|p| libm::hypot(p[0] - obj.centre[0], p[1] - obj.centre[1]) <= obj.radius_m + 200.0)
        .collect();
    (0..=n)
        .map(|k| {
            let b = slot_position(obj.centre, dir, (0.0, -r + 2.0 * r * k as f64 / n as f64));
            street
                .iter()
                .copied()
                .filter(|p| libm::hypot(p[0] - b[0], p[1] - b[1]) <= bound_m * 0.75)
                .min_by(|x, y| libm::hypot(x[0] - b[0], x[1] - b[1]).total_cmp(&libm::hypot(y[0] - b[0], y[1] - b[1])))
                .unwrap_or(b)
        })
        .collect()
}

/// The squads' plan (FM 3-06.11 (2002) ch. 4: clear by blocks; ATP 3-06 (2022)): at each bound
/// line take the buildings covering the direction of attack, hold while they are searched, then
/// bound on.
pub fn clearing_plan(bounds: &[Vec2], dir: f64, u: &sim_data::UrbanDoctrine) -> Plan {
    let steps = bounds
        .iter()
        .enumerate()
        .map(|(k, &at)| {
            let mut s = PlanStep::new(CLEAR_STEP + k as u16, at);
            s.actions = vec![StepAction::OccupyBuildings { radius_m: u.clear_bound_m.get() * 0.75, facing: dir }];
            s.wait = Some(ConditionSet {
                all: false,
                conditions: vec![TriggerCondition::Elapsed { s: u.clear_hold_s.get() }],
            });
            s
        })
        .collect();
    Plan { steps }
}

/// Street intersections within `radius` of `centre`: road vertices shared by two or more roads.
pub fn intersections(map: &terrain::bake::BakedMap, centre: Vec2, radius: f64) -> Vec<Vec2> {
    let mut pts: Vec<((i64, i64), u32)> = Vec::new();
    for r in &map.features.roads {
        let mut mine: Vec<(i64, i64)> = r
            .points
            .iter()
            .filter(|p| libm::hypot(p[0] - centre[0], p[1] - centre[1]) <= radius)
            .map(|p| ((p[0] / 2.0).round() as i64, (p[1] / 2.0).round() as i64))
            .collect();
        mine.sort_unstable();
        mine.dedup();
        for k in mine {
            match pts.binary_search_by(|x| x.0.cmp(&k)) {
                Ok(i) => pts[i].1 += 1,
                Err(i) => pts.insert(i, (k, 1)),
            }
        }
    }
    pts.into_iter().filter(|(_, n)| *n >= 2).map(|((x, y), _)| [x as f64 * 2.0, y as f64 * 2.0]).collect()
}

/// Tanks with the squads in a town (TODO F12; FM 3-06.11 (2002) ch. 4-5): first in overwatch
/// just outside the near edge, then in column, bounding with one section overwatching, from
/// intersection to intersection one bound behind the squads. Each step holds until the squads
/// have reached the bound two ahead (`PlatoonAt`), so the tanks never pass the infantry; a
/// timeout lets them go on if the squads are lost. The tanks face down the street they cover.
/// Replaces the objective step of an assault plan.
pub fn town_legs(
    plan: &mut Plan,
    bounds: &[Vec2],
    junctions: &[Vec2],
    squads: crate::picture::PlatoonId,
    obj: &ObjectiveDef,
    dir: f64,
    u: &sim_data::UrbanDoctrine,
) {
    plan.steps.retain(|s| s.id != OBJ_STEP);
    let leg = LegSettings {
        formation: Some(sim_data::Formation::Column),
        technique: Some(Technique::BoundingOverwatch),
        built_up: Some(crate::picture::BuiltUp::Enter),
        ..LegSettings::default()
    };
    let snap = u.intersection_snap_m.get();
    // Only for squads that are lost or pinned for good: clearing a bound under fire takes minutes.
    let timeout = u.clear_hold_s.get() * 30.0;
    let n = bounds.len();
    let hold = |step: usize| ConditionSet {
        all: false,
        conditions: vec![
            TriggerCondition::PlatoonAt { platoon: squads, step: CLEAR_STEP + step.min(n - 1) as u16 },
            TriggerCondition::Elapsed { s: timeout },
        ],
    };
    let mut edge = PlanStep::new(TOWN_STEP, slot_position(obj.centre, dir, (0.0, -(obj.radius_m + 150.0))));
    edge.leg = LegSettings { formation: Some(sim_data::Formation::Line), ..LegSettings::default() };
    edge.actions = vec![StepAction::OccupyBp { radius_m: 150.0, facing: dir, kind: PositionKind::HullDown }];
    edge.wait = Some(hold(1));
    plan.steps.push(edge);
    for (k, &b) in bounds.iter().enumerate() {
        let at = junctions
            .iter()
            .copied()
            .filter(|j| libm::hypot(j[0] - b[0], j[1] - b[1]) <= snap)
            .min_by(|x, y| libm::hypot(x[0] - b[0], x[1] - b[1]).total_cmp(&libm::hypot(y[0] - b[0], y[1] - b[1])))
            .unwrap_or(b);
        let mut s = PlanStep::new(TOWN_STEP + 1 + k as u16, at);
        s.leg = leg.clone();
        s.actions = vec![StepAction::Face { bearing: dir }];
        if k + 1 == n {
            s.actions.push(StepAction::OccupyBp { radius_m: 100.0, facing: dir, kind: PositionKind::HullDown });
        } else {
            s.wait = Some(hold(k + 2));
        }
        plan.steps.push(s);
    }
}
