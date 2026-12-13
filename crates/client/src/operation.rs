//! OPERATION (TODO V1): a chain of generated battles fought by one force that persists. Vehicles
//! destroyed are gone; damaged ones (mobility or firepower kills) miss the next battle while they
//! are repaired; a replacement comes up after each battle. Each platoon's crews gain experience
//! from the battles it fights: green at first, trained after one, veteran after three
//! (`data/combat/crew.ron`). The enemy is worn down too: its losses cut the strength it brings
//! to the next battle, less what its own replacements make up. The missions follow an
//! operation's course (defend, delay, defend against waves, then attack); before each battle the
//! player may take the course's next mission or skip ahead to the one after, on any of the maps.
//! Each battle is a quick battle (the generator places both sides); its end hands the condition
//! of every vehicle back here. The state is saved next to the options file (`operation.ron`).

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sim_data::{BattleMission, BattleParams, DataSet, MapRef, PlatoonPick};

use crate::hud::{self, Button, Look, Rect};
use crate::menu::{self, Backdrop, Previews};
use crate::quick::{MapCache, Preview};
use crate::render::{Frame, Input, Key, P2};
use crate::style;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VehicleState {
    Ready,
    /// Under repair: misses this many more battles.
    Repair(u8),
    Lost,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpPlatoon {
    /// Order-of-battle template (`orbat.ron`).
    pub template: String,
    pub vehicles: Vec<VehicleState>,
    /// Battles the platoon has fought (its crews' experience).
    #[serde(default)]
    pub battles: u32,
}

/// What a battle's end hands back (TODO V1).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Outcome {
    /// The condition of each of the side's vehicles fielded, in placement order.
    pub conditions: Vec<sim::view::Condition>,
    pub won: bool,
    /// The enemy's vehicles: fielded, destroyed, damaged (mobility or firepower kills).
    pub enemy: (u32, u32, u32),
}

/// The enemy's strength after a battle (percent of a full force, the ratio's scale): what it
/// kept (a damaged vehicle counted as half lost: back within a battle or two), plus replacements.
/// Estimates for play: an operation's enemy is a front, not a fixed force.
const ENEMY_REPLACEMENT_PCT: u32 = 15;
const ENEMY_MIN_PCT: u32 = 50;
const ENEMY_MAX_PCT: u32 = 100;

fn full() -> u32 {
    100
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Operation {
    pub year: i32,
    pub seed: u64,
    /// Next battle's number (1-based).
    pub battle: u32,
    pub won: u32,
    pub platoons: Vec<OpPlatoon>,
    pub log: Vec<String>,
    /// The battle in progress: (platoon, vehicle) of each vehicle fielded, in the order the
    /// generator places them.
    #[serde(default)]
    pub fielded: Vec<(usize, usize)>,
    /// The enemy's strength, percent of a full force (`AutoForce.scale_pct`).
    #[serde(default = "full")]
    pub enemy_pct: u32,
    /// Course missions skipped so far, and whether the next battle skips one more (the
    /// player's choice of the next battle).
    #[serde(default)]
    pub skipped: u32,
    #[serde(default)]
    pub skip: bool,
    /// The map chosen for the next battle (index into the operation's maps); None = the course's.
    #[serde(default)]
    pub map_pick: Option<usize>,
    /// The platoon (index) whose lost vehicle the last replacement filled, if one came up
    /// (playtest 2026-12-09 M7).
    #[serde(default)]
    pub replaced: Option<usize>,
}

/// Crew level from the battles a platoon has fought (`crew.ron` ids).
pub fn crew_of(battles: u32) -> &'static str {
    match battles {
        0 => "green",
        1..=2 => "trained",
        _ => "veteran",
    }
}

/// The missions of an operation, in order; the course repeats from the attack.
const COURSE: [BattleMission; 6] = [
    BattleMission::Defend,
    BattleMission::Delay,
    BattleMission::Waves,
    BattleMission::Attack,
    BattleMission::ReconInForce,
    BattleMission::Attack,
];

