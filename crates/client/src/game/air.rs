//! Air support on the game screen (plan AIR-SUPPORT §9, TODO AS8): the AIR SUPPORT panel with
//! REQUEST / ABORT / RTB per asset, the request tool (CAS target with mark and danger close, or
//! an attack-helicopter engagement area and battle position), the context-menu request, and the
//! map graphics: own aircraft with APP-6D air symbols, the attack run and its airspace
//! coordination corridor, the helicopter battle position and firing positions.
//!
//! Requests go out as `Command::RequestAir` over the side's net like any order; the aircrew's
//! answers come back as `Event::Air` (radio text in `game.rs`). Only the side's own asset views
//! and its picture are read (CLAUDE.md rule 3).

use sim::view::{AirAssetView, AirMark, AirRequest, AirStatus};

use super::ctx::MenuAct;
use super::*;
use crate::hud::MenuItem;

/// Engagement area radius of an attack-by-fire request from the map (m): about a company
/// position (the commander AI uses its doctrine's value).
pub const EA_RADIUS_M: f64 = 500.0;

/// AIR SUPPORT panel buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AirAct {
    Request(u32),
    Abort(u32),
    Return(u32),
}

const ROW_H: f32 = 16.0;
const BTN_H: f32 = 20.0;
/// Three text lines and a button row per asset.
const ASSET_H: f32 = 3.0 * ROW_H + BTN_H + 6.0;

/// The request a click at `at` makes: CAS on the point (no mark, the flight picks the heading),
/// or attack by fire into an engagement area round it (the team picks its battle position).
pub fn request_at(helicopter: bool, at: [f64; 2]) -> AirRequest {
    if helicopter {
        AirRequest::AttackByFire { centre: at, radius_m: EA_RADIUS_M, bp: None }
    } else {
        AirRequest::Cas { target: at, mark: AirMark::None, heading_deg: None, danger_close: false }
    }
}

pub fn mark_name(m: AirMark) -> &'static str {
    match m {
        AirMark::None => "NONE",
        AirMark::Smoke => "SMOKE",
        AirMark::Laser => "LASER",
    }
}

fn minutes(s: f64) -> String {
    format!("{:.0} MIN", (s / 60.0).ceil().max(1.0))
}

/// The asset's state in the panel (ON CALL, EN ROUTE 3 MIN, ON STATION 18 MIN PLAYTIME, ...).
pub fn status_text(a: &AirAssetView) -> String {
    let s = match a.status {
        AirStatus::OnCall => {
            format!("ON CALL · {} SORTIE{}", a.sorties_left, if a.sorties_left == 1 { "" } else { "S" })
        }
        AirStatus::EnRoute { eta_s } => format!("EN ROUTE, ON STATION IN {}", minutes(eta_s)),
        AirStatus::OnStation { left_s } => format!("ON STATION, {} PLAYTIME", minutes(left_s)),
        AirStatus::Returning => "RETURNING".into(),
        AirStatus::Rearming { ready_in_s } => format!("REARMING, {}", minutes(ready_in_s)),
        AirStatus::NotYet { from_s } => format!("AVAILABLE FROM H+{}", minutes(from_s)),
        AirStatus::Spent => "NO SORTIES LEFT".into(),
        AirStatus::Lost => "LOST".into(),
    };
    if a.lost > 0 && a.status != AirStatus::Lost { format!("{s} · LOST {}", a.lost) } else { s }
}

/// The task line: what the asset is working on.
pub fn task_text(a: &AirAssetView) -> String {
    match &a.task {
        Some(AirRequest::Cas { target, mark, danger_close, .. }) => {
            let mut t = format!("CAS {}", format::grid(*target));
            if *mark != AirMark::None {
                t.push_str(&format!(" MARK {}", mark_name(*mark)));
            }
            if *danger_close {
                t.push_str(" DANGER CLOSE");
            }
            t
        }
        Some(AirRequest::AttackByFire { centre, .. }) => format!("ATTACK BY FIRE, EA {}", format::grid(*centre)),
        None => a.load.clone(),
    }
}

/// Whether the asset can take a request now (the sim refuses the rest with a reason).
pub fn can_request(a: &AirAssetView) -> bool {
    matches!(a.status, AirStatus::OnCall | AirStatus::EnRoute { .. } | AirStatus::OnStation { .. })
}

