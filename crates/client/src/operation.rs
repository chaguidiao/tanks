//! OPERATION (TODO V1): a chain of generated battles fought by one force that persists. Vehicles
//! destroyed are gone; damaged ones (mobility or firepower kills) miss the next battle while they
//! are repaired; a replacement comes up after each battle. The crews gain experience: green for
//! the first battle, trained from the second, veteran from the fourth (`data/combat/crew.ron`).
//! The missions follow an operation's course: defend, delay, defend against waves, then attack.
//! Each battle is a quick battle (the generator places both sides); its end hands the condition
//! of every vehicle back here. The state is saved next to the options file (`operation.ron`).

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sim_data::{BattleMission, BattleParams, DataSet, MapRef, PlatoonPick};

use crate::hud::{self, Button, Look, Rect};
use crate::menu::{self, Backdrop};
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
        let platoon = |t: &str| OpPlatoon { template: t.into(), vehicles: vec![VehicleState::Ready; size(t)] };
        Self {
            year,
            seed,
            battle: 1,
            won: 0,
            platoons: vec![platoon("tank"), platoon("tank"), platoon("mech")],
            log: Vec::new(),
            fielded: Vec::new(),
        }
    }

    pub fn mission(&self) -> BattleMission {
        let i = (self.battle as usize - 1) % COURSE.len();
        COURSE[i]
    }

    pub fn map(&self) -> MapRef {
        let m = maps();
        m[(self.battle as usize - 1) % m.len()].clone()
    }

    /// Crew level from the battles the force has fought (`crew.ron` ids).
    pub fn crew(&self) -> &'static str {
        match self.battle {
            0..=1 => "green",
            2..=3 => "trained",
            _ => "veteran",
        }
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
        p.player.crew = (self.crew() != "trained").then(|| self.crew().to_owned());
        p.player.platoons.clear();
        let mut fielded = Vec::new();
        for (i, pl) in self.platoons.iter().enumerate() {
            let n = self.ready(i);
            if n == 0 {
                continue;
            }
            p.player.platoons.push(PlatoonPick { template: pl.template.clone(), vehicle: None, count: Some(n as u8) });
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
    pub fn record(&mut self, conditions: &[sim::view::Condition], won: bool) {
        use sim::view::Condition as C;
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
        if let Some((i, j)) = self
            .platoons
            .iter()
            .enumerate()
            .max_by_key(|(k, p)| (p.vehicles.iter().filter(|v| **v == VehicleState::Lost).count(), usize::MAX - k))
            .and_then(|(i, p)| p.vehicles.iter().position(|v| *v == VehicleState::Lost).map(|j| (i, j)))
        {
            self.platoons[i].vehicles[j] = VehicleState::Ready;
        }
        if won {
            self.won += 1;
        }
        self.log.push(format!(
            "BATTLE {} {} ON {}: {}. LOST {lost}, DAMAGED {damaged}.",
            self.battle,
            mission.label(),
            self.map().id.to_uppercase(),
            if won { "WON" } else { "NOT WON" }
        ));
        self.battle += 1;
        self.fielded.clear();
    }
}

fn path() -> Option<std::path::PathBuf> {
    crate::settings::Settings::path().and_then(|p| p.parent().map(|d| d.join("operation.ron")))
}

pub fn load() -> Option<Operation> {
    sim_data::load_ron(&path()?).ok()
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
}

impl OperationScreen {
    pub fn new(ds: Arc<DataSet>, persist: bool) -> Self {
        let op = load().unwrap_or_else(|| Operation::new(&ds, 1987, 1));
        Self { op, ds, status: String::new(), persist }
    }

    fn save(&mut self) {
        if self.persist
            && let Err(e) = save(&self.op)
        {
            self.status = format!("NOT SAVED: {e}");
        }
    }

    /// The battle ended: record it and save.
    pub fn record(&mut self, conditions: &[sim::view::Condition], won: bool) {
        self.op.record(conditions, won);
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

    pub fn draw(&self, f: &mut Frame, bd: &Backdrop, inp: &Input) {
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
                    "BATTLE {}: {} ON {}   ·   WON {} OF {}   ·   CREWS {}",
                    op.battle,
                    op.mission().label(),
                    op.map().id.to_uppercase(),
                    op.won,
                    op.battle - 1,
                    op.crew().to_uppercase()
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
                format!("{} {name:<16} {marks}  READY {ready}  IN REPAIR {rep}  LOST {lost}", i + 1),
                style::TEXT,
            ));
        }
        lines.push((String::new(), style::TEXT));
        lines.push(("O READY   R IN REPAIR (MISSES THE NEXT BATTLE)   × LOST".into(), style::TEXT_DIM));
        lines.push((String::new(), style::TEXT));
        for l in op.log.iter().rev().take(8) {
            lines.push((l.clone(), style::TEXT_DIM));
        }
        for (k, (l, c)) in lines.iter().enumerate() {
            f.text(l, 40.0, 170.0 + k as f32 * 22.0, style::FONT, *c);
        }
        let bs = self.buttons(screen);
        menu::draw_buttons(f, &bs, inp.mouse, screen);
        if !self.status.is_empty() {
            f.text(&self.status, 40.0, screen[1] - 30.0, style::FONT_S, style::AMBER);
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

    #[test]
    fn losses_stay_lost_damage_is_repaired_and_crews_learn() {
        let ds = ds();
        let mut op = Operation::new(&ds, 1987, 3);
        assert_eq!(op.crew(), "green");
        let (p, fielded) = op.next().unwrap();
        assert_eq!(p.mission, BattleMission::Defend);
        assert_eq!(p.player.platoons.len(), 3);
        let n = fielded.len();
        op.fielded = fielded;
        // The first two vehicles are destroyed, the third immobilised.
        let mut cond = vec![C::Operational; n];
        cond[0] = C::Destroyed;
        cond[1] = C::Destroyed;
        cond[2] = C::MobilityKill;
        op.record(&cond, true);
        assert_eq!(op.battle, 2);
        assert_eq!(op.crew(), "trained");
        // One of the two losses was replaced; the damaged vehicle misses the next battle.
        assert_eq!(op.platoons[0].vehicles.iter().filter(|v| **v == VehicleState::Lost).count(), 1);
        assert_eq!(op.platoons[0].vehicles[2], VehicleState::Repair(1));
        let (p, fielded) = op.next().unwrap();
        assert_eq!(p.mission, BattleMission::Delay);
        assert_eq!(p.player.platoons[0].count, Some(op.ready(0) as u8));
        assert_eq!(fielded.len(), n - 2);
        op.fielded = fielded;
        let k = op.fielded.len();
        op.record(&vec![C::Operational; k], false);
        // Repaired after one battle missed.
        assert_eq!(op.platoons[0].vehicles[2], VehicleState::Ready);
        assert_eq!(op.won, 1);
        assert_eq!(op.log.len(), 2);
    }
}