/// Maps the operation moves over (built-in maps, generated if not on disk).
fn maps() -> [MapRef; 3] {
    [
        MapRef { id: "demo".into(), recipe: "rolling-farmland".into(), seed: 42, size_m: 8000.0 },
        MapRef { id: "uplands".into(), recipe: "wooded-uplands".into(), seed: 7, size_m: 8000.0 },
        MapRef { id: "town".into(), recipe: "market-town".into(), seed: 42, size_m: 8000.0 },
    ]
}

impl Operation {
    /// A fresh force: two tank platoons and a mechanised platoon of the western pack.
    pub fn new(ds: &DataSet, year: i32, seed: u64) -> Self {
        let orbat = ds.orbat("western-combined");
        let size = |t: &str| orbat.and_then(|o| o.template(t)).map_or(4, |x| x.vehicles as usize);
        let platoon =
            |t: &str| OpPlatoon { template: t.into(), vehicles: vec![VehicleState::Ready; size(t)], battles: 0 };
        Self {
            year,
            seed,
            battle: 1,
            won: 0,
            platoons: vec![platoon("tank"), platoon("tank"), platoon("mech")],
            log: Vec::new(),
            fielded: Vec::new(),
            enemy_pct: 100,
            skipped: 0,
            skip: false,
            map_pick: None,
            replaced: None,
        }
    }

    /// The course's mission `ahead` places after the next one.
    fn course(&self, ahead: u32) -> BattleMission {
        let i = (self.battle - 1 + self.skipped + ahead) as usize % COURSE.len();
        COURSE[i]
    }

    /// The next battle's mission: the course's, or the one after it if the player skips ahead.
    pub fn mission(&self) -> BattleMission {
        self.course(self.skip as u32)
    }

    /// The mission the player can switch to (the other of the two).
    pub fn other_mission(&self) -> BattleMission {
        self.course(!self.skip as u32)
    }

    /// The course's map for the next battle (index).
    fn course_map(&self) -> usize {
        (self.battle as usize - 1) % maps().len()
    }

    pub fn map_index(&self) -> usize {
        self.map_pick.unwrap_or_else(|| self.course_map())
    }

    pub fn map(&self) -> MapRef {
        maps()[self.map_index()].clone()
    }

    /// Cycle the next battle's map (`d` = +1 or -1).
    pub fn step_map(&mut self, d: i32) {
        let len = maps().len() as i32;
        let n = (self.map_index() as i32 + d).rem_euclid(len) as usize;
        self.map_pick = (n != self.course_map()).then_some(n);
    }

