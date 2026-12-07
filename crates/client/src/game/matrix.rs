//! Execution matrix (TODO G5; FM 6-0 (2022) App. D, execution matrix): one row per own platoon,
//! one column per phase. Phases are H-HOUR and then each code word in the order the plans first
//! wait on it; a platoon's checkpoints fall in the phase of the last code word it waited for.
//! Read-only, from the side's picture and the player's drafts (CLAUDE.md rule 3).

use sim::view::{Plan, TriggerCondition};

use super::*;

/// Width of the matrix panel's platoon column (px).
const NAME_W: f32 = 70.0;
const ROW_LINE_H: f32 = 14.0;

/// The matrix: phase names and, per platoon, its callsign and the lines of each phase cell.
pub struct Matrix {
    pub phases: Vec<String>,
    pub rows: Vec<(String, Vec<Vec<String>>)>,
}

impl Game {
    /// The plan shown for platoon `p`: its draft, else its running plan.
    fn matrix_plan(&self, p: PlatoonId) -> Option<(Plan, bool)> {
        if let Some(d) = self.plan.as_ref().filter(|d| d.platoon == p).or_else(|| self.parked.get(&p)) {
            return Some((d.plan.clone(), true));
        }
        if let Some(pv) = self.picture().platoon(p).and_then(|v| v.plan.as_ref()) {
            return Some((pv.plan.clone(), false));
        }
        // Sent, not yet in the picture (the radio delay, or the planning phase).
        self.graphics.iter().filter(|g| g.platoon == Some(p)).find_map(|g| match &g.kind {
            GraphicKind::Plan { plan } if !plan.steps.is_empty() => Some((plan.clone(), false)),
            _ => None,
        })
    }

    pub(super) fn matrix(&self) -> Matrix {
        let pic = self.picture();
        let mut words: Vec<u8> = Vec::new();
        let plans: Vec<(PlatoonId, Option<(Plan, bool)>)> =
            pic.platoons.iter().map(|v| (v.id, self.matrix_plan(v.id))).collect();
        for (_, plan) in &plans {
            for s in plan.iter().flat_map(|(p, _)| &p.steps) {
                for c in s.wait.iter().flat_map(|w| &w.conditions) {
                    if let TriggerCondition::CodeWord { word } = c
                        && !words.contains(word)
                    {
                        words.push(*word);
                    }
                }
            }
        }
        let mut phases = vec!["H-HOUR".to_owned()];
        phases.extend(words.iter().map(|w| format!("ON {}", self.code_word_name(*w))));
        let mut rows = Vec::new();
        for (p, plan) in plans {
            let mut cells = vec![Vec::new(); phases.len()];
            match plan {
                None => {
                    let task = pic.platoon(p).map_or(String::new(), |v| v.task.clone());
                    cells[0].push(task);
                }
                Some((plan, draft)) => {
                    if draft {
                        cells[0].push("(DRAFT)".into());
                    }
                    let mut phase = 0;
                    for (i, s) in plan.steps.iter().enumerate() {
                        let mut line = format!("CP {}", i + 1);
                        if !s.actions.is_empty() {
                            line.push_str(&format!(": {}", self.actions_text(&s.actions)));
                        }
                        if let Some(w) = &s.wait {
                            line.push_str(&format!(", WAIT {}", self.condition_set_text(w)));
                        }
                        cells[phase].push(line);
                        if let Some(b) = &s.branch {
                            let to = plan.index_of(b.goto).map_or("?".into(), |k| format!("{}", k + 1));
                            cells[phase].push(format!("  IF {} > CP {to}", self.condition_set_text(&b.when)));
                        }
                        let word = s.wait.iter().flat_map(|w| &w.conditions).find_map(|c| match c {
                            TriggerCondition::CodeWord { word } => words.iter().position(|w| w == word),
                            _ => None,
                        });
                        if let Some(k) = word {
                            phase = k + 1;
                            if !s.on_release.is_empty() {
                                cells[phase].push(format!("CP {}: {}", i + 1, self.actions_text(&s.on_release)));
                            }
                        }
                    }
                }
            }
            rows.push((self.platoon_cs(p), cells));
        }
        Matrix { phases, rows }
    }

    /// The matrix panel over the map (CTRL+M or MATRIX).
    pub(super) fn draw_matrix(&self, f: &mut Frame, screen: P2) {
        let m = self.matrix();
        // Between the roster (left) and the selection panel (right).
        let x = ROSTER_W + 16.0;
        let w = (screen[0] - x - 340.0).max(400.0);
        let col_w = (w - NAME_W - 20.0) / m.phases.len() as f32;
        let fit = |f: &Frame, s: &str| {
            let mut t = s.to_owned();
            while !t.is_empty() && f.text_width(&t, style::FONT) > col_w - 8.0 {
                t.pop();
            }
            t
        };
        let heights: Vec<f32> = m
            .rows
            .iter()
            .map(|(_, cells)| cells.iter().map(Vec::len).max().unwrap_or(1).max(1) as f32 * ROW_LINE_H + 8.0)
            .collect();
        let h = (60.0 + heights.iter().sum::<f32>()).min(screen[1] - TOP_H - 60.0);
        let y = TOP_H + 40.0;
        hud::panel(f, Rect::new(x, y, w, h));
        f.text("EXECUTION MATRIX", x + 10.0, y + 8.0, style::FONT_S, style::AMBER);
        let note = "CTRL+M CLOSES";
        f.text(note, x + w - 10.0 - f.text_width(note, style::FONT), y + 10.0, style::FONT, style::TEXT_DIM);
        let mut ry = y + 30.0;
        for (k, ph) in m.phases.iter().enumerate() {
            let cx = x + 10.0 + NAME_W + k as f32 * col_w;
            f.text(&fit(f, ph), cx, ry, style::FONT, style::TEXT);
        }
        ry += 18.0;
        for ((name, cells), rh) in m.rows.iter().zip(&heights) {
            if ry + rh > y + h {
                break;
            }
            f.line([x + 6.0, ry - 3.0], [x + w - 6.0, ry - 3.0], 1.0, style::PANEL_EDGE);
            f.text(name, x + 10.0, ry, style::FONT, style::FRIENDLY);
            for (k, cell) in cells.iter().enumerate() {
                let cx = x + 10.0 + NAME_W + k as f32 * col_w;
                for (j, l) in cell.iter().enumerate() {
                    f.text(&fit(f, l), cx, ry + j as f32 * ROW_LINE_H, style::FONT, style::TEXT_DIM);
                }
            }
            ry += rh;
        }
    }
}
