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

/// Lateral offsets of the objective's clearing sectors across the direction of attack (m), the
/// centre sector first, then outwards (FM 3-06.11 (2002) ch. 4: the objective is divided into
/// sectors and each is cleared; TODO I11). One sector, down the centre, without a sector width.
pub fn sector_offsets(obj: &ObjectiveDef, u: &sim_data::UrbanDoctrine) -> Vec<f64> {
    let Some(w) = u.sector_width_m.as_ref().map(|w| w.get()).filter(|w| *w > 0.0) else { return vec![0.0] };
    let span = 2.0 * obj.radius_m * 0.85;
    let n = (span / w).round().max(1.0) as usize;
    let mut out: Vec<f64> = (0..n).map(|k| (k as f64 - (n as f64 - 1.0) / 2.0) * w).collect();
    out.sort_by(|a, b| a.abs().total_cmp(&b.abs()).then(a.total_cmp(b)));
    out
}

/// Clearing bound points across the objective along `dir`, `lateral` m to the right of its centre
/// line, from the near edge to the far edge, each on the street nearest the bound line (a point
/// inside a block may have no foot route).
pub fn clearing_bounds(
    map: &terrain::bake::BakedMap,
    obj: &ObjectiveDef,
    dir: f64,
    bound_m: f64,
    lateral: f64,
) -> Vec<Vec2> {
    let r0 = obj.radius_m * 0.85;
    let r = libm::sqrt((r0 * r0 - lateral * lateral).max(0.0)).max(bound_m / 2.0);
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
            let b = slot_position(obj.centre, dir, (lateral, -r + 2.0 * r * k as f64 / n as f64));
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
/// line take the buildings covering the direction of clearing, hold while they are searched, then
/// bound on. Step ids from `first`.
pub fn clearing_plan(bounds: &[Vec2], dir: f64, u: &sim_data::UrbanDoctrine, first: u16) -> Plan {
    let steps = bounds
        .iter()
        .enumerate()
        .map(|(k, &at)| {
            let mut s = PlanStep::new(first + k as u16, at);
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
/// Replaces the objective step of an assault plan. `first` is the squads' first bound step id;
/// `edge` the lateral offset of the overwatch outside the near edge, none for a sector taken up
/// from inside the objective (TODO I11).
#[allow(clippy::too_many_arguments)]
pub fn town_legs(
    plan: &mut Plan,
    bounds: &[Vec2],
    junctions: &[Vec2],
    squads: crate::picture::PlatoonId,
    first: u16,
    obj: &ObjectiveDef,
    dir: f64,
    edge: Option<f64>,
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
            TriggerCondition::PlatoonAt { platoon: squads, step: first + step.min(n - 1) as u16 },
            TriggerCondition::Elapsed { s: timeout },
        ],
    };
    if let Some(lateral) = edge {
        let mut e = PlanStep::new(TOWN_STEP, slot_position(obj.centre, dir, (lateral, -(obj.radius_m + 150.0))));
        e.leg = LegSettings { formation: Some(sim_data::Formation::Line), ..LegSettings::default() };
        e.actions = vec![StepAction::OccupyBp { radius_m: 150.0, facing: dir, kind: PositionKind::HullDown }];
        e.wait = Some(hold(1));
        plan.steps.push(e);
    }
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

/// Step ids of the breach (TODO D10): short of the obstacle, then its far side.
pub const BREACH_NEAR_STEP: u16 = 140;
pub const BREACH_FAR_STEP: u16 = 150;

/// A lane the attack plans through an obstacle (TODO D10): the platoon that reduces it, the point
/// of breach, the direction of attack across it and the depth of the obstacle band.
#[derive(Debug, Clone, PartialEq)]
pub struct BreachLane {
    pub breacher: crate::picture::PlatoonId,
    pub at: Vec2,
    pub dir: f64,
    pub depth_m: f64,
}

impl BreachLane {
    /// Where the breach force halts to start the breach, and the support waits in overwatch.
    pub fn near(&self, back_m: f64, lateral: f64) -> Vec2 {
        slot_position(self.at, self.dir, (lateral, -(self.depth_m / 2.0 + back_m)))
    }

    /// The far side of the obstacle, clear of the band.
    pub fn far(&self) -> Vec2 {
        slot_position(self.at, self.dir, (0.0, self.depth_m / 2.0 + 60.0))
    }
}

/// The first point where segment a-b crosses the polyline `points`, nearest to `a`.
pub fn crossing(a: Vec2, b: Vec2, points: &[Vec2]) -> Option<Vec2> {
    let mut best: Option<(f64, Vec2)> = None;
    for w in points.windows(2) {
        let (p, q) = (w[0], w[1]);
        let r = [b[0] - a[0], b[1] - a[1]];
        let s = [q[0] - p[0], q[1] - p[1]];
        let den = r[0] * s[1] - r[1] * s[0];
        if den.abs() < 1e-9 {
            continue;
        }
        let ap = [p[0] - a[0], p[1] - a[1]];
        let t = (ap[0] * s[1] - ap[1] * s[0]) / den;
        let u = (ap[0] * r[1] - ap[1] * r[0]) / den;
        if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) && best.is_none_or(|(bt, _)| t < bt) {
            best = Some((t, [a[0] + t * r[0], a[1] + t * r[1]]));
        }
    }
    best.map(|b| b.1)
}

/// Breach legs in an assault plan, after the assault position (FM 3-34.2 (2000) ch. 2-3, SOSRA:
/// suppress, obscure, secure, reduce, assault; ATP 3-90.4 (2016) ch. 3, the breach organisation).
///
/// - The breach force (`breacher`) moves in column to the point of breach, pops its smoke there
///   (obscure) and reduces the lane with ON OBSTACLE: BREACH, then goes on through it.
/// - Every other assault platoon is support and assault force: it halts in a hull-down position
///   `overwatch_m` short of the obstacle facing across it (suppress, secure the breach) and waits
///   until the breach force is through (`PlatoonAt` its far step) or `timeout_s`, then follows
///   in column through the lane, which its route takes once open (ON OBSTACLE: HALT, so it waits
///   at the band for the lane rather than looking for a way round).
///
/// The assault code word's branches now lead to the breach. A dismount point short of the far
/// side moves to it: the carriers take their squads through the lane.
pub fn breach_legs(plan: &mut Plan, lane: &BreachLane, breacher: bool, lateral: f64, overwatch_m: f64, timeout_s: f64) {
    let Some(i) = plan.index_of(AP_STEP).map(|i| i + 1) else { return };
    let column = |on: crate::picture::ObstacleReaction| LegSettings {
        formation: Some(sim_data::Formation::Column),
        technique: Some(Technique::Traveling),
        on_obstacle: Some(on),
        ..LegSettings::default()
    };
    use crate::picture::ObstacleReaction;
    let mut near;
    if breacher {
        near = PlanStep::new(BREACH_NEAR_STEP, lane.near(150.0, 0.0));
        near.leg = column(ObstacleReaction::Breach);
        near.actions = vec![StepAction::Face { bearing: lane.dir }, StepAction::SmokeScreen];
    } else {
        near = PlanStep::new(BREACH_NEAR_STEP, lane.near(overwatch_m, lateral * 200.0));
        near.leg = LegSettings { formation: Some(sim_data::Formation::Line), ..LegSettings::default() };
        near.actions = vec![StepAction::OccupyBp { radius_m: 150.0, facing: lane.dir, kind: PositionKind::HullDown }];
        near.wait = Some(ConditionSet {
            all: false,
            conditions: vec![
                TriggerCondition::PlatoonAt { platoon: lane.breacher, step: BREACH_FAR_STEP },
                TriggerCondition::Elapsed { s: timeout_s },
            ],
        });
    }
    let mut far = PlanStep::new(BREACH_FAR_STEP, lane.far());
    far.leg = column(if breacher { ObstacleReaction::Breach } else { ObstacleReaction::Halt });
    for s in plan.steps.iter_mut() {
        if let Some(b) = s.branch.as_mut()
            && (b.goto == DISMOUNT_STEP || b.goto == OBJ_STEP || b.goto >= TOWN_STEP)
        {
            b.goto = BREACH_NEAR_STEP;
        }
    }
    // A dismount point short of the far side: the carriers go through first.
    let along = |p: Vec2| libm::sin(lane.dir) * (p[0] - lane.at[0]) + libm::cos(lane.dir) * (p[1] - lane.at[1]);
    let far_at = far.at;
    if let Some(d) = plan.steps.iter_mut().find(|s| s.id == DISMOUNT_STEP)
        && along(d.at) < along(far_at)
    {
        d.at = far_at;
    }
    // Through the lane, the support force goes back to its default drill for what lies beyond.
    if !breacher && let Some(next) = plan.steps.get_mut(i) {
        next.leg.on_obstacle = Some(ObstacleReaction::Bypass);
    }
    plan.steps.insert(i, far);
    plan.steps.insert(i, near);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stat(v: f64) -> sim_data::Stat<f64> {
        sim_data::Stat { value: v, source: "test".into(), confidence: sim_data::Confidence::Estimate, notes: None }
    }

    /// A 650 m objective in 400 m sectors (FM 3-06.11 ch. 4): three sectors, centre first.
    #[test]
    fn objective_is_cut_into_sectors_centre_first() {
        let mut u = sim_data::UrbanDoctrine {
            min_buildings: 12,
            clear_bound_m: stat(250.0),
            clear_hold_s: stat(30.0),
            intersection_snap_m: stat(120.0),
            remount_quiet_s: stat(180.0),
            sector_width_m: Some(stat(400.0)),
        };
        let obj = ObjectiveDef { name: "TOWN".into(), centre: [0.0, 0.0], radius_m: 650.0 };
        assert_eq!(sector_offsets(&obj, &u), vec![0.0, -400.0, 400.0]);
        u.sector_width_m = None;
        assert_eq!(sector_offsets(&obj, &u), vec![0.0]);
    }
}