impl Game {
    fn air_asset(&self, id: u32) -> Option<&AirAssetView> {
        self.picture().air.iter().find(|a| a.id == id)
    }

    /// The asset the next SHIFT+Y picks: after `after`, the next one that can take a request.
    fn next_air(&self, after: Option<u32>) -> Option<u32> {
        let air = &self.picture().air;
        let start = after.and_then(|id| air.iter().position(|a| a.id == id)).map_or(0, |i| i + 1);
        (0..air.len()).map(|k| &air[(start + k) % air.len()]).find(|a| can_request(a)).map(|a| a.id)
    }

    /// The asset ABORT and RTB act on without a click: the tool's, else the first one tasked.
    fn busy_air(&self) -> Option<u32> {
        if let Tool::RequestAir { asset, .. } = self.tool {
            return Some(asset);
        }
        self.picture().air.iter().find(|a| a.task.is_some()).map(|a| a.id)
    }

    /// SHIFT+Y / REQUEST: start the request tool, or move it on to the next asset.
    pub(super) fn air_tool(&mut self, asset: Option<u32>) {
        if self.picture().air.is_empty() {
            self.radio("NO AIR SUPPORT AVAILABLE.".into());
            return;
        }
        let cur = match self.tool {
            Tool::RequestAir { asset, .. } => Some(asset),
            _ => None,
        };
        let pick = asset.or_else(|| self.next_air(cur));
        match pick {
            Some(a) => self.tool = Tool::RequestAir { asset: a, mark: AirMark::None, danger: false, ea: None },
            None => self.radio("NO AIR ASSET CAN TAKE A REQUEST.".into()),
        }
    }

    /// A map click with the request tool: the CAS target, or the engagement area then the BP.
    pub(super) fn air_click(&mut self, world: [f64; 2]) {
        let Tool::RequestAir { asset, mark, danger, ea } = self.tool.clone() else { return };
        let Some(heli) = self.air_asset(asset).map(|a| a.helicopter) else {
            self.tool = Tool::None;
            return;
        };
        if heli {
            match ea {
                None => self.tool = Tool::RequestAir { asset, mark, danger, ea: Some(world) },
                Some(c) => {
                    self.send_air(
                        asset,
                        AirRequest::AttackByFire { centre: c, radius_m: EA_RADIUS_M, bp: Some(world) },
                    );
                    self.tool = Tool::None;
                }
            }
        } else {
            self.send_air(asset, AirRequest::Cas { target: world, mark, heading_deg: None, danger_close: danger });
            self.tool = Tool::None;
        }
    }

    /// ENTER with an engagement area placed: the team picks its own battle position.
    pub(super) fn air_send_without_bp(&mut self) -> bool {
        if let Tool::RequestAir { asset, ea: Some(c), .. } = self.tool {
            self.send_air(asset, AirRequest::AttackByFire { centre: c, radius_m: EA_RADIUS_M, bp: None });
            self.tool = Tool::None;
            return true;
        }
        false
    }

    /// Send a request over the net, with the radio call (terse, JP 3-09.3 brief elements).
    pub(super) fn send_air(&mut self, asset: u32, request: AirRequest) {
        let Some(cs) = self.air_asset(asset).map(|a| a.callsign.clone()) else { return };
        let text = match &request {
            AirRequest::Cas { target, mark, danger_close, .. } => {
                let mut t = format!("TO {cs}: IMMEDIATE CAS, GRID {}", format::grid(*target));
                if *mark != AirMark::None {
                    t.push_str(&format!(", MARK {}", mark_name(*mark)));
                }
                if *danger_close {
                    t.push_str(", DANGER CLOSE, I ACCEPT");
                }
                t + ", OVER."
            }
            AirRequest::AttackByFire { centre, bp, .. } => {
                let mut t = format!("TO {cs}: ATTACK BY FIRE, EA GRID {}", format::grid(*centre));
                if let Some(b) = bp {
                    t.push_str(&format!(", BP GRID {}", format::grid(*b)));
                }
                t + ", OVER."
            }
        };
        // Orders given in planning go out at H-hour: the panel, the map and ABORT show the
        // request until then (M15).
        if self.planning {
            self.air_planned.insert(asset, request.clone());
        }
        self.order(Command::RequestAir { asset, request });
        self.radio(text);
    }

