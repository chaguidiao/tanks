//! Playbook (TODO G5): a plan saved as a template in the platoon's own frame (origin at the
//! platoon, forward toward the plan's last checkpoint) and laid down again for any platoon,
//! forward toward a clicked point. A drill learnt once ("advance in two bounds, smoke, occupy a
//! BP, wait for HAMMER") is reused without redrawing it (FM 6-0 standard plans and SOPs).
//!
//! Only what makes sense anywhere is kept: positions, bearings, leg settings, actions, code
//! words, times since arrival and conditions on the platoon itself. Conditions that name map
//! graphics, other platoons or clock times are dropped.

use sim::view::{AirRequest, Branch, ConditionSet, Plan, StepAction, TriggerCondition};

use super::planedit::PlanEdit;
use super::*;

/// The platoon stand-in of a saved play's own-state conditions.
const SELF: PlatoonId = PlatoonId(0);

/// Compass bearing (rad) from `a` to `b`.
fn bearing(a: [f64; 2], b: [f64; 2]) -> f64 {
    (b[0] - a[0]).atan2(b[1] - a[1])
}

/// The frame of origin `o` and forward bearing `axis`: world point of local (right, forward).
fn to_world(o: [f64; 2], axis: f64, p: [f64; 2]) -> [f64; 2] {
    let (s, c) = axis.sin_cos();
    [o[0] + p[0] * c + p[1] * s, o[1] - p[0] * s + p[1] * c]
}

fn to_local(o: [f64; 2], axis: f64, p: [f64; 2]) -> [f64; 2] {
    let (s, c) = axis.sin_cos();
    let d = [p[0] - o[0], p[1] - o[1]];
    [d[0] * c - d[1] * s, d[0] * s + d[1] * c]
}

/// Keep only conditions that mean the same anywhere; own-state ones move from `from` to `to`.
fn conditions(set: &ConditionSet, from: PlatoonId, to: PlatoonId) -> Option<ConditionSet> {
    let conditions: Vec<TriggerCondition> = set
        .conditions
        .iter()
        .filter_map(|c| {
            let mut c = c.clone();
            let p = match &mut c {
                TriggerCondition::CodeWord { .. } | TriggerCondition::Elapsed { .. } => return Some(c),
                TriggerCondition::ContactWithin { platoon, .. }
                | TriggerCondition::StrengthAtMost { platoon, .. }
                | TriggerCondition::UnderFire { platoon }
                | TriggerCondition::Ambushed { platoon }
                | TriggerCondition::ObstacleMet { platoon }
                | TriggerCondition::Jammed { platoon }
                | TriggerCondition::AirAttack { platoon } => platoon,
                _ => return None,
            };
            if *p != from {
                return None;
            }
            *p = to;
            Some(c)
        })
        .collect();
    (!conditions.is_empty()).then_some(ConditionSet { all: set.all, conditions })
}

/// `plan` with every position, bearing and own-state condition mapped by `pos` / `turn` and
/// from platoon `from` to `to`.
fn map_plan(plan: &Plan, pos: impl Fn([f64; 2]) -> [f64; 2], turn: f64, from: PlatoonId, to: PlatoonId) -> Plan {
    let tau = std::f64::consts::TAU;
    let act = |a: &StepAction| -> StepAction {
        let mut a = a.clone();
        match &mut a {
            StepAction::Face { bearing } => *bearing = (*bearing + turn).rem_euclid(tau),
            StepAction::OccupyBp { facing, .. } | StepAction::OccupyBuildings { facing, .. } => {
                *facing = (*facing + turn).rem_euclid(tau)
            }
            StepAction::FireSmoke { at, .. } | StepAction::CallForFire { at, .. } => *at = pos(*at),
            StepAction::RequestAir { request, .. } => match request {
                AirRequest::Cas { target, heading_deg, .. } => {
                    *target = pos(*target);
                    if let Some(h) = heading_deg {
                        *h = (*h + turn.to_degrees()).rem_euclid(360.0);
                    }
                }
                AirRequest::AttackByFire { centre, bp, .. } => {
                    *centre = pos(*centre);
                    if let Some(b) = bp {
                        *b = pos(*b);
                    }
                }
            },
            _ => {}
        }
        a
    };
    let mut out = plan.clone();
    for st in &mut out.steps {
        st.at = pos(st.at);
        st.actions = st.actions.iter().map(act).collect();
        st.on_release = st.on_release.iter().map(act).collect();
        st.wait = st.wait.as_ref().and_then(|w| conditions(w, from, to));
        if st.wait.is_none() {
            st.on_release.clear();
        }
        st.branch =
            st.branch.as_ref().and_then(|b| conditions(&b.when, from, to).map(|when| Branch { when, goto: b.goto }));
    }
    out
}

/// A play from platoon `p`'s plan, the platoon at `origin`.
pub fn save_frame(plan: &Plan, origin: [f64; 2], p: PlatoonId) -> Option<Plan> {
    let last = plan.steps.last()?.at;
    let axis = bearing(origin, last);
    Some(map_plan(plan, |q| to_local(origin, axis, q), -axis, p, SELF))
}

