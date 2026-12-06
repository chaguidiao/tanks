//! Text rows of the scenario editor (TODO J13): the scenario name, side names, objective names
//! and the briefing. A click on a row starts editing it in a [`TextField`]; Enter keeps the
//! text (Ctrl+Enter in the briefing), Escape drops it, a click elsewhere keeps it. While a
//! field is open the map screen hides every other key from the editor and the game.

use super::*;
use crate::hud::{TextEvent, TextField};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TextTarget {
    Name,
    SideName(usize),
    ObjectiveName(usize),
    Briefing,
}

pub(super) struct TextEdit {
    pub target: TextTarget,
    pub field: TextField,
}

const NAME_MAX: usize = 40;
const SIDE_MAX: usize = 20;
const OBJ_MAX: usize = 20;
const BRIEFING_MAX: usize = 1500;

impl ScenarioEditor {
    /// A text field is open: the keys belong to it.
    pub fn editing(&self) -> bool {
        self.text.is_some()
    }

    fn objective_index(&self) -> Option<usize> {
        match self.sel {
            Some(Sel::Objective(k)) => Some(k),
            _ => Some(self.text_obj).filter(|k| *k < self.def.objectives.len()),
        }
    }

    /// Where the open field is drawn (and what a click must stay inside to keep editing).
    fn text_frame(&self, ds: &DataSet) -> Option<Rect> {
        let te = self.text.as_ref()?;
        Some(if te.target == TextTarget::Briefing {
            let p = self.panel_rect(ds);
            Rect::new(p.x, p.y + p.h + 8.0, p.w, 190.0)
        } else {
            let k = self.page.fields().iter().position(|f| match te.target {
                TextTarget::Name => *f == Field::TxName,
                TextTarget::SideName(_) => *f == Field::TxSideName,
                _ => *f == Field::TxObjName,
            });
            let ry = PANEL_Y + ROWS_Y + k.unwrap_or(0) as f32 * ROW_STEP;
            Rect::new(PANEL_X + 6.0 + TEXT_LABEL_W, ry, PANEL_W - 12.0 - TEXT_LABEL_W, ROW_H)
        })
    }

    pub(super) fn start_text(&mut self, f: Field) -> bool {
        let (target, text, max, multi) = match f {
            Field::TxName => (TextTarget::Name, self.def.name.clone(), NAME_MAX, false),
            Field::TxSideName => {
                (TextTarget::SideName(self.side), self.def.sides[self.side].name.clone(), SIDE_MAX, false)
            }
            Field::TxObjName => {
                let Some(k) = self.objective_index() else {
                    self.status = "NO OBJECTIVE: O PLACES ONE".into();
                    return false;
                };
                (TextTarget::ObjectiveName(k), self.def.objectives[k].name.clone(), OBJ_MAX, false)
            }
            Field::TxBriefing => {
                (TextTarget::Briefing, self.def.briefing.clone().unwrap_or_default(), BRIEFING_MAX, true)
            }
            _ => return false,
        };
        self.text = Some(TextEdit { target, field: TextField::new(&text, max, multi) });
        self.status = "TYPING: ENTER KEEPS, ESC DROPS".into();
        false
    }

    /// One frame of typing, called with the unfiltered input before anything else reads it.
    pub fn edit_text(&mut self, inp: &Input, ds: &DataSet) {
        self.blink += inp.frame_time;
        let Some(frame) = self.text_frame(ds) else { return };
        let outside = inp.left_pressed && !frame.contains(inp.mouse);
        let Some(te) = &mut self.text else { return };
        match (te.field.edit(inp), outside) {
            (TextEvent::Cancel, _) => {
                self.text = None;
                self.status = "NOT CHANGED".into();
            }
            (TextEvent::Commit, _) | (_, true) => self.commit_text(),
            _ => {}
        }
    }