    /// A request on the point as the context menu makes it (scripted checks: `--air`).
    pub fn request_air_at(&mut self, asset: u32, at: [f64; 2]) {
        if let Some(h) = self.air_asset(asset).map(|a| a.helicopter) {
            self.send_air(asset, request_at(h, at));
        }
    }

    pub(super) fn abort_air(&mut self, asset: Option<u32>) {
        // A request made in planning is still queued: abort it in the same queue (M15).
        let planned =
            asset.or_else(|| self.air_planned.keys().next().copied()).filter(|a| self.air_planned.contains_key(a));
        if let Some(a) = planned {
            self.air_planned.remove(&a);
            self.sim.retract(self.side, |c| matches!(c, Command::RequestAir { asset, .. } if *asset == a));
            let cs = self.air_asset(a).map_or("AIR".into(), |x| x.callsign.clone());
            self.radio(format!("TO {cs}: DISREGARD THE REQUEST."));
            return;
        }
        let Some(a) = asset.or_else(|| self.busy_air()) else {
            self.radio("NO AIR MISSION TO ABORT.".into());
            return;
        };
        let Some(cs) = self.air_asset(a).map(|x| x.callsign.clone()) else { return };
        self.order(Command::AbortAir { asset: a });
        self.radio(format!("TO {cs}: ABORT, ABORT, ABORT."));
    }

    pub(super) fn return_air(&mut self, asset: Option<u32>) {
        let Some(a) = asset.or_else(|| self.busy_air()) else {
            self.radio("NO AIR ASSET ON STATION.".into());
            return;
        };
        let Some(cs) = self.air_asset(a).map(|x| x.callsign.clone()) else { return };
        self.order(Command::ReturnAir { asset: a });
        self.radio(format!("TO {cs}: RETURN TO BASE."));
    }

    pub(super) fn air_act(&mut self, a: AirAct) {
        match a {
            AirAct::Request(id) => self.air_tool(Some(id)),
            AirAct::Abort(id) => self.abort_air(Some(id)),
            AirAct::Return(id) => self.return_air(Some(id)),
        }
    }

    /// `[` in the request tool: next mark (NONE, SMOKE, LASER).
    pub(super) fn air_cycle_mark(&mut self) {
        if let Tool::RequestAir { mark, .. } = &mut self.tool {
            *mark = match *mark {
                AirMark::None => AirMark::Smoke,
                AirMark::Smoke => AirMark::Laser,
                AirMark::Laser => AirMark::None,
            };
        }
    }

    /// `]` in the request tool: accept danger close or not.
    pub(super) fn air_toggle_danger(&mut self) {
        if let Tool::RequestAir { danger, .. } = &mut self.tool {
            *danger = !*danger;
        }
    }

    pub(super) fn air_prompt(&self) -> String {
        let Tool::RequestAir { asset, mark, danger, ea } = &self.tool else { return String::new() };
        let Some(a) = self.air_asset(*asset) else { return String::new() };
        if a.helicopter {
            match ea {
                None => format!(
                    "{} ({}): CLICK THE ENGAGEMENT AREA   TAB NEXT ASSET   (ESC CANCEL)",
                    a.callsign, a.type_name
                ),
                Some(_) => {
                    format!("{}: CLICK THE BATTLE POSITION, OR ENTER: THE TEAM CHOOSES   (ESC CANCEL)", a.callsign)
                }
            }
        } else {
            format!(
                "{} ({}) CAS: CLICK THE TARGET   [ MARK {}   ] DANGER CLOSE {}   TAB NEXT ASSET   (ESC CANCEL)",
                a.callsign,
                a.type_name,
                mark_name(*mark),
                if *danger { "ACCEPTED" } else { "NO" }
            )
        }
    }