/// A play laid down for platoon `p` at `origin`, forward toward `toward`.
pub fn apply_frame(play: &Plan, origin: [f64; 2], toward: [f64; 2], p: PlatoonId) -> Plan {
    let axis = bearing(origin, toward);
    map_plan(play, |q| to_world(origin, axis, q), axis, SELF, p)
}

impl Game {
    /// SAVE AS PLAY: the draft into the playbook.
    pub(super) fn save_play(&mut self) {
        let Some(d) = self.plan.as_ref() else { return };
        let Some(origin) = self.platoon_centre(d.platoon) else { return };
        let Some(play) = save_frame(&d.plan, origin, d.platoon) else {
            self.radio("PLAN HAS NO CHECKPOINTS. NOTHING SAVED.".into());
            return;
        };
        let msg = match crate::userdata::save_play(&play) {
            Ok(name) => format!("PLAYBOOK: SAVED AS {name}."),
            Err(e) => format!("PLAYBOOK: NOT SAVED: {e}."),
        };
        self.radio(msg);
    }

    /// PLAYBOOK ▸ name: the play as the selected platoon's draft, forward toward `at`.
    pub(super) fn apply_play(&mut self, name: &str, at: [f64; 2]) {
        let Some(p) = self.sel_platoon else { return };
        let Some((_, play)) = crate::userdata::load_plays().into_iter().find(|(n, _)| n == name) else { return };
        let Some(origin) = self.platoon_centre(p) else { return };
        if !self.ensure_draft() {
            return;
        }
        let plan = apply_frame(&play, origin, at, p);
        let d = self.plan.as_mut().expect("draft");
        d.sel = plan.steps.first().map(|s| s.id);
        d.plan = plan;
        d.running = None;
        d.passed.clear();
        d.start = None;
        d.on_lines.clear();
        self.tool = Tool::PlanCp;
        self.radio(format!("PLAYBOOK: {name} AS A DRAFT. CHECK IT, THEN SEND."));
    }

    /// The ground menu's PLAYBOOK list.
    pub(super) fn playbook_item(&self) -> hud::MenuItem<super::ctx::MenuAct> {
        let plays: Vec<_> = crate::userdata::load_plays()
            .into_iter()
            .map(|(n, pl)| {
                hud::MenuItem::new(n.clone(), super::ctx::MenuAct::Plan(PlanEdit::Play(n)))
                    .value(format!("{} CP", pl.steps.len()))
            })
            .collect();
        let it = hud::MenuItem::submenu("PLAYBOOK", plays)
            .key("K")
            .tip("A SAVED PLAN (CP MENU: SAVE AS PLAY) FOR THE SELECTED PLATOON, FORWARD TOWARD HERE");
        if self.sel_platoon.is_none() {
            it.disabled("NO PLATOON SELECTED")
        } else if it.enabled {
            it
        } else {
            it.disabled("NO PLAYS SAVED")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::view::{PlanStep, PositionKind};

    /// A play saved facing north and laid down facing east turns every position and bearing by
    /// 90 deg; graphics and other platoons drop out of the conditions, own-state ones follow.
    #[test]
    fn a_play_turns_with_its_axis_and_keeps_portable_conditions() {
        let me = PlatoonId(3);
        let mut a = PlanStep::new(1, [1000.0, 1500.0]);
        a.actions = vec![StepAction::OccupyBp { radius_m: 200.0, facing: 0.0, kind: PositionKind::HullDown }];
        a.wait = Some(ConditionSet {
            all: false,
            conditions: vec![
                TriggerCondition::CodeWord { word: 1 },
                TriggerCondition::EnemyCrosses { line: 4 },
                TriggerCondition::UnderFire { platoon: me },
                TriggerCondition::PlatoonAt { platoon: PlatoonId(2), step: 1 },
            ],
        });
        let b = PlanStep::new(2, [1000.0, 2000.0]);
        let plan = Plan { steps: vec![a, b] };
        let play = save_frame(&plan, [1000.0, 1000.0], me).unwrap();
        assert!((play.steps[1].at[0]).abs() < 1e-9 && (play.steps[1].at[1] - 1000.0).abs() < 1e-9);
        let other = PlatoonId(7);
        let east = apply_frame(&play, [0.0, 0.0], [100.0, 0.0], other);
        let p = east.steps[0].at;
        assert!((p[0] - 500.0).abs() < 1e-6 && p[1].abs() < 1e-6, "{p:?}");
        let StepAction::OccupyBp { facing, .. } = east.steps[0].actions[0] else { panic!() };
        assert!((facing - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        let w = east.steps[0].wait.as_ref().unwrap();
        assert_eq!(
            w.conditions,
            vec![TriggerCondition::CodeWord { word: 1 }, TriggerCondition::UnderFire { platoon: other }]
        );
    }
}