    fn commit_text(&mut self) {
        let Some(te) = self.text.take() else { return };
        let text = te.field.text.trim().to_owned();
        match te.target {
            TextTarget::Briefing => {
                let t = text.trim_end().to_owned();
                self.def.briefing = (!t.is_empty()).then_some(t);
            }
            _ if text.is_empty() => {
                self.status = "A NAME CANNOT BE EMPTY".into();
                return;
            }
            TextTarget::Name => self.def.name = text,
            TextTarget::SideName(s) => self.def.sides[s].name = text,
            TextTarget::ObjectiveName(k) => {
                if self.def.objectives.iter().enumerate().any(|(i, o)| i != k && o.name == text) {
                    self.status = "ANOTHER OBJECTIVE HAS THAT NAME".into();
                    return;
                }
                self.rename_objective(k, &text);
            }
        }
        self.unsaved = true;
        self.status = "TEXT KEPT".into();
    }

    /// Rename objective `k`, and every place that names it (victory, AI tasks).
    fn rename_objective(&mut self, k: usize, new: &str) {
        let old = std::mem::replace(&mut self.def.objectives[k].name, new.to_owned());
        if let Some(v) = &mut self.def.victory
            && v.objective.as_deref() == Some(old.as_str())
        {
            v.objective = Some(new.to_owned());
        }
        for side in &mut self.def.sides {
            let Some(ai) = &mut side.ai else { continue };
            for t in &mut ai.tasks {
                let name = match &mut t.mission {
                    Mission::Attack { objective, .. } | Mission::Reserve { objective, .. } => Some(objective),
                    Mission::Defend { counterattack: Some(o), .. } => Some(o),
                    _ => None,
                };
                if let Some(n) = name
                    && *n == old
                {
                    *n = new.to_owned();
                }
            }
        }
    }

    pub(super) fn step_text(&mut self, f: Field, dir: i8) -> bool {
        match f {
            Field::TxObjective => {
                let n = self.def.objectives.len();
                if n == 0 {
                    self.status = "NO OBJECTIVE: O PLACES ONE".into();
                    return false;
                }
                let cur = self.objective_index().unwrap_or(0);
                let k = (cur as i64 + i64::from(dir)).rem_euclid(n as i64) as usize;
                self.text_obj = k;
                self.sel = Some(Sel::Objective(k));
                false
            }
            f => self.start_text(f),
        }
    }

    pub(super) fn value_text(&self, f: Field) -> String {
        let short = |s: &str, n: usize| {
            if s.chars().count() > n {
                format!("{}...", s.chars().take(n - 3).collect::<String>())
            } else {
                s.to_owned()
            }
        };
        match f {
            Field::TxName => short(&self.def.name, 26),
            Field::TxSideName => self.def.sides[self.side].name.clone(),
            Field::TxObjective => self.objective_index().map_or("NONE".into(), |k| self.def.objectives[k].name.clone()),
            Field::TxObjName => self.objective_index().map_or("-".into(), |k| self.def.objectives[k].name.clone()),
            Field::TxBriefing => match &self.def.briefing {
                Some(b) => format!("{} CHARS", b.chars().count()),
                None => "NONE".into(),
            },
            _ => String::new(),
        }
    }

    pub(super) fn lines_text(&self) -> Vec<(String, Rgba)> {
        vec![
            ("CLICK A TEXT ROW TO TYPE IN IT: ENTER KEEPS, ESC DROPS, CTRL+V PASTES".into(), style::TEXT_DIM),
            ("BRIEFING: ENTER = NEW LINE, CTRL+ENTER KEEPS".into(), style::TEXT_DIM),
        ]
    }

    /// The open field, over the panel (after the buttons are drawn).
    pub fn draw_overlay(&self, f: &mut Frame, ds: &DataSet) {
        let (Some(te), Some(r)) = (&self.text, self.text_frame(ds)) else { return };
        let blink = (self.blink * 2.0) as i64 % 2 == 0;
        if te.target == TextTarget::Briefing {
            f.rect(r.x, r.y - 20.0, r.w, 20.0, style::PANEL);
            f.text("BRIEFING   CTRL+ENTER KEEPS  ESC DROPS", r.x + 6.0, r.y - 16.0, style::FONT_S, style::AMBER);
        } else {
            f.rect(r.x - TEXT_LABEL_W, r.y, TEXT_LABEL_W, r.h, style::PANEL);
            let label = match te.target {
                TextTarget::Name => "NAME",
                TextTarget::SideName(_) => "SIDE NAME",
                _ => "OBJ NAME",
            };
            f.text(label, r.x - TEXT_LABEL_W + 6.0, r.y + 4.0, style::FONT_S, style::AMBER);
        }
        te.field.draw(f, r, style::FONT_S, blink);
    }
}