    /// Command card while the request tool is up.
    pub(super) fn air_card(&self) -> Vec<(usize, Button<GameAction>)> {
        let Tool::RequestAir { asset, mark, danger, ea } = &self.tool else { return Vec::new() };
        let z = Rect::new(0.0, 0.0, 0.0, 0.0);
        let b = |label: &str, c: Cmd| Button::new(z, Look::Card, label, GameAction::Cmd(c));
        let heli = self.air_asset(*asset).is_some_and(|a| a.helicopter);
        let cs = self.air_asset(*asset).map_or(String::new(), |a| a.callsign.clone());
        let mut v = vec![
            (0, b("ASSET", Cmd::NextPlatoon).key("TAB").value(cs).tip("NEXT AIR ASSET THAT CAN TAKE A REQUEST")),
            (7, b("CANCEL", Cmd::Cancel).key("ESC").tip("CANCEL (RIGHT CLICK ALSO CANCELS)")),
        ];
        if heli {
            v.push((
                1,
                b("TEAM'S BP", Cmd::Send).key("ENTER").enabled(ea.is_some()).tip(
                    "SEND WITHOUT A BATTLE POSITION: THE TEAM CHOOSES FIRING POSITIONS MASKED FROM THE ENGAGEMENT AREA",
                ),
            ));
        } else {
            v.push((
                1,
                b("MARK", Cmd::RadiusDown)
                    .key("[")
                    .value(mark_name(*mark))
                    .tip("MARK: NONE (TALK-ON), SMOKE (A WP ROUND OR SMOKE NEAR THE TARGET), LASER (GROUND DESIGNATOR; LASER-GUIDED BOMBS)"),
            ));
            v.push((
                2,
                b("DANGER CLOSE", Cmd::RadiusUp)
                    .key("]")
                    .value(if *danger { "ACCEPT" } else { "NO" })
                    .active(*danger)
                    .tip("ACCEPT OWN TROOPS INSIDE THE WEAPONS' RISK-ESTIMATE DISTANCE (ATP 3-09.32); ELSE THE REQUEST IS REFUSED"),
            ));
        }
        v.into_iter()
            .map(|(i, mut btn)| {
                btn.tip = format!("REQUEST AIR: {}", btn.tip);
                (i, btn)
            })
            .collect()
    }

    /// The context-menu entry: a request on the point, one item per asset.
    pub(super) fn air_menu_item(&self, label: &str) -> MenuItem<MenuAct> {
        let air = &self.picture().air;
        let items: Vec<MenuItem<MenuAct>> = air
            .iter()
            .map(|a| {
                let it = MenuItem::new(
                    format!(
                        "{} ({}): {}",
                        a.callsign,
                        a.type_name,
                        if a.helicopter { "ATTACK BY FIRE" } else { "CAS" }
                    ),
                    MenuAct::RequestAirAt(a.id),
                )
                .value(status_text(a));
                if can_request(a) { it } else { it.disabled("NOT AVAILABLE") }
            })
            .collect();
        let m = MenuItem::submenu(label, items).key("SHIFT+Y");
        if air.is_empty() { m.disabled("NO AIR SUPPORT") } else { m }
    }

    /// Panel lines per asset (three each).
    fn air_lines(&self) -> Vec<[(String, Rgba); 3]> {
        self.picture()
            .air
            .iter()
            .map(|a| {
                let head = format!("{}  {} × {}", a.callsign, a.aircraft.len(), a.type_name);
                let colour = match a.status {
                    AirStatus::Lost | AirStatus::Spent => style::TEXT_DIM,
                    _ => style::TEXT,
                };
                // A request made in planning goes out at H-hour (M15).
                if let Some(r) = self.air_planned.get(&a.id) {
                    let what = format!("REQUESTED · GRID {}", format::grid(request_point(r)));
                    return [
                        (head, colour),
                        ("REQUESTED, GOES AT H-HOUR".into(), style::AMBER),
                        (what, style::TEXT_DIM),
                    ];
                }
                [(head, colour), (status_text(a), style::TEXT_DIM), (task_text(a), style::TEXT_DIM)]
            })
            .collect()
    }

    /// AIR SUPPORT panel, under the fire support panel.
    pub(super) fn air_panel(&self, roster_rows: f32) -> Option<Rect> {
        let n = self.picture().air.len() as f32;
        if n == 0.0 {
            return None;
        }
        let y = self.fire_panel(roster_rows).map_or(TOP_H + 8.0 + 24.0 + roster_rows * 24.0, |f| f.y + f.h + 4.0);
        Some(Rect::new(4.0, y, ROSTER_W + 4.0, 24.0 + n * ASSET_H))
    }

