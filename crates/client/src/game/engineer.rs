//! Obstacles built during the battle by an engineer platoon (TODO D12; FM 90-7 (1994) ch. 2:
//! engineer squads emplace obstacles along the line the commander sites). BUILD OBST takes the
//! ENG SMOKE cell (E) of the card when a platoon with engineer squads is selected: a list of the
//! kinds engineers can build, then a click at each end of the line, like the scenario editor.
//! The game core does the rest (`Command::BuildObstacle`): the squads walk to their stretches,
//! the card shows BUILDING OBSTACLE n %, and the radio reports the obstacle built.

use hud::{MenuItem, PopupMenu};
use sim::Command;
use sim::view::PlatoonId;

use super::ctx::MenuAct;
use super::*;

/// Shorter lines are not worth building (the game core refuses under 5 m).
const MIN_LINE_M: f64 = 10.0;

impl Game {
    /// The selected platoon, if it has engineer squads that can build obstacles.
    pub(crate) fn engineer_platoon(&self) -> Option<PlatoonId> {
        let p = self.sel_platoon?;
        let pic = self.picture();
        let ds = self.sim.data();
        let pv = pic.platoon(p)?;
        pv.members
            .iter()
            .filter_map(|m| pic.unit(*m))
            .filter_map(|u| u.squad.as_ref())
            .any(|s| !s.ineffective && ds.squad(&s.type_id).is_some_and(|d| d.engineer))
            .then_some(p)
    }

    /// The selected platoon, if one of its bridge layers has its bridge down (TODO D13).
    pub(crate) fn bridge_platoon(&self) -> Option<PlatoonId> {
        let p = self.sel_platoon?;
        let pic = self.picture();
        let pv = pic.platoon(p)?;
        pv.members
            .iter()
            .filter_map(|m| pic.unit(*m))
            .any(|u| u.kit_ability.is_some_and(|k| k.bridge_laid))
            .then_some(p)
    }

    /// RETRIEVE BRIDGE pressed: the game core sends the bridge layer to the nearer end.
    pub(super) fn retrieve_bridge_pressed(&mut self) {
        let Some(p) = self.bridge_platoon() else {
            self.radio("NO BRIDGE LAID.".into());
            return;
        };
        let cs = self.picture().platoon(p).map(|v| v.callsign.clone()).unwrap_or_default();
        self.order(Command::RetrieveBridge { platoon: p });
        self.radio(format!("TO {cs}: RECOVER YOUR BRIDGE."));
    }

    /// Obstacle kinds engineers build during the battle (those with a building time): (id, name,
    /// minutes per 100 m).
    pub(crate) fn buildable_obstacles(&self) -> Vec<(String, String, f64)> {
        self.sim
            .data()
            .obstacles
            .kinds
            .iter()
            .filter_map(|k| k.build_s_per_100m.as_ref().map(|s| (k.id.clone(), k.name.clone(), s.get() / 60.0)))
            .collect()
    }

    /// BUILD OBST pressed: one kind goes straight to the placing tool, several open the list.
    pub(super) fn build_obstacle_pressed(&mut self) {
        if self.engineer_platoon().is_none() {
            self.radio("NO ENGINEERS SELECTED.".into());
            return;
        }
        if matches!(self.tool, Tool::BuildObstacle { .. }) {
            self.tool = Tool::None;
            return;
        }
        let kinds = self.buildable_obstacles();
        match kinds.len() {
            0 => self.radio("NO OBSTACLE KIND TO BUILD.".into()),
            1 => self.tool = Tool::BuildObstacle { kind: kinds[0].0.clone(), a: None },
            _ => self.build_request = true,
        }
    }

    pub(super) fn open_build_menu(&mut self, inp: &Input) {
        if !std::mem::take(&mut self.build_request) {
            return;
        }
        let items = self.build_items(false);
        let r = hud::card_cell(inp.screen, BUILD_CELL);
        self.menu = Some(PopupMenu::new([r.x, r.y], "BUILD OBSTACLE · KIND", items));
        self.menu_world = [0.0, 0.0];
    }