/// Width of the label drawn left of a single-line field.
const TEXT_LABEL_W: f32 = 82.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn press(ks: &[Key]) -> Input {
        Input { pressed: ks.to_vec(), screen: [1600.0, 900.0], ..Input::default() }
    }

    fn typed(s: &str) -> Input {
        Input { typed: s.chars().collect(), screen: [1600.0, 900.0], ..Input::default() }
    }

    #[test]
    fn typing_renames_the_objective_and_what_names_it() {
        let ds = DataSet::load(&test_data_dir()).expect("data");
        let mut def = DataSet::load_scenario(&test_data_dir(), "m5-hold-the-village").expect("scenario");
        let old = def.objectives[0].name.clone();
        def.victory = Some(VictoryDef {
            time_limit_s: 3600.0,
            objective: Some(old.clone()),
            attacker: 0,
            destroyed_fraction: 0.7,
            meeting: false,
        });
        let mut ed = ScenarioEditor::new(def, &ds);
        ed.page = Page::Text;
        ed.sel = Some(Sel::Objective(0));
        ed.start_text(Field::TxObjName);
        assert!(ed.editing());
        for _ in 0..old.len() {
            ed.edit_text(&press(&[Key::Backspace]), &ds);
        }
        ed.edit_text(&typed("RIDGE 2"), &ds);
        ed.edit_text(&press(&[Key::Enter]), &ds);
        assert!(!ed.editing());
        assert_eq!(ed.def.objectives[0].name, "RIDGE 2");
        assert_eq!(ed.def.victory.as_ref().and_then(|v| v.objective.as_deref()), Some("RIDGE 2"));
        for s in &ed.def.sides {
            if let Some(ai) = &s.ai {
                for t in &ai.tasks {
                    if let Mission::Attack { objective, .. } = &t.mission {
                        assert_ne!(objective, &old);
                    }
                }
            }
        }
    }

    #[test]
    fn escape_drops_and_an_empty_name_is_refused() {
        let ds = DataSet::load(&test_data_dir()).expect("data");
        let def = DataSet::load_scenario(&test_data_dir(), "m5-hold-the-village").expect("scenario");
        let name = def.name.clone();
        let mut ed = ScenarioEditor::new(def, &ds);
        ed.page = Page::Text;
        ed.start_text(Field::TxName);
        ed.edit_text(&typed("X"), &ds);
        ed.edit_text(&press(&[Key::Escape]), &ds);
        assert_eq!(ed.def.name, name);
        ed.start_text(Field::TxSideName);
        for _ in 0..30 {
            ed.edit_text(&press(&[Key::Backspace]), &ds);
        }
        ed.edit_text(&press(&[Key::Enter]), &ds);
        assert!(!ed.def.sides[0].name.is_empty(), "the old name stays");
    }

    #[test]
    fn briefing_takes_new_lines_and_ctrl_enter_keeps_it() {
        let ds = DataSet::load(&test_data_dir()).expect("data");
        let def = DataSet::load_scenario(&test_data_dir(), "m5-hold-the-village").expect("scenario");
        let mut ed = ScenarioEditor::new(def, &ds);
        ed.def.briefing = None;
        ed.start_text(Field::TxBriefing);
        ed.edit_text(&typed("SITUATION."), &ds);
        ed.edit_text(&press(&[Key::Enter]), &ds);
        ed.edit_text(&typed("MISSION."), &ds);
        assert!(ed.editing(), "plain Enter only breaks the line");
        let mut keep = press(&[Key::Enter]);
        keep.ctrl = true;
        ed.edit_text(&keep, &ds);
        assert_eq!(ed.def.briefing.as_deref(), Some("SITUATION.\nMISSION."));
    }
}