    /// A platoon's crew level.
    pub fn crew(&self, p: usize) -> &'static str {
        crew_of(self.platoons[p].battles)
    }

    pub fn ready(&self, p: usize) -> usize {
        self.platoons[p].vehicles.iter().filter(|v| **v == VehicleState::Ready).count()
    }

    /// The next battle's setup, and the vehicles it fields.
    pub fn next(&self) -> Option<(BattleParams, Vec<(usize, usize)>)> {
        let mut p = BattleParams::example();
        p.seed = self.seed.wrapping_mul(31).wrapping_add(self.battle as u64);
        p.map = self.map();
        p.mission = self.mission();
        p.year = self.year;
        p.length_min = 45;
        p.player.crew = None;
        p.player.platoons.clear();
        if let Some(a) = p.enemy.auto.as_mut() {
            a.scale_pct = (self.enemy_pct != 100).then_some(self.enemy_pct);
        }
        let mut fielded = Vec::new();
        for (i, pl) in self.platoons.iter().enumerate() {
            let n = self.ready(i);
            if n == 0 {
                continue;
            }
            p.player.platoons.push(PlatoonPick {
                template: pl.template.clone(),
                vehicle: None,
                count: Some(n as u8),
                crew: Some(self.crew(i).to_owned()),
            });
            fielded.extend(
                pl.vehicles.iter().enumerate().filter(|(_, v)| **v == VehicleState::Ready).map(|(j, _)| (i, j)),
            );
        }
        if p.player.platoons.is_empty() {
            return None;
        }
        p.operation = Some(self.battle);
        Some((p, fielded))
    }

    /// The battle's end: the condition of each vehicle fielded, in placement order, and whether
    /// the player won. Repairs progress, one replacement comes up, the next battle is set.
    pub fn record(&mut self, out: &Outcome) {
        use sim::view::Condition as C;
        let (conditions, won) = (&out.conditions, out.won);
        let mission = self.mission();
        let mut lost = 0;
        let mut damaged = 0;
        // Repairs under way go on.
        for pl in &mut self.platoons {
            for v in &mut pl.vehicles {
                if let VehicleState::Repair(n) = v {
                    *v = if *n <= 1 { VehicleState::Ready } else { VehicleState::Repair(*n - 1) };
                }
            }
        }
        if conditions.len() == self.fielded.len() {
            // Each platoon that fought gains a battle's experience.
            let mut fought: Vec<usize> = self.fielded.iter().map(|f| f.0).collect();
            fought.dedup();
            for i in fought {
                self.platoons[i].battles += 1;
            }
            for (&(i, j), c) in self.fielded.iter().zip(conditions) {
                let s = &mut self.platoons[i].vehicles[j];
                *s = match c {
                    C::Destroyed => {
                        lost += 1;
                        VehicleState::Lost
                    }
                    C::MobilityKill | C::FirepowerKill => {
                        damaged += 1;
                        VehicleState::Repair(1)
                    }
                    C::Operational => VehicleState::Ready,
                };
            }
        }
        // One replacement after each battle, to the platoon with the most lost.
        self.replaced = None;
        if let Some((i, j)) = self
            .platoons
            .iter()
            .enumerate()
            .max_by_key(|(k, p)| (p.vehicles.iter().filter(|v| **v == VehicleState::Lost).count(), usize::MAX - k))
            .and_then(|(i, p)| p.vehicles.iter().position(|v| *v == VehicleState::Lost).map(|j| (i, j)))
        {
            self.platoons[i].vehicles[j] = VehicleState::Ready;
            self.replaced = Some(i);
        }
        if won {
            self.won += 1;
        }
        // The enemy keeps what it did not lose, and its replacements come up.
        let (ef, ed, edm) = out.enemy;
        if ef > 0 {
            let kept = 1.0 - (ed as f64 + edm as f64 / 2.0) / ef as f64;
            let pct = (self.enemy_pct as f64 * kept.clamp(0.0, 1.0)).round() as u32 + ENEMY_REPLACEMENT_PCT;
            self.enemy_pct = pct.clamp(ENEMY_MIN_PCT, ENEMY_MAX_PCT);
        }
        self.log.push(format!(
            "BATTLE {} {} ON {}: {}. LOST {lost}, DAMAGED {damaged}. ENEMY LOST {ed} OF {ef}.",
            self.battle,
            mission.label(),
            self.map().id.to_uppercase(),
            if won { "WON" } else { "NOT WON" }
        ));
        if self.skip {
            self.skipped += 1;
        }
        self.skip = false;
        self.map_pick = None;
        self.battle += 1;
        self.fielded.clear();
    }
}

fn path() -> Option<std::path::PathBuf> {
    crate::settings::Settings::path().and_then(|p| p.parent().map(|d| d.join("operation.ron")))
}

pub fn load() -> Option<Operation> {
    let mut op: Operation = sim_data::load_ron(&path()?).ok()?;
    // Saved before platoons had their own experience: each has fought every battle so far.
    if op.battle > 1 && op.platoons.iter().all(|p| p.battles == 0) {
        for p in &mut op.platoons {
            p.battles = op.battle - 1;
        }
    }
    Some(op)
}

