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
        s.actions = vec![
            StepAction::Dismount,
            StepAction::OccupyBp { radius_m: 150.0, facing: coa.dir, kind: PositionKind::HullDown },
        ];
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
