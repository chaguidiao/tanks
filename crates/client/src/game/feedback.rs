//! Feedback and feedforward (docs/plans/archive/CONTROL-UX.md §5.6): the top-bar hold state, the hold
//! ring and the mouse hint line. The hint is built from the same state the click handling
//! reads, so it says what the next click will do.

use super::ctx::MenuTarget;
use super::*;

/// Radio and tooltip wording when no burst is in the picture. The window is `sim::IMPACT_VIEW_M`.
pub(super) const NO_BURST_OBSERVED: &str = "NO ROUNDS OBSERVED TO ADJUST (BURSTS WITHIN 1.5 KM OF OWN UNITS ONLY).";
pub(super) const NO_FIRE_SUPPORT: &str = "NO FIRE SUPPORT AVAILABLE.";

/// Tooltip of the ADJUST button: says why it is greyed out, else what it does.
pub(super) fn adjust_tip(burst_seen: bool, battery: bool) -> String {
    if !battery {
        format!("ADJUST FIRE: {}", NO_FIRE_SUPPORT.trim_end_matches('.'))
    } else if !burst_seen {
        format!("ADJUST FIRE: NO OBSERVED BURSTS (WITHIN {:.1} KM OF OWN UNITS)", sim::IMPACT_VIEW_M / 1000.0)
    } else {
        "ADJUST FIRE: CLICK WHERE THE LAST OBSERVED ROUNDS SHOULD HAVE LANDED; THE BATTERY SHIFTS ITS AIM AND FIRES AGAIN WITH A SHORT DELAY".to_owned()
    }
}

/// Ring radius (px) and arc segments of the right-button hold ring.
const RING_R: f32 = 16.0;
const RING_SEGS: usize = 28;