pub fn save(op: &Operation) -> Result<(), String> {
    let p = path().ok_or("NO CONFIG DIRECTORY")?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let text = sim_data::ron_options()
        .to_string_pretty(op, ron::ser::PrettyConfig::default().struct_names(false))
        .map_err(|e| e.to_string())?;
    std::fs::write(p, text).map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpAction {
    Next,
    New,
    Year(i32),
    /// Take the course's mission or skip ahead to the one after.
    Mission,
    /// Next (+1) or previous (-1) map.
    Map(i32),
    Back,
}

pub enum Request {
    Back,
    Start(Box<BattleParams>),
}

/// The OPERATION screen.
pub struct OperationScreen {
    pub op: Operation,
    ds: Arc<DataSet>,
    status: String,
    persist: bool,
    /// The next battle generated on a worker thread for the briefing and the force overlay on
    /// the map thumbnail (playtest 2026-12-09 M7); None without a data directory (tests).
    preview: Option<Preview>,
    shown: Option<(BattleParams, Result<sim_data::ScenarioDef, String>)>,
}

impl OperationScreen {
    pub fn new(ds: Arc<DataSet>, persist: bool, data_dir: Option<std::path::PathBuf>) -> Self {
        let op = load().unwrap_or_else(|| Operation::new(&ds, 1987, 1));
        let preview = data_dir.map(|d| Preview::spawn(d, ds.clone(), MapCache::default()));
        Self { op, ds, status: String::new(), persist, preview, shown: None }
    }

    /// The worker has made a battle, so the map is on disk (its thumbnail can be made).
    pub fn map_ready(&self) -> bool {
        self.shown.is_some()
    }

    /// Ask the worker for the next battle when the choice changed; take what it has made.
    fn poll_preview(&mut self) {
        let Some(pv) = &mut self.preview else { return };
        if let Some((p, _)) = self.op.next()
            && pv.sent.as_ref() != Some(&p)
        {
            let _ = pv.tx.send(p.clone());
            pv.sent = Some(p);
        }
        while let Ok(r) = pv.rx.try_recv() {
            self.shown = Some(r);
        }
    }

    fn save(&mut self) {
        if self.persist
            && let Err(e) = save(&self.op)
        {
            self.status = format!("NOT SAVED: {e}");
        }
    }

    /// The battle ended: record it and save.
    pub fn record(&mut self, out: &Outcome) {
        self.op.record(out);
        self.save();
    }

    fn buttons(&self, screen: P2) -> Vec<Button<OpAction>> {
        let mut out = Vec::new();
        let x = 40.0;
        let fresh = self.op.battle == 1 && self.op.log.is_empty();
        let rw = 520.0;
        out.push(
            Button::new(Rect::new(x, 120.0, rw - 60.0, 26.0), Look::Row, "YEAR", OpAction::Year(1))
                .value(self.op.year.to_string())
                .enabled(fresh)
                .tip("THE YEAR DECIDES THE VEHICLES; FIXED ONCE THE FIRST BATTLE IS FOUGHT"),
        );
        out.push(
            Button::new(Rect::new(x + rw - 58.0, 120.0, 26.0, 26.0), Look::Bar, "-", OpAction::Year(-1)).enabled(fresh),
        );
        out.push(
            Button::new(Rect::new(x + rw - 30.0, 120.0, 26.0, 26.0), Look::Bar, "+", OpAction::Year(1)).enabled(fresh),
        );
        // -/+ beside the two choices, as beside YEAR (playtest 2026-12-09 M7).
        for (y, minus, plus) in
            [(150.0, OpAction::Mission, OpAction::Mission), (180.0, OpAction::Map(-1), OpAction::Map(1))]
        {
            out.push(Button::new(Rect::new(x + rw - 58.0, y, 26.0, 26.0), Look::Bar, "-", minus));
            out.push(Button::new(Rect::new(x + rw - 30.0, y, 26.0, 26.0), Look::Bar, "+", plus));
        }
        out.push(
            Button::new(Rect::new(x, 150.0, rw - 60.0, 26.0), Look::Row, "NEXT MISSION", OpAction::Mission)
                .value(if self.op.skip {
                    format!("{} (SKIPS {})", self.op.mission().label(), self.op.other_mission().label())
                } else {
                    self.op.mission().label().to_owned()
                })
                .key("M")
                .tip("THE OPERATION'S NEXT MISSION, OR SKIP AHEAD TO THE ONE AFTER IT"),
        );
        out.push(
            Button::new(Rect::new(x, 180.0, rw - 60.0, 26.0), Look::Row, "MAP", OpAction::Map(1))
                .value(self.op.map().id.to_uppercase())
                .key("P")
                .tip("THE GROUND OF THE NEXT BATTLE"),
        );
        let y = screen[1] - 80.0;
        let can = self.op.next().is_some();
        let items: [(&str, OpAction, &str, bool, &str); 3] = [
            ("BACK", OpAction::Back, "ESC", true, "BACK TO THE MAIN MENU (THE OPERATION IS KEPT)"),
            ("NEW OPERATION", OpAction::New, "F2", true, "START AGAIN WITH A FRESH, GREEN FORCE"),
            ("NEXT BATTLE", OpAction::Next, "ENTER", can, "FIGHT THE NEXT BATTLE WITH WHAT IS READY"),
        ];
        let mut bx = 40.0;
        for (label, a, key, en, tip) in items {
            let bw = hud::text_w(label, style::FONT_M) + hud::text_w(key, style::FONT_S) + 44.0;
            out.push(Button::new(Rect::new(bx, y, bw, 38.0), Look::Menu, label, a).key(key).enabled(en).tip(tip));
            bx += bw + 8.0;
        }
        out
    }

    pub fn update(&mut self, inp: &Input) -> Option<Request> {
        self.poll_preview();
        let b = self.buttons(inp.screen);
        let mut a = hud::clicked(&b, inp.mouse, inp.left_pressed);
        if inp.hit(Key::Escape) {
            a = Some(OpAction::Back);
        }
        if inp.hit(Key::Enter) {
            a = Some(OpAction::Next);
        }
        if inp.hit(Key::F(2)) {
            a = Some(OpAction::New);
        }
        if inp.hit(Key::Char('m')) {
            a = Some(OpAction::Mission);
        }
        if inp.hit(Key::Char('p')) {
            a = Some(OpAction::Map(1));
        }
        let a = a?;
        if b.iter().any(|x| x.action == a && !x.enabled) {
            return None;
        }
        match a {
            OpAction::Back => return Some(Request::Back),
            OpAction::New => {
                let seed = self.op.seed.wrapping_add(7919);
                self.op = Operation::new(&self.ds, self.op.year, seed);
                self.status = "NEW OPERATION".into();
                self.save();
            }
            OpAction::Mission => {
                self.op.skip = !self.op.skip;
                self.save();
            }
            OpAction::Map(d) => {
                self.op.step_map(d);
                self.save();
            }
            OpAction::Year(d) => {
                self.op.year = (self.op.year + d).clamp(1980, 2025);
                self.save();
            }
            OpAction::Next => {
                let (p, fielded) = self.op.next()?;
                self.op.fielded = fielded;
                self.save();
                return Some(Request::Start(Box::new(p)));
            }
        }
        None
    }

    pub fn draw(&self, f: &mut Frame, bd: &Backdrop, inp: &Input, pv: &Previews) {
        let screen = inp.screen;
        bd.draw(f, screen);
        menu::heading(
            f,
            40.0,
            50.0,
            "OPERATION",
            "ONE FORCE THROUGH A CHAIN OF BATTLES: LOSSES STAY LOST, CREWS LEARN",
        );
        let op = &self.op;
        let orbat = self.ds.orbat("western-combined");
        let mut lines: Vec<(String, crate::render::Rgba)> = vec![
            (
                format!(
                    "BATTLE {}: {} ON {}   ·   WON {} OF {}   ·   ENEMY STRENGTH {} %",
                    op.battle,
                    op.mission().label(),
                    op.map().id.to_uppercase(),
                    op.won,
                    op.battle - 1,
                    op.enemy_pct
                ),
                style::AMBER,
            ),
            (String::new(), style::TEXT),
        ];
        for (i, pl) in op.platoons.iter().enumerate() {
            let name =
                orbat.and_then(|o| o.template(&pl.template)).map_or(pl.template.to_uppercase(), |t| t.name.clone());
            let marks: String = pl
                .vehicles
                .iter()
                .map(|v| match v {
                    VehicleState::Ready => "O ",
                    VehicleState::Repair(_) => "R ",
                    VehicleState::Lost => "× ",
                })
                .collect();
            let (ready, rep, lost) = (
                op.ready(i),
                pl.vehicles.iter().filter(|v| matches!(v, VehicleState::Repair(_))).count(),
                pl.vehicles.iter().filter(|v| **v == VehicleState::Lost).count(),
            );
            lines.push((
                format!(
                    "{} {name:<16} {marks}  READY {ready}  IN REPAIR {rep}  LOST {lost}  CREWS {}",
                    i + 1,
                    op.crew(i).to_uppercase()
                ),
                style::TEXT,
            ));
        }
        lines.push((String::new(), style::TEXT));
        lines.push(("O READY   R IN REPAIR (MISSES THE NEXT BATTLE)   × LOST".into(), style::TEXT_DIM));
        // The replacement that came up after the last battle (playtest 2026-12-09 M7).
        if let Some(i) = op.replaced.filter(|&i| i < op.platoons.len()) {
            let name = orbat
                .and_then(|o| o.template(&op.platoons[i].template))
                .map_or(op.platoons[i].template.to_uppercase(), |t| t.name.clone());
            lines.push((format!("REPLACEMENTS: 1 VEHICLE TO {} {name}", i + 1), style::AMBER));
        }
        lines.push((String::new(), style::TEXT));
        for l in op.log.iter().rev().take(8) {
            lines.push((l.clone(), style::TEXT_DIM));
        }
        for (k, (l, c)) in lines.iter().enumerate() {
            f.text(l, 40.0, 230.0 + k as f32 * 22.0, style::FONT, *c);
        }
        self.draw_next(f, screen, pv);
        let bs = self.buttons(screen);
        menu::draw_buttons(f, &bs, inp.mouse, screen);
        if !self.status.is_empty() {
            f.text(&self.status, 40.0, screen[1] - 30.0, style::FONT_S, style::AMBER);
        }
    }

    /// The next battle on the right: map thumbnail with the generated forces and the briefing
    /// (playtest 2026-12-09 M7).
    fn draw_next(&self, f: &mut Frame, screen: P2, pv: &Previews) {
        let x0 = 600.0f32.max(screen[0] * 0.5);
        let r = Rect::new(x0, 110.0, screen[0] - x0 - 40.0, screen[1] - 110.0 - 100.0);
        if r.w < 240.0 || r.h < 240.0 {
            return;
        }
        hud::panel(f, r);
        let (x, w) = (r.x + 16.0, r.w - 32.0);
        f.text("NEXT BATTLE", x, r.y + 12.0, style::FONT, style::TEXT_DIM);
        let side = w.min(r.h * 0.55);
        let m = Rect::new(x, r.y + 32.0, side, side);
        pv.draw(f, &self.op.map().id, m);
        let mut y = m.y + side + 14.0;
        let current = self.op.next().map(|(p, _)| p);
        match &self.shown {
            Some((p, Ok(def))) if Some(p) == current.as_ref() => {
                crate::quick::draw_overlay(f, def, m);
                for l in menu::wrap(f, def.briefing.as_deref().unwrap_or(""), style::FONT_S, w) {
                    if y > r.y + r.h - 18.0 {
                        break;
                    }
                    f.text(&l, x, y, style::FONT_S, style::TEXT);
                    y += 17.0;
                }
            }
            Some((p, Err(e))) if Some(p) == current.as_ref() => {
                for l in menu::wrap(f, &format!("CANNOT GENERATE: {e}"), style::FONT_S, w).iter().take(6) {
                    f.text(l, x, y, style::FONT_S, style::HOSTILE);
                    y += 18.0;
                }
            }
            _ if current.is_none() => {
                f.text("NO PLATOON READY", x, y, style::FONT_S, style::TEXT_DIM);
            }
            _ => f.text("GENERATING THE BRIEFING...", x, y, style::FONT_S, style::TEXT_DIM),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::view::Condition as C;

    fn ds() -> DataSet {
        DataSet::load(&std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")).unwrap()
    }

    fn outcome(conditions: Vec<C>, won: bool, enemy: (u32, u32, u32)) -> Outcome {
        Outcome { conditions, won, enemy }
    }

    #[test]
    fn losses_stay_lost_damage_is_repaired_and_crews_learn() {
        let ds = ds();
        let mut op = Operation::new(&ds, 1987, 3);
        assert_eq!(op.crew(0), "green");
        let (p, fielded) = op.next().unwrap();
        assert_eq!(p.mission, BattleMission::Defend);
        assert_eq!(p.player.platoons.len(), 3);
        assert_eq!(p.player.platoons[0].crew.as_deref(), Some("green"));
        let n = fielded.len();
        op.fielded = fielded;
        // The first two vehicles are destroyed, the third immobilised.
        let mut cond = vec![C::Operational; n];
        cond[0] = C::Destroyed;
        cond[1] = C::Destroyed;
        cond[2] = C::MobilityKill;
        op.record(&outcome(cond, true, (0, 0, 0)));
        assert_eq!(op.battle, 2);
        assert_eq!(op.crew(0), "trained");
        // One of the two losses was replaced; the damaged vehicle misses the next battle.
        assert_eq!(op.platoons[0].vehicles.iter().filter(|v| **v == VehicleState::Lost).count(), 1);
        assert_eq!(op.platoons[0].vehicles[2], VehicleState::Repair(1));
        let (p, fielded) = op.next().unwrap();
        assert_eq!(p.mission, BattleMission::Delay);
        assert_eq!(p.player.platoons[0].count, Some(op.ready(0) as u8));
        assert_eq!(fielded.len(), n - 2);
        op.fielded = fielded;
        let k = op.fielded.len();
        op.record(&outcome(vec![C::Operational; k], false, (0, 0, 0)));
        // Repaired after one battle missed.
        assert_eq!(op.platoons[0].vehicles[2], VehicleState::Ready);
        // The replacement after battle 2 went to platoon 1, which still had a loss (M7).
        assert_eq!(op.replaced, Some(0));
        assert_eq!(op.won, 1);
        assert_eq!(op.log.len(), 2);
    }

    /// TODO V1 follow-ups: a platoon that sat a battle out stays less experienced; the enemy's
    /// losses carry into the next battle's force; the player picks the next mission and map.
    #[test]
    fn platoons_learn_apart_the_enemy_wears_down_and_the_next_battle_is_chosen() {
        let ds = ds();
        let mut op = Operation::new(&ds, 1987, 3);
        // Platoon 3 is all in repair for battle 2.
        let (_, fielded) = op.next().unwrap();
        op.fielded = fielded.clone();
        let cond: Vec<C> = fielded.iter().map(|f| if f.0 == 2 { C::FirepowerKill } else { C::Operational }).collect();
        // The enemy lost 6 of 12 destroyed and 2 damaged: it keeps 5/12 + replacements.
        op.record(&outcome(cond, true, (12, 6, 2)));
        assert_eq!(op.enemy_pct, (100.0_f64 * (1.0 - 7.0 / 12.0)).round() as u32 + ENEMY_REPLACEMENT_PCT);
        let (p, fielded) = op.next().unwrap();
        assert_eq!(p.enemy.auto.as_ref().unwrap().scale_pct, Some(op.enemy_pct));
        assert!(fielded.iter().all(|f| f.0 != 2), "platoon 3 sits it out");
        op.fielded = fielded.clone();
        op.record(&outcome(vec![C::Operational; fielded.len()], true, (10, 0, 0)));
        assert_eq!((op.crew(0), op.crew(2)), ("trained", "trained"));
        assert_eq!((op.platoons[0].battles, op.platoons[2].battles), (2, 1));
        // The enemy recovers, never above full strength.
        assert!(op.enemy_pct <= ENEMY_MAX_PCT);
        // Choice of the next battle: the course has WAVES next; skip to the ATTACK after it, on
        // another map. The skip carries through the course.
        assert_eq!(op.mission(), BattleMission::Waves);
        op.skip = true;
        assert_eq!(op.mission(), BattleMission::Attack);
        assert_eq!(op.other_mission(), BattleMission::Waves);
        let course = op.map().id;
        op.step_map(-1);
        op.step_map(1);
        assert_eq!(op.map().id, course, "- and + undo each other (M7)");
        op.step_map(1);
        assert_ne!(op.map().id, course);
        let (p, fielded) = op.next().unwrap();
        assert_eq!((p.mission, p.map.id.clone()), (BattleMission::Attack, op.map().id));
        op.fielded = fielded.clone();
        op.record(&outcome(vec![C::Operational; fielded.len()], true, (4, 1, 0)));
        assert_eq!(op.mission(), BattleMission::ReconInForce, "after the attack the course goes on");
        assert!(!op.skip && op.map_pick.is_none());
    }
}