    /// The kind list: from the card (`here` false: click both ends) or the map's context menu
    /// (`here`: the line starts at the menu point).
    pub(super) fn build_items(&self, here: bool) -> Vec<MenuItem<MenuAct>> {
        self.buildable_obstacles()
            .into_iter()
            .enumerate()
            .map(|(k, (id, name, min))| {
                let it = MenuItem::new(name, MenuAct::BuildObstacle(id, here)).value(format!("{min:.0} MIN / 100 M"));
                if k < 9 { it.key(["1", "2", "3", "4", "5", "6", "7", "8", "9"][k]) } else { it }
            })
            .collect()
    }

    /// A click with the BUILD OBSTACLE tool: the first end, then the other end sends the order.
    pub(super) fn build_obstacle_click(&mut self, kind: String, a: Option<[f64; 2]>, at: [f64; 2]) {
        let Some(a) = a else {
            self.tool = Tool::BuildObstacle { kind, a: Some(at) };
            return;
        };
        if ((at[0] - a[0]).powi(2) + (at[1] - a[1]).powi(2)).sqrt() < MIN_LINE_M {
            return;
        }
        let Some(p) = self.engineer_platoon() else {
            self.tool = Tool::None;
            return;
        };
        let cs = self.platoon_cs(p);
        let name = self.sim.data().obstacles.kind(&kind).map_or(kind.to_uppercase(), |k| k.name.clone());
        self.remember_replaced(p);
        self.order(Command::BuildObstacle { platoon: p, kind, from: a, to: at });
        let mid = [(a[0] + at[0]) / 2.0, (a[1] + at[1]) / 2.0];
        self.radio(format!("TO {cs}: BUILD {name}, GRID {}.", format::grid(mid)));
        self.tool = Tool::None;
    }

    /// The line being placed, from its first end to the pointer.
    pub(super) fn draw_build_tool(&self, f: &mut Frame, cam: &Camera, mouse: P2) {
        let Tool::BuildObstacle { kind, a } = &self.tool else { return };
        let name = self.sim.data().obstacles.kind(kind).map_or(kind.to_uppercase(), |k| k.name.clone());
        let tick = |f: &mut Frame, p: P2| {
            f.line([p[0] - 6.0, p[1] - 6.0], [p[0] + 6.0, p[1] + 6.0], 1.5, style::EDIT_CURSOR);
            f.line([p[0] - 6.0, p[1] + 6.0], [p[0] + 6.0, p[1] - 6.0], 1.5, style::EDIT_CURSOR);
        };
        if let Some(a) = a {
            let p = cam.to_screen(*a);
            tick(f, p);
            f.line(p, mouse, 1.5, style::EDIT_CURSOR);
            let w = cam.to_world(mouse);
            let d = ((w[0] - a[0]).powi(2) + (w[1] - a[1]).powi(2)).sqrt();
            f.text(
                &format!("{name} {}", format::distance(d)),
                mouse[0] + 10.0,
                mouse[1] + 6.0,
                style::FONT,
                style::EDIT_CURSOR,
            );
        } else {
            f.text(&name, mouse[0] + 10.0, mouse[1] + 6.0, style::FONT, style::EDIT_CURSOR);
        }
        tick(f, mouse);
    }

    pub(super) fn build_prompt(&self) -> String {
        let Tool::BuildObstacle { kind, a } = &self.tool else { return String::new() };
        let name = self.sim.data().obstacles.kind(kind).map_or(kind.to_uppercase(), |k| k.name.clone());
        let end = if a.is_some() { "THE OTHER END" } else { "ONE END" };
        format!("BUILD {name}: CLICK {end}   (RIGHT CLICK / ESC CANCEL)")
    }
}

/// The card cell BUILD OBST replaces (ENG SMOKE: squads have no engine smoke).
pub(super) const BUILD_CELL: usize = 14;
