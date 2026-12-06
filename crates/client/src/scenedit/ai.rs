//! Commander AI plans in the scenario editor (`SideDef.ai`, TODO J12; DESIGN.md §9.1): tasks per
//! platoon with a mission (attack along an axis to an objective, defend a battle position with
//! alternates and an optional counter-attack, recon along an axis, reserve), a start time and
//! release on contact. AI page. On the map, A adds an axis point, B puts the battle position
//! and N adds an alternate position, all at the cursor.

use super::*;
use sim_data::{AiPlan, AiTask, BattlePosition, Mission};

const START_STEP_S: f64 = 60.0;
const START_MAX_S: f64 = 7200.0;
const LATEST_STEP_S: f64 = 300.0;
const RADIUS: (f64, f64) = (100.0, 1500.0);
const RADIUS_STEP: f64 = 50.0;
const FACING_STEP: f64 = 15.0;

const MISSIONS: [&str; 4] = ["ATTACK", "DEFEND", "RECON", "RESERVE"];

fn mission_index(m: &Mission) -> usize {
    match m {
        Mission::Attack { .. } => 0,
        Mission::Defend { .. } => 1,
        Mission::Recon { .. } => 2,
        Mission::Reserve { .. } => 3,
    }
}

/// A battle position of a mission, as the rows edit it.
fn position_mut(m: &mut Mission) -> Option<(&mut [f64; 2], &mut f64, &mut f64)> {
    match m {
        Mission::Defend { centre, radius_m, facing_deg, .. } => Some((centre, radius_m, facing_deg)),
        Mission::Recon { observe, .. } => Some((&mut observe.centre, &mut observe.radius_m, &mut observe.facing_deg)),
        Mission::Reserve { assembly, .. } => {
            Some((&mut assembly.centre, &mut assembly.radius_m, &mut assembly.facing_deg))
        }
        Mission::Attack { .. } => None,
    }
}

fn position(m: &Mission) -> Option<BattlePosition> {
    match m {
        Mission::Defend { centre, radius_m, facing_deg, .. } => {
            Some(BattlePosition { centre: *centre, radius_m: *radius_m, facing_deg: *facing_deg })
        }
        Mission::Recon { observe, .. } => Some(observe.clone()),
        Mission::Reserve { assembly, .. } => Some(assembly.clone()),
        Mission::Attack { .. } => None,
    }
}

fn axis_mut(m: &mut Mission) -> Option<&mut Vec<[f64; 2]>> {
    match m {
        Mission::Attack { axis, .. } | Mission::Recon { axis, .. } => Some(axis),
        _ => None,
    }
}

/// A mission of kind `idx` that keeps what the old one had in common: the axis, the position,
/// the objective.
fn convert(old: &Mission, idx: usize, cursor: [f64; 2], first_objective: &str) -> Mission {
    let pos = position(old).unwrap_or(BattlePosition { centre: cursor, radius_m: 300.0, facing_deg: 0.0 });
    let axis = match old {
        Mission::Attack { axis, .. } | Mission::Recon { axis, .. } => axis.clone(),
        _ => Vec::new(),
    };
    let objective = match old {
        Mission::Attack { objective, .. } | Mission::Reserve { objective, .. } => objective.clone(),
        Mission::Defend { counterattack: Some(o), .. } => o.clone(),
        _ => first_objective.to_owned(),
    };
    match idx {
        0 => Mission::Attack { axis, objective },
        1 => Mission::Defend {
            centre: pos.centre,
            radius_m: pos.radius_m,
            facing_deg: pos.facing_deg,
            alternates: Vec::new(),
            counterattack: None,
        },
        2 => Mission::Recon { axis, observe: pos },
        _ => Mission::Reserve { assembly: pos, objective },
    }
}

impl ScenarioEditor {
    fn ai_task(&self) -> Option<&AiTask> {
        self.def.sides[self.side].ai.as_ref()?.tasks.get(self.ai_sel)
    }

    fn assigned(&self, side: usize) -> Vec<String> {
        self.def.sides[side].ai.iter().flat_map(|a| &a.tasks).flat_map(|t| t.platoons.clone()).collect()
    }