    pub(super) fn air_buttons(&self, roster_rows: f32) -> Vec<Button<GameAction>> {
        let Some(r) = self.air_panel(roster_rows) else { return Vec::new() };
        let w = (r.w - 16.0) / 3.0;
        let mut out = Vec::new();
        for (i, a) in self.picture().air.iter().enumerate() {
            let y = r.y + 22.0 + i as f32 * ASSET_H + 3.0 * ROW_H;
            let busy = a.task.is_some()
                || matches!(a.status, AirStatus::EnRoute { .. } | AirStatus::OnStation { .. })
                || self.air_planned.contains_key(&a.id);
            let tool = matches!(self.tool, Tool::RequestAir { asset, .. } if asset == a.id);
            let mk = |k: usize, label: &str, act: AirAct| {
                Button::new(
                    Rect::new(r.x + 4.0 + k as f32 * (w + 4.0), y, w, BTN_H),
                    Look::Row,
                    label,
                    GameAction::Air(act),
                )
            };
            out.push(mk(0, "REQUEST", AirAct::Request(a.id)).key("SHIFT+Y").enabled(can_request(a)).active(tool).tip(
                if a.helicopter {
                    "ATTACK HELICOPTERS: CLICK THE ENGAGEMENT AREA, THEN A BATTLE POSITION (OR ENTER)"
                } else {
                    "CLOSE AIR SUPPORT: CLICK THE TARGET ([ MARK, ] DANGER CLOSE); THE FLIGHT MUST FIND IT ITSELF"
                },
            ));
            out.push(mk(1, "ABORT", AirAct::Abort(a.id)).key("SHIFT+X").enabled(busy).tip(
                "ABORT, ABORT, ABORT: NO RELEASE ON THE PASS IN PROGRESS (JP 3-09.3); THE FLIGHT STAYS ON STATION",
            ));
            out.push(
                mk(2, "RTB", AirAct::Return(a.id))
                    .key("SHIFT+R")
                    .enabled(busy)
                    .tip("RETURN TO BASE: THE SORTIE ENDS; REARMED, THE ASSET IS ON CALL AGAIN IF IT HAS SORTIES LEFT"),
            );
        }
        out
    }

    pub(super) fn draw_air_panel(&self, f: &mut Frame, roster_rows: f32) {
        let Some(r) = self.air_panel(roster_rows) else { return };
        hud::panel(f, r);
        f.text("AIR SUPPORT", r.x + 8.0, r.y + 6.0, style::FONT, style::TEXT_DIM);
        for (i, lines) in self.air_lines().iter().enumerate() {
            for (k, (l, c)) in lines.iter().enumerate() {
                let y = r.y + 24.0 + i as f32 * ASSET_H + k as f32 * ROW_H;
                f.text(l, r.x + 8.0, y, style::FONT_S, *c);
            }
        }
    }