impl Game {
    /// Why `pause_on_menu` holds the clock, if it does (shown in the top bar).
    pub(super) fn hold_reason(&self) -> Option<&'static str> {
        if self.paused || self.planning || !self.pause_on_menu {
            return None;
        }
        if self.menu.is_some() {
            Some("MENU")
        } else if self.plan.is_some() {
            Some("EDIT")
        } else {
            None
        }
    }

    /// Hold ring around the cursor while the right button is held: fills over the hold time.
    pub(super) fn draw_hold_ring(&self, f: &mut Frame) {
        let Some((at, frac)) = self.rmb_hold() else { return };
        f.circle_lines(at, RING_R, style::TEXT_DIM);
        let n = ((frac * RING_SEGS as f32).ceil() as usize).min(RING_SEGS);
        let pt = |k: usize| {
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * (k as f32 / RING_SEGS as f32).min(frac);
            [at[0] + RING_R * a.cos(), at[1] + RING_R * a.sin()]
        };
        for k in 0..n {
            f.line(pt(k), pt(k + 1), 3.0, style::AMBER);
        }
    }

    /// Mouse hint line for the cursor at `inp.mouse`.
    pub(super) fn compute_hint(&self, inp: &Input, cam: &Camera, over_ui: bool) -> String {
        if over_ui || self.menu.is_some() || self.aar.is_some() {
            return String::new();
        }
        let tool = match &self.tool {
            Tool::Move => Some("LMB MOVE HERE · RMB / ESC CANCEL".to_owned()),
            Tool::MoveGraphic { id } => Some(format!(
                "LMB PUT {} DOWN HERE · RMB / ESC CANCEL",
                self.picture().graphic(*id).map_or("THE GRAPHIC".into(), |g| g.label.clone())
            )),
            Tool::Engage => Some("LMB ENGAGE CONTACT · RMB / ESC CANCEL".to_owned()),
            Tool::SmokeRound => Some("LMB FIRE SMOKE ROUND HERE · RMB / ESC CANCEL".to_owned()),
            Tool::CallFire => Some(format!(
                "LMB CALL FIRE ({}) HERE · Y {} · RMB / ESC CANCEL",
                super::fire_kind_name(self.fire_kind),
                self.fire_kind_cycle()
            )),
            Tool::AdjustFire => Some("LMB ADJUST FIRE TO HERE · RMB / ESC CANCEL".to_owned()),
            Tool::RequestAir { ea: None, .. } => Some("LMB AIR TARGET / ENGAGEMENT AREA · RMB / ESC CANCEL".to_owned()),
            Tool::RequestAir { .. } => {
                Some("LMB HELICOPTER BATTLE POSITION · ENTER TEAM CHOOSES · RMB / ESC CANCEL".to_owned())
            }
            Tool::BattlePosition { centre: None } => Some("LMB PLACE BP CENTRE · RMB CANCEL · [ ] RADIUS".to_owned()),
            Tool::BattlePosition { .. } => Some("LMB SET THREAT DIRECTION · RMB CANCEL · [ ] RADIUS".to_owned()),
            Tool::OccupyBuilding => Some("LMB BUILDING TO OCCUPY · RMB / ESC CANCEL".to_owned()),
            Tool::Viewshed => Some("LMB VIEWSHED FROM HERE · V / ESC CLOSE".to_owned()),
            Tool::Los { .. } => Some("LMB PLACE LOS POINT · ESC CLOSE".to_owned()),
            Tool::Graphic { kind: DrawKind::PhaseLine, .. } => {
                Some("LMB ADD POINT · ENTER FINISH · BKSP UNDO · RMB / ESC CANCEL".to_owned())
            }
            Tool::Graphic { .. } => Some("LMB PLACE · RMB / ESC CANCEL".to_owned()),
            Tool::PlanCp => {
                let k = self.plan.as_ref().map_or(1, |d| d.plan.steps.len() + 1);
                Some(format!("LMB ADD CP {k} · LMB DRAG CP MOVES IT · RMB CP MENU · ESC STOP ADDING"))
            }
            Tool::PlanPick { pick, .. } => Some(format!("LMB {} · RMB / ESC CANCEL", pick.prompt())),
            Tool::BuildObstacle { a: None, .. } => Some("LMB ONE END OF THE OBSTACLE · RMB / ESC CANCEL".to_owned()),
            Tool::BuildObstacle { .. } => Some("LMB OTHER END: BUILD · RMB ONE BACK · ESC CANCEL".to_owned()),
            Tool::None => None,
        };
        if let Some(t) = tool {
            let kb = !matches!(self.tool, Tool::Viewshed);
            return if kb { format!("{t} · CTRL+ARROWS CURSOR · CTRL+SPACE PLACE") } else { t };
        }
        let cp_no = |id: u16| self.shown_plan().and_then(|(_, pl, ..)| pl.index_of(id)).map_or(0, |i| i + 1);
        let who = self.addressee().map(|to| self.addressee_cs(to));
        match self.menu_target(cam, inp.mouse) {
            MenuTarget::PlanCp(id) => {
                let k = cp_no(id);
                format!("LMB SELECT CP {k} · LMB DRAG MOVES CP {k} · RMB CP {k} MENU · DEL DELETES")
            }
            MenuTarget::PlanLeg(id) => {
                let k = cp_no(id);
                format!("RMB LEG TO CP {k} MENU: INSERT CP OR SET THE LEG · LMB SELECT")
            }
            MenuTarget::Unit(_) => "LMB SELECT · RMB UNIT MENU".into(),
            MenuTarget::Contact(_) => match who {
                Some(w) => format!("RMB CONTACT MENU · CTRL+RMB {w} ENGAGE"),
                None => "RMB CONTACT MENU".into(),
            },
            MenuTarget::Graphic(_) => "RMB GRAPHIC MENU: MOVE TO, CALL FIRE, MOVE / RESIZE / TURN, DELETE".into(),
            MenuTarget::Trigger(_) => String::new(),
            MenuTarget::AirTarget(_) => "RMB AIR TARGET MENU: ABORT".into(),
            MenuTarget::Ground => match who {
                None => "LMB SELECT · LMB DRAG BOX SELECT · RMB MENU".into(),
                Some(w) => {
                    let replaces = self.sel_platoon.is_some_and(|p| self.shown_plan().is_some_and(|s| s.0 == p));
                    let tail = if replaces { " (REPLACES PLAN)" } else { "" };
                    let k = self.append_index();
                    format!("RMB MOVE {w}{tail} · SHIFT+RMB ADD CP {k} · HOLD RMB MENU · LMB SELECT")
                }
            },
        }
    }

    /// Draw the hint line just above the bottom band.
    pub(super) fn draw_hint(&self, f: &mut Frame, screen: P2) {
        if self.hint.is_empty() {
            return;
        }
        let y = hud::band_y(screen) - 22.0;
        let w = f.text_width(&self.hint, style::FONT_S) + 20.0;
        f.rect(0.0, y, w, 20.0, Rgba(style::PANEL.0, style::PANEL.1, style::PANEL.2, 215));
        f.text(&self.hint, 10.0, y + 3.0, style::FONT_S, style::TEXT);
    }

    /// Number the next appended checkpoint would get.
    pub(super) fn append_index(&self) -> usize {
        if self.sel_platoon.is_none() {
            return self.draft.len() + 1;
        }
        self.platoon_points().len() + 1
    }

    /// The selected platoon's current orders as points: the plan's checkpoints, else its route.
    fn platoon_points(&self) -> Vec<[f64; 2]> {
        if let Some((_, plan, ..)) = self.shown_plan() {
            return plan.steps.iter().map(|s| s.at).collect();
        }
        self.sel_platoon.and_then(|p| self.picture().platoon(p)).map_or(Vec::new(), |v| v.waypoints.clone())
    }

    /// The point a right click would order to, when the cursor is on plain ground with a
    /// selection and nothing else (tool, menu, hold) is using it.
    pub(super) fn compute_ghost(&self, inp: &Input, cam: &Camera, over_ui: bool) -> Option<[f64; 2]> {
        let idle = self.tool == Tool::None
            && self.menu.is_none()
            && self.rmb.is_none()
            && self.aar.is_none()
            && !self.end_panel_open;
        if !idle || over_ui || self.addressee().is_none() || self.menu_target(cam, inp.mouse) != MenuTarget::Ground {
            return None;
        }
        Some(cam.to_world(inp.mouse))
    }

    /// Where the ghost order starts: the last checkpoint with Shift, else the selection.
    fn ghost_from(&self) -> Option<[f64; 2]> {
        if self.shift_held {
            if self.sel_platoon.is_some() {
                if let Some(at) = self.platoon_points().last() {
                    return Some(*at);
                }
            } else if let Some(at) = self.draft.last() {
                return Some(*at);
            }
        }
        self.selection_centre()
    }

    /// Faint line from the order's start to the cursor, with length, time and what it would do
    /// to the current orders.
    pub(super) fn draw_ghost(&self, f: &mut Frame, cam: &Camera) {
        let (Some(to), Some(from)) = (self.ghost, self.ghost_from()) else { return };
        let col = Rgba(style::ROUTE_DRAFT.0, style::ROUTE_DRAFT.1, style::ROUTE_DRAFT.2, 120);
        route_line(f, cam, &[from, to], col, true);
        let len = ((to[0] - from[0]).powi(2) + (to[1] - from[1]).powi(2)).sqrt();
        let mut text = format::distance(len);
        if let Some(t) = self.ghost_time(from, to) {
            text.push_str(&format!(" · ~{}:{:02}", t as u64 / 60, t as u64 % 60));
        }
        let replaces = !self.shift_held && self.sel_platoon.is_some() && !self.platoon_points().is_empty();
        // Off the map the order would be refused: say so instead of a distance (playtest
        // 2026-12-09 M5).
        let off = !self.on_map(to);
        if off {
            text = "OFF THE MAP: ORDER REFUSED".into();
        } else if replaces {
            text.push_str(" · REPLACES PLAN");
        } else if self.shift_held {
            text.push_str(&format!(" · ADD CP {}", self.append_index()));
        }
        let q = cam.to_screen(to);
        let w = f.text_width(&text, style::FONT_S) + 8.0;
        // Keep the label on screen: left of the cursor near the right edge.
        let x = if q[0] + 14.0 + w > cam.screen[0] - 4.0 { q[0] - 14.0 - w } else { q[0] + 14.0 };
        f.rect(x, q[1] + 10.0, w, 14.0, style::PANEL);
        let col = if off {
            style::HOSTILE
        } else if replaces {
            style::AMBER
        } else {
            style::TEXT_DIM
        };
        f.text(&text, x + 4.0, q[1] + 12.0, style::FONT_S, col);
    }

    /// Straight-line travel time of the selection's lead vehicle (an estimate: no pathfinding).
    fn ghost_time(&self, from: [f64; 2], to: [f64; 2]) -> Option<f64> {
        let pic = self.picture();
        let (id, avoid) = match (self.sel_platoon, self.sel_unit) {
            (Some(p), _) => {
                let v = pic.platoon(p)?;
                (*v.members.first()?, v.unsupported && v.built_up == sim::view::BuiltUp::Avoid)
            }
            (None, u) => (u?, false),
        };
        let u = pic.unit(id)?;
        // The raster the platoon AI plans on (round built-up ground for unsupported tanks).
        let speed = self.sim.planning_speed(pic.side, &u.vehicle_id, avoid)?;
        let rt = terrain::path::segment_time(speed, self.sim.map().manifest.cell_size_m, from, to)?;
        Some(rt)
    }

    /// DRAFT strip above the command card: SEND / REVERT / UNDO for the selected platoon's draft.
    pub(super) fn strip_buttons(&self, screen: P2) -> Vec<Button<GameAction>> {
        let Some(d) = &self.plan else { return Vec::new() };
        let z = Rect::new(0.0, 0.0, 0.0, 0.0);
        let b = |label: &str, c: Cmd| Button::new(z, Look::Bar, label, GameAction::Cmd(c));
        let n = d.plan.steps.len();
        let mut items = vec![
            b("SEND", Cmd::Send)
                .key("ENTER")
                .enabled(n > 0)
                .colour(style::AMBER)
                .tip("SEND THE PLAN TO THE PLATOON (ONE RADIO ORDER)"),
            b(if self.revert_armed { "REVERT: CONFIRM" } else { "REVERT" }, Cmd::PlanRevert)
                .active(self.revert_armed)
                .tip("DROP THE WHOLE DRAFT (THE PLATOON KEEPS ITS ORDERS); ASKS AGAIN AFTER SEVERAL EDITS. ESC NEVER DROPS A DRAFT"),
            b("CLEAR", Cmd::PlanClear)
                .enabled(n > 0)
                .tip("REMOVE ALL CHECKPOINTS AND PLAN FROM SCRATCH (A NEW DRAFT STARTS FROM THE CURRENT ROUTE); CTRL+Z RESTORES"),
            b("UNDO", Cmd::Undo).key("CTRL+Z").enabled(d.changes() > 0).tip("UNDO THE LAST DRAFT EDIT"),
        ];
        if d.can_redo() {
            items.push(b("REDO", Cmd::Redo).key("CTRL+Y").tip("REDO THE EDIT UNDONE LAST"));
        }
        let total: f32 = hud::bar_width(&items) + 4.0 * items.len() as f32;
        let right = hud::card_frame(screen);
        let mut out = Vec::new();
        let x = right.x + right.w - total;
        hud::bar_row(&mut out, x, items);
        let y = hud::band_y(screen) - 26.0;
        for b in &mut out {
            b.r.y = y;
        }
        out
    }

    pub(super) fn draw_strip_text(&self, f: &mut Frame, screen: P2) {
        let Some(d) = &self.plan else { return };
        let Some(first) = self.strip_buttons(screen).first().map(|b| b.r) else { return };
        let k = d.changes();
        let text = format!("DRAFT · {k} CHANGE{}", if k == 1 { "" } else { "S" });
        let w = f.text_width(&text, style::FONT_S) + 16.0;
        f.rect(first.x - w - 8.0, first.y, w, first.h, style::PANEL);
        f.text(&text, first.x - w, first.y + 6.0, style::FONT_S, style::AMBER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjust_tip_names_the_reason_it_is_unavailable() {
        assert!(adjust_tip(false, true).contains("NO OBSERVED BURSTS (WITHIN 1.5 KM OF OWN UNITS)"));
        assert!(adjust_tip(true, false).contains("NO FIRE SUPPORT"));
        assert!(adjust_tip(true, true).contains("CLICK WHERE"));
        assert!(NO_BURST_OBSERVED.contains("1.5 KM"), "radio text matches the window");
    }
}