    /// Step an AI row. False if nothing changed.
    pub(super) fn step_ai(&mut self, f: Field, dir: i8) -> bool {
        let s = self.side;
        let cursor = self.cursor;
        let n = self.def.sides[s].ai.as_ref().map_or(0, |a| a.tasks.len());
        match f {
            Field::AiTask => {
                if n == 0 {
                    self.status = "NO TASK: ADD ONE".into();
                    return false;
                }
                self.ai_sel = (self.ai_sel as i64 + i64::from(dir)).rem_euclid(n as i64) as usize;
                return false;
            }
            Field::AiAdd => {
                let ai = self.def.sides[s].ai.get_or_insert_with(|| AiPlan { tasks: Vec::new() });
                let mission = Mission::Defend {
                    centre: cursor,
                    radius_m: 300.0,
                    facing_deg: 0.0,
                    alternates: Vec::new(),
                    counterattack: None,
                };
                ai.tasks.push(AiTask {
                    platoons: vec![],
                    mission,
                    start_s: 0.0,
                    release_on_contact: false,
                    latest_s: None,
                });
                self.ai_sel = ai.tasks.len() - 1;
                self.status = "TASK ADDED: B SETS ITS POSITION AT THE CURSOR".into();
                return true;
            }
            Field::AiDel => {
                let Some(ai) = &mut self.def.sides[s].ai else { return false };
                if self.ai_sel >= ai.tasks.len() {
                    return false;
                }
                ai.tasks.remove(self.ai_sel);
                if ai.tasks.is_empty() {
                    self.def.sides[s].ai = None;
                }
                self.ai_sel = self.ai_sel.saturating_sub(1);
                self.status = "TASK REMOVED".into();
                return true;
            }
            _ => {}
        }
        if self.ai_task().is_none() {
            self.status = "ADD A TASK FIRST".into();
            return false;
        }
        let objectives: Vec<String> = self.def.objectives.iter().map(|o| o.name.clone()).collect();
        let platoons = self.platoons_of_side(s);
        let assigned = self.assigned(s);
        let d = f64::from(dir);
        let Some(t) = self.def.sides[s].ai.as_mut().and_then(|a| a.tasks.get_mut(self.ai_sel)) else { return false };
        match f {
            Field::AiMission => {
                let idx = (mission_index(&t.mission) as i64 + i64::from(dir)).rem_euclid(4) as usize;
                let first = objectives.first().map_or("", String::as_str);
                t.mission = convert(&t.mission, idx, cursor, first);
            }
            Field::AiPlatoons => {
                if dir > 0 {
                    match platoons.iter().find(|p| !assigned.contains(p)) {
                        Some(p) => t.platoons.push(p.clone()),
                        None => {
                            self.status = "EVERY PLATOON OF THE SIDE HAS A TASK".into();
                            return false;
                        }
                    }
                } else if t.platoons.pop().is_none() {
                    return false;
                }
            }
            Field::AiStart => t.start_s = (t.start_s + START_STEP_S * d).clamp(0.0, START_MAX_S),
            Field::AiRelease => t.release_on_contact = !t.release_on_contact,
            Field::AiLatest => {
                if !t.release_on_contact {
                    self.status = "ONLY WITH RELEASE ON CONTACT".into();
                    return false;
                }
                let v = t.latest_s.unwrap_or(0.0) + LATEST_STEP_S * d;
                t.latest_s = (v >= LATEST_STEP_S).then_some(v.min(START_MAX_S));
            }
            Field::AiObjective => match &mut t.mission {
                Mission::Attack { objective, .. } | Mission::Reserve { objective, .. } => {
                    if objectives.is_empty() {
                        self.status = "NO OBJECTIVE: O PLACES ONE".into();
                        return false;
                    }
                    *objective = objectives[cycle(&objectives, objective, dir)].clone();
                }
                Mission::Defend { counterattack, .. } => {
                    let mut list: Vec<Option<String>> = vec![None];
                    list.extend(objectives.into_iter().map(Some));
                    *counterattack = list[cycle(&list, counterattack, dir)].clone();
                }
                Mission::Recon { .. } => return false,
            },
            Field::AiRadius => {
                let Some((_, r, _)) = position_mut(&mut t.mission) else { return false };
                *r = (*r + RADIUS_STEP * d).clamp(RADIUS.0, RADIUS.1);
            }
            Field::AiFacing => {
                let Some((_, _, fc)) = position_mut(&mut t.mission) else { return false };
                *fc = (*fc + FACING_STEP * d).rem_euclid(360.0);
            }
            Field::AiAxis => {
                let Some(axis) = axis_mut(&mut t.mission) else { return false };
                if dir > 0 {
                    axis.push(cursor);
                } else if axis.pop().is_none() {
                    return false;
                }
            }
            Field::AiAlt => {
                let Mission::Defend { radius_m, facing_deg, alternates, .. } = &mut t.mission else {
                    return false;
                };
                if dir > 0 {
                    alternates.push(BattlePosition { centre: cursor, radius_m: *radius_m, facing_deg: *facing_deg });
                } else if alternates.pop().is_none() {
                    return false;
                }
            }
            _ => return false,
        }
        true
    }