    /// Own aircraft and the graphics of their tasks (plan AIR-SUPPORT §9).
    pub(super) fn draw_air(&self, f: &mut Frame, cam: &Camera) {
        let pic = self.picture();
        // Requests made in planning: a dashed ring on the target until H-hour (M15).
        for (id, r) in &self.air_planned {
            let p = cam.to_screen(request_point(r));
            let rad = match r {
                AirRequest::AttackByFire { radius_m, .. } => ((*radius_m / cam.mpp) as f32).max(12.0),
                AirRequest::Cas { .. } => 14.0,
            };
            let n = 24;
            for k in (0..n).step_by(2) {
                let a0 = k as f32 / n as f32 * std::f32::consts::TAU;
                let a1 = (k + 1) as f32 / n as f32 * std::f32::consts::TAU;
                f.line(
                    [p[0] + rad * a0.cos(), p[1] + rad * a0.sin()],
                    [p[0] + rad * a1.cos(), p[1] + rad * a1.sin()],
                    1.5,
                    style::AMBER,
                );
            }
            let cs = pic.air.iter().find(|a| a.id == *id).map_or("AIR", |a| a.callsign.as_str());
            f.text(&format!("{cs} (H-HOUR)"), p[0] + rad + 4.0, p[1] - 6.0, style::FONT_S, style::AMBER);
        }
        for a in &pic.air {
            // Airspace coordination corridor and the attack run (JP 3-09.3 informal ACA).
            if let Some((from, to, hw)) = a.corridor {
                let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
                let len = dx.hypot(dy).max(1.0);
                let (nx, ny) = (-dy / len * hw, dx / len * hw);
                let c = Rgba(style::AMBER.0, style::AMBER.1, style::AMBER.2, 150);
                let corners = [
                    [from[0] + nx, from[1] + ny],
                    [to[0] + nx, to[1] + ny],
                    [to[0] - nx, to[1] - ny],
                    [from[0] - nx, from[1] - ny],
                ];
                for k in 0..4 {
                    dashed_world(f, cam, corners[k], corners[(k + 1) % 4], c);
                }
                let mid = cam.to_screen([(from[0] + to[0]) / 2.0 + nx, (from[1] + to[1]) / 2.0 + ny]);
                f.text(&format!("ACA {} CHECK FIRE", a.callsign), mid[0] + 4.0, mid[1] + 4.0, style::FONT_S, c);
            }
            match &a.task {
                Some(AirRequest::Cas { target, heading_deg, .. }) => {
                    let p = cam.to_screen(*target);
                    for (dx, dy) in [(-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (1.0, -1.0)] {
                        f.line(p, [p[0] + dx * 9.0, p[1] + dy * 9.0], 1.5, style::AMBER);
                    }
                    f.circle_lines(p, 12.0, style::AMBER);
                    f.text(&format!("CAS {}", a.callsign), p[0] + 14.0, p[1] - 14.0, style::FONT_S, style::AMBER);
                    // The run-in: from the IP side through the target to the egress (the
                    // corridor's axis while a pass is on; else the asked heading if any).
                    let run = a.corridor.map(|(from, to, _)| (from, to)).or_else(|| {
                        heading_deg.map(|h| {
                            let r = h.to_radians();
                            let d = [r.sin() * 3000.0, r.cos() * 3000.0];
                            ([target[0] - d[0], target[1] - d[1]], [target[0] + d[0] * 0.5, target[1] + d[1] * 0.5])
                        })
                    });
                    if let Some((from, to)) = run {
                        let (a0, t, b0) = (cam.to_screen(from), p, cam.to_screen(to));
                        f.line(a0, t, 1.5, style::AMBER);
                        dashed_world(f, cam, *target, to, style::AMBER);
                        arrow_head(f, a0, t, style::AMBER);
                        f.text("IP", a0[0] + 4.0, a0[1] + 4.0, style::FONT_S, style::AMBER);
                        f.text("EGRESS", b0[0] + 4.0, b0[1] + 4.0, style::FONT_S, style::AMBER);
                    }
                }
                Some(AirRequest::AttackByFire { centre, radius_m, .. }) => {
                    // Engagement area and the battle position with its firing positions.
                    let c = style::FRIENDLY;
                    let n = 40;
                    for k in 0..n {
                        if k % 2 == 0 {
                            let ang = |k: usize| k as f64 / n as f64 * std::f64::consts::TAU;
                            let p = |t: f64| [centre[0] + radius_m * t.sin(), centre[1] + radius_m * t.cos()];
                            f.line(cam.to_screen(p(ang(k))), cam.to_screen(p(ang(k + 1))), 1.5, style::AMBER);
                        }
                    }
                    let q = cam.to_screen(*centre);
                    f.text(&format!("EA {}", a.callsign), q[0] - 20.0, q[1] - 6.0, style::FONT_S, style::AMBER);
                    if !a.positions.is_empty() {
                        let n = a.positions.len() as f64;
                        let mid = [
                            a.positions.iter().map(|p| p[0]).sum::<f64>() / n,
                            a.positions.iter().map(|p| p[1]).sum::<f64>() / n,
                        ];
                        let r = a.positions.iter().map(|p| dist(*p, mid)).fold(0.0, f64::max) + 150.0;
                        symbols::battle_position(
                            f,
                            cam,
                            mid,
                            r,
                            ai::drive::bearing(mid, *centre),
                            &format!("BP {}", a.callsign),
                            a.aircraft.iter().any(|x| x.active),
                        );
                        for p in &a.positions {
                            let s = cam.to_screen(*p);
                            f.rect_lines(s[0] - 3.0, s[1] - 3.0, 6.0, 6.0, c);
                            f.text("FP", s[0] + 5.0, s[1] - 2.0, style::FONT_S, c);
                        }
                    }
                }
                None => {}
            }
            for x in a.aircraft.iter().filter(|x| x.active) {
                let p = cam.to_screen(x.pos);
                let col = if x.condition == Condition::Operational { style::FRIENDLY } else { style::AMBER };
                symbols::aircraft(f, p, col, true, a.helicopter);
                symbols::heading_staff(f, p, x.heading, if a.helicopter { 8.0 } else { 18.0 }, col);
                f.text(
                    &format!("{} {} {:.0}M", a.callsign, x.activity, x.alt),
                    p[0] + 16.0,
                    p[1] - 5.0,
                    style::FONT_S,
                    col,
                );
            }
        }
    }
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn dashed_world(f: &mut Frame, cam: &Camera, a: [f64; 2], b: [f64; 2], c: Rgba) {
    let (p, q) = (cam.to_screen(a), cam.to_screen(b));
    let len = (q[0] - p[0]).hypot(q[1] - p[1]);
    let n = ((len / 8.0) as usize).max(1);
    for k in (0..n).step_by(2) {
        let (t0, t1) = (k as f32 / n as f32, ((k + 1) as f32 / n as f32).min(1.0));
        f.line(
            [p[0] + (q[0] - p[0]) * t0, p[1] + (q[1] - p[1]) * t0],
            [p[0] + (q[0] - p[0]) * t1, p[1] + (q[1] - p[1]) * t1],
            1.0,
            c,
        );
    }
}

fn arrow_head(f: &mut Frame, from: P2, to: P2, c: Rgba) {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let len = dx.hypot(dy).max(1.0);
    let (ux, uy) = (dx / len, dy / len);
    for s in [-1.0f32, 1.0] {
        let q = [to[0] - ux * 10.0 + s * uy * 5.0, to[1] - uy * 10.0 - s * ux * 5.0];
        f.line(to, q, 1.5, c);
    }
}

/// The point a request is aimed at (CAS target, engagement-area centre).
pub(super) fn request_point(r: &AirRequest) -> [f64; 2] {
    match r {
        AirRequest::Cas { target, .. } => *target,
        AirRequest::AttackByFire { centre, .. } => *centre,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(status: AirStatus, task: Option<AirRequest>) -> AirAssetView {
        AirAssetView {
            id: 0,
            callsign: "HOG".into(),
            type_name: "A-10A".into(),
            helicopter: false,
            status,
            sorties_left: 1,
            aircraft: Vec::new(),
            lost: 0,
            load: "ANTI-ARMOUR".into(),
            task,
            corridor: None,
            positions: Vec::new(),
            base: [0.0, 0.0],
        }
    }

    #[test]
    fn panel_text_is_terse_and_complete() {
        assert_eq!(status_text(&view(AirStatus::OnCall, None)), "ON CALL · 1 SORTIE");
        assert_eq!(status_text(&view(AirStatus::EnRoute { eta_s: 130.0 }, None)), "EN ROUTE, ON STATION IN 3 MIN");
        assert_eq!(status_text(&view(AirStatus::OnStation { left_s: 1080.0 }, None)), "ON STATION, 18 MIN PLAYTIME");
        let mut v = view(AirStatus::Rearming { ready_in_s: 1200.0 }, None);
        v.lost = 1;
        assert_eq!(status_text(&v), "REARMING, 20 MIN · LOST 1");
        let cas =
            AirRequest::Cas { target: [3000.0, 1500.0], mark: AirMark::Smoke, heading_deg: None, danger_close: true };
        assert!(task_text(&view(AirStatus::OnCall, Some(cas))).ends_with("MARK SMOKE DANGER CLOSE"));
        assert_eq!(task_text(&view(AirStatus::OnCall, None)), "ANTI-ARMOUR");
        assert!(can_request(&view(AirStatus::OnStation { left_s: 1.0 }, None)));
        assert!(!can_request(&view(AirStatus::Returning, None)));
    }

    #[test]
    fn a_map_request_suits_the_asset() {
        assert!(matches!(request_at(true, [1.0, 2.0]), AirRequest::AttackByFire { bp: None, .. }));
        assert!(matches!(
            request_at(false, [1.0, 2.0]),
            AirRequest::Cas { danger_close: false, mark: AirMark::None, .. }
        ));
    }
}