    /// Platoon callsigns of a side in unit order.
    fn platoons_of_side(&self, side: usize) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for p in self.def.sides[side].units.iter().filter_map(|u| u.platoon.clone()) {
            if !v.contains(&p) {
                v.push(p);
            }
        }
        v
    }

    /// Hotkeys of the AI page at the map cursor: A axis point, B battle position, N alternate.
    pub(super) fn ai_hotkeys(&mut self, inp: &Input, at: [f64; 2]) {
        self.cursor = at;
        let s = self.side;
        let Some(t) = self.def.sides[s].ai.as_mut().and_then(|a| a.tasks.get_mut(self.ai_sel)) else { return };
        if inp.hit(Key::Char('a'))
            && let Some(axis) = axis_mut(&mut t.mission)
        {
            axis.push(at);
            self.unsaved = true;
        }
        if inp.hit(Key::Char('b'))
            && let Some((c, _, _)) = position_mut(&mut t.mission)
        {
            *c = at;
            self.unsaved = true;
        }
        if inp.hit(Key::Char('n')) {
            self.step_ai(Field::AiAlt, 1);
            self.unsaved = true;
        }
    }

    pub(super) fn value_ai(&self, f: Field) -> String {
        let n = self.def.sides[self.side].ai.as_ref().map_or(0, |a| a.tasks.len());
        match f {
            Field::AiTask => format!("{} OF {n}", if n == 0 { 0 } else { self.ai_sel + 1 }),
            Field::AiAdd | Field::AiDel => String::new(),
            _ => {
                let Some(t) = self.ai_task() else { return "-".into() };
                match f {
                    Field::AiMission => MISSIONS[mission_index(&t.mission)].into(),
                    Field::AiPlatoons => {
                        if t.platoons.is_empty() {
                            "NONE".into()
                        } else {
                            t.platoons.join(" ")
                        }
                    }
                    Field::AiStart => format::clock(f64::from(self.def.start_time_s) + t.start_s),
                    Field::AiRelease => if t.release_on_contact { "ON CONTACT" } else { "NO" }.into(),
                    Field::AiLatest => match (t.release_on_contact, t.latest_s) {
                        (false, _) => "-".into(),
                        (true, None) => "NONE".into(),
                        (true, Some(l)) => format::clock(f64::from(self.def.start_time_s) + l),
                    },
                    Field::AiObjective => match &t.mission {
                        Mission::Attack { objective, .. } | Mission::Reserve { objective, .. } => {
                            if objective.is_empty() { "NONE".into() } else { objective.clone() }
                        }
                        Mission::Defend { counterattack, .. } => {
                            counterattack.as_ref().map_or("NO COUNTER".into(), |o| format!("COUNTER {o}"))
                        }
                        Mission::Recon { .. } => "-".into(),
                    },
                    Field::AiRadius => position(&t.mission).map_or("-".into(), |p| format!("{:.0} M", p.radius_m)),
                    Field::AiFacing => position(&t.mission).map_or("-".into(), |p| format!("{:03.0}°", p.facing_deg)),
                    Field::AiAxis => match &t.mission {
                        Mission::Attack { axis, .. } | Mission::Recon { axis, .. } => format!("{} POINTS", axis.len()),
                        _ => "-".into(),
                    },
                    Field::AiAlt => match &t.mission {
                        Mission::Defend { alternates, .. } => format!("{}", alternates.len()),
                        _ => "-".into(),
                    },
                    _ => String::new(),
                }
            }
        }
    }

    pub(super) fn lines_ai(&self) -> Vec<(String, Rgba)> {
        let s = self.side;
        let mut v = Vec::new();
        let tasks = self.def.sides[s].ai.as_ref().map_or(&[][..], |a| &a.tasks[..]);
        if tasks.is_empty() {
            v.push((
                format!("{}: NO COMMANDER AI (THE PLAYER'S SIDE, OR UNPLANNED)", self.def.sides[s].name),
                style::TEXT_DIM,
            ));
        }
        for (k, t) in tasks.iter().enumerate().take(4) {
            let mark = if k == self.ai_sel { ">" } else { " " };
            let who = if t.platoons.is_empty() { "-".to_owned() } else { t.platoons.join(" ") };
            v.push((
                format!("{mark}T{} {} {who}", k + 1, MISSIONS[mission_index(&t.mission)]),
                if k == self.ai_sel { style::TEXT } else { style::TEXT_DIM },
            ));
        }
        let free: Vec<String> =
            self.platoons_of_side(s).into_iter().filter(|p| !self.assigned(s).contains(p)).collect();
        if !tasks.is_empty() && !free.is_empty() {
            v.push((format!("NO TASK: PLATOON {}", free.join(" ")), style::AMBER));
        }
        if let Some(t) = self.ai_task() {
            let axis = match &t.mission {
                Mission::Attack { axis, .. } | Mission::Recon { axis, .. } => Some(axis.len()),
                _ => None,
            };
            if t.platoons.is_empty() {
                v.push(("TASK HAS NO PLATOON".into(), style::HOSTILE));
            }
            if axis == Some(0) {
                v.push(("NO AXIS: A ADDS A POINT AT THE CURSOR".into(), style::HOSTILE));
            }
            if let Mission::Attack { objective, .. } | Mission::Reserve { objective, .. } = &t.mission
                && !self.def.objectives.iter().any(|o| &o.name == objective)
            {
                v.push(("NO OBJECTIVE: O PLACES ONE, THEN OBJECTIVE ROW".into(), style::HOSTILE));
            }
        }
        v
    }

    /// The side's tasks on the map: axes, battle positions, alternates; the selected task bright.
    pub(super) fn draw_ai(&self, f: &mut Frame, cam: &Camera) {
        let Some(ai) = &self.def.sides[self.side].ai else { return };
        for (k, t) in ai.tasks.iter().enumerate() {
            let c = if k == self.ai_sel { style::SELECT } else { style::TEXT_DIM };
            let label = format!("T{}", k + 1);
            let (axis, pos): (Option<&Vec<[f64; 2]>>, Option<BattlePosition>) = match &t.mission {
                Mission::Attack { axis, .. } | Mission::Recon { axis, .. } => (Some(axis), position(&t.mission)),
                _ => (None, position(&t.mission)),
            };
            if let Some(a) = axis {
                for w in a.windows(2) {
                    f.line(cam.to_screen(w[0]), cam.to_screen(w[1]), 2.0, c);
                }
                for (i, p) in a.iter().enumerate() {
                    let q = cam.to_screen(*p);
                    f.circle_lines(q, 4.0, c);
                    if i == 0 {
                        f.text(&label, q[0] + 6.0, q[1] - 14.0, style::FONT_S, c);
                    }
                }
                if let [.., a, b] = a[..] {
                    let (pa, pb) = (cam.to_screen(a), cam.to_screen(b));
                    let ang = (pb[1] - pa[1]).atan2(pb[0] - pa[0]);
                    for s in [2.6f32, -2.6] {
                        f.line(pb, [pb[0] + 12.0 * (ang + s).cos(), pb[1] + 12.0 * (ang + s).sin()], 2.0, c);
                    }
                }
            }
            if let Some(p) = pos {
                let q = cam.to_screen(p.centre);
                f.circle_lines(q, (p.radius_m / cam.mpp) as f32, c);
                let fa = p.facing_deg.to_radians();
                let tip = [q[0] + 24.0 * fa.sin() as f32, q[1] - 24.0 * fa.cos() as f32];
                f.line(q, tip, 2.0, c);
                f.text(&label, q[0] + 6.0, q[1] + 4.0, style::FONT_S, c);
            }
            if let Mission::Defend { centre, alternates, .. } = &t.mission {
                let mut prev = cam.to_screen(*centre);
                for (i, a) in alternates.iter().enumerate() {
                    let q = cam.to_screen(a.centre);
                    f.line(prev, q, 1.0, c);
                    f.circle_lines(q, (a.radius_m / cam.mpp) as f32, c);
                    f.text(&format!("{label}-{}", i + 2), q[0] + 6.0, q[1] + 4.0, style::FONT_S, c);
                    prev = q;
                }
            }
        }
    }
}
