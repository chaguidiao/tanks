//! WORKSHOP screen (plan `docs/plans/QB-QUICK-BATTLE-WORKSHOP.md` §3, §5): build a vehicle
//! configuration from a base vehicle, its slot modules and an ammunition load, and see the
//! resolved vehicle's data sheet (sources, confidence and CALC values from the sim's formulas,
//! the same sheet as the DATABASE). Configurations are saved next to the options file and can be
//! fielded in quick battles.

use std::sync::Arc;

use sim_data::{DataSet, Slot, StowClass, VehicleClass, VehicleConfig, VehicleDef};

use crate::database::{self, Sheet};
use crate::hud::{self, Button, Look, Rect};
use crate::menu::{self, Backdrop};
use crate::render::{Frame, Input, Key, P2};
use crate::style;
use crate::userdata;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WField {
    Saved,
    Base,
    Year,
    Name,
    Rules,
    Slot(Slot),
    Round(usize),
    /// The enemy vehicle of the duel test (TODO Q7).
    Opponent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WAction {
    Step(WField, i32),
    Focus(WField),
    Back,
    Save,
    Delete,
    New,
    Use,
    /// Mutual duel against the opponent at 1, 2 and 3 km (TODO Q7, I3).
    Duel,
}

pub enum Request {
    Back,
    /// Field this configuration in the setup (platoon index, if opened from one).
    Use(VehicleConfig, Option<usize>),
}

const ROW_H: f32 = 26.0;
const ROW_STEP: f32 = 30.0;
const STEP_W: f32 = 26.0;
const TOP: f32 = 120.0;
const COL_W: f32 = 560.0;
const NAME_MAX: usize = 16;

pub struct Workshop {
    pub cfg: VehicleConfig,
    pub year: i32,
    /// Opened from the setup's platoon `k`: USE fields the configuration there.
    pub platoon: Option<usize>,
    saved: Vec<VehicleConfig>,
    focus: usize,
    scroll: f32,
    status: String,
    ds: Arc<DataSet>,
    /// Duel test (TODO Q7): the opponent, the run in progress and the last result.
    opponent: String,
    duel_rx: Option<std::sync::mpsc::Receiver<Result<Vec<analysis::duel::DuelRow>, String>>>,
    duel: Option<(String, String, Vec<analysis::duel::DuelRow>)>,
}

/// Trials per range of the workshop's duel test: enough for a share to within about 0.1.
const DUEL_TRIALS: u64 = 40;

/// Vehicles a duel can be fought against: fighting vehicles in service in the year.
fn opponents(ds: &DataSet, year: i32) -> Vec<String> {
    let mut v: Vec<&VehicleDef> = ds
        .vehicles
        .iter()
        .filter(|v| matches!(v.class, VehicleClass::Mbt | VehicleClass::Ifv))
        .filter(|v| !v.id.contains(sim_data::CONFIG_SEP) && v.in_service.contains(year))
        .collect();
    v.sort_by(|a, b| (a.class as u8, &a.name).cmp(&(b.class as u8, &b.name)));
    v.into_iter().map(|v| v.id.clone()).collect()
}

/// Fighting vehicles a configuration can start from.
fn bases(ds: &DataSet, year: i32) -> Vec<String> {
    let mut v: Vec<&VehicleDef> = ds
        .vehicles
        .iter()
        .filter(|v| matches!(v.class, VehicleClass::Mbt | VehicleClass::Ifv | VehicleClass::Recon))
        .filter(|v| !v.id.contains(sim_data::CONFIG_SEP) && v.in_service.contains(year))
        .collect();
    v.sort_by(|a, b| (a.class as u8, &a.name).cmp(&(b.class as u8, &b.name)));
    v.into_iter().map(|v| v.id.clone()).collect()
}

impl Workshop {
    pub fn new(ds: Arc<DataSet>, base: Option<String>, year: i32, platoon: Option<usize>) -> Self {
        let saved = userdata::load_configs();
        let cfg = match base {
            Some(b) if b.contains(sim_data::CONFIG_SEP) => {
                saved.iter().find(|c| c.id() == b).cloned().unwrap_or_else(|| VehicleConfig::stock("m1a1", "CUSTOM"))
            }
            Some(b) => VehicleConfig::stock(&b, "CUSTOM"),
            None => VehicleConfig::stock(bases(&ds, year).first().map_or("m1a1", String::as_str), "CUSTOM"),
        };
        let list = opponents(&ds, year);
        let opponent = list.iter().find(|v| v.starts_with("t72")).or(list.first()).cloned().unwrap_or_default();
        Self {
            cfg,
            year,
            platoon,
            saved,
            focus: 1,
            scroll: 0.0,
            status: String::new(),
            ds,
            opponent,
            duel_rx: None,
            duel: None,
        }
    }

    /// Start the duel test on a thread: the configuration against the opponent, both firing,
    /// front on, at 1, 2 and 3 km.
    fn start_duel(&mut self) {
        if self.duel_rx.is_some() || self.opponent.is_empty() {
            return;
        }
        let ds = self.ds.clone();
        let p = analysis::duel::DuelParams {
            shooter: self.cfg.id(),
            target: self.opponent.clone(),
            year: self.year,
            ranges: vec![1000.0, 2000.0, 3000.0],
            trials: DUEL_TRIALS,
            mutual: true,
            side_on: false,
            configs: vec![self.cfg.clone()],
            crews: [None, None],
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(analysis::duel::run(&ds, &p, |_| {}));
        });
        self.duel_rx = Some(rx);
        self.status = "DUEL RUNNING".into();
    }

    /// Collect a finished duel.
    fn poll_duel(&mut self) {
        let Some(rx) = &self.duel_rx else { return };
        match rx.try_recv() {
            Ok(Ok(rows)) => {
                let name = self.ds.vehicle(&self.opponent).map_or(self.opponent.to_uppercase(), |v| v.name.clone());
                self.duel = Some((self.cfg.id(), name, rows));
                self.duel_rx = None;
                self.status.clear();
            }
            Ok(Err(e)) => {
                self.status = format!("DUEL FAILED: {e}");
                self.duel_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.duel_rx = None,
        }
    }

    fn resolved(&self) -> Result<VehicleDef, String> {
        self.ds.resolve(&self.cfg)
    }

    /// Rounds the gun takes and the racks' capacity per stow class.
    fn loadable(&self) -> (Vec<String>, [u32; 3]) {
        self.ds.loadable(&self.cfg).unwrap_or_default()
    }

    /// Rounds carried now: the configured load, or the stock load stowed in the year.
    fn counts(&self) -> Vec<(String, u32)> {
        if !self.cfg.load.is_empty() {
            return self.cfg.load.clone();
        }
        let bare = VehicleConfig { load: Vec::new(), ..self.cfg.clone() };
        let Ok(v) = self.ds.resolve(&bare) else { return Vec::new() };
        let mut out: Vec<(String, u32)> = Vec::new();
        for l in v.armament.load.iter().filter(|l| l.stowed_in(self.year)) {
            match out.iter_mut().find(|(a, _)| a == &l.ammo) {
                Some(x) => x.1 += l.count,
                None => out.push((l.ammo.clone(), l.count)),
            }
        }
        out
    }

    fn slots(&self) -> Vec<Slot> {
        Slot::ALL.into_iter().filter(|s| self.ds.stock_module(&self.cfg.base, *s).is_some()).collect()
    }

    fn fields(&self) -> Vec<WField> {
        let mut v = vec![WField::Saved, WField::Base, WField::Year, WField::Name, WField::Rules];
        v.extend(self.slots().into_iter().map(WField::Slot));
        v.extend((0..self.loadable().0.len()).map(WField::Round));
        v.push(WField::Opponent);
        v
    }

    fn module_in(&self, slot: Slot) -> Option<&sim_data::ModuleDef> {
        self.cfg
            .modules
            .iter()
            .filter_map(|m| self.ds.module(m))
            .find(|m| m.slot == slot)
            .or_else(|| self.ds.stock_module(&self.cfg.base, slot))
    }

    fn label(&self, f: WField) -> String {
        match f {
            WField::Saved => "SAVED".into(),
            WField::Base => "BASE VEHICLE".into(),
            WField::Year => "YEAR".into(),
            WField::Name => "NAME".into(),
            WField::Rules => "FITS".into(),
            WField::Slot(s) => s.label().into(),
            WField::Round(i) => {
                let id = self.loadable().0.get(i).cloned().unwrap_or_default();
                self.ds.ammo(&id).map_or(id.to_uppercase(), |a| a.name.clone())
            }
            WField::Opponent => "DUEL OPPONENT".into(),
        }
    }

    fn value(&self, f: WField) -> String {
        let ds = &self.ds;
        match f {
            WField::Saved => {
                let i = self.saved.iter().position(|c| c.id() == self.cfg.id());
                match i {
                    Some(i) => format!("{} OF {}", i + 1, self.saved.len()),
                    None => format!("NOT SAVED ({} SAVED)", self.saved.len()),
                }
            }
            WField::Base => ds
                .vehicle(&self.cfg.base)
                .map_or(self.cfg.base.to_uppercase(), |v| format!("{} · MIRRORS {}", v.name, v.mirrors.to_uppercase())),
            WField::Year => self.year.to_string(),
            WField::Name => {
                let cursor = if self.fields().get(self.focus) == Some(&WField::Name) { "_" } else { "" };
                format!("{}{cursor}", self.cfg.name)
            }
            WField::Rules => if self.cfg.what_if { "WHAT-IF (PLAUSIBLE FITS TOO)" } else { "HISTORICAL" }.into(),
            WField::Slot(s) => self.module_in(s).map_or("-".into(), |m| {
                let tag = if m.is_stock(&self.cfg.base) {
                    " (STOCK)"
                } else if m.fits_historically(&self.cfg.base) {
                    ""
                } else {
                    " [WHAT-IF]"
                };
                let date = if m.in_service.contains(self.year) { "" } else { " · NOT YET IN SERVICE" };
                format!("{}{tag}{date}", m.name)
            }),
            WField::Round(i) => {
                let id = self.loadable().0.get(i).cloned().unwrap_or_default();
                let n = self.counts().iter().find(|(a, _)| a == &id).map_or(0, |x| x.1);
                let live = ds.ammo(&id).is_some_and(|a| a.in_service.contains(self.year));
                format!("{n}{}", if live { "" } else { " · NOT IN SERVICE IN THIS YEAR" })
            }
            WField::Opponent => ds.vehicle(&self.opponent).map_or("-".into(), |v| v.name.clone()),
        }
    }

    fn tip(f: WField) -> &'static str {
        match f {
            WField::Saved => "STEP THROUGH SAVED CONFIGURATIONS",
            WField::Base => "THE VEHICLE TO BUILD ON (IN SERVICE IN THE YEAR); CHANGING IT STARTS AFRESH",
            WField::Year => "DATES ARE NEVER WIDENED: A MODULE OR ROUND OUT OF SERVICE IS NOT CARRIED",
            WField::Name => "TYPE A NAME (LETTERS, DIGITS, SPACE, -); BACKSPACE DELETES",
            WField::Rules => {
                "HISTORICAL: FITS THE SOURCES SHOW. WHAT-IF: ALSO FITS THE DATA EXPLAINS (SEE DATABASE MODULES)"
            }
            WField::Slot(_) => "THE MODULE IN THIS SLOT; ITS NUMBERS COME FROM A DONOR VEHICLE FILE",
            WField::Round(_) => "ROUNDS CARRIED (SHIFT: 5 AT A TIME); THE RACKS LIMIT THE TOTAL PER CLASS",
            WField::Opponent => "THE ENEMY VEHICLE FOR DUEL (F5): BOTH FIRE, FRONT ON, 1-3 KM, OPEN FLAT GROUND",
        }
    }

    fn set_load(&mut self, ammo: &str, n: i64) {
        let (rounds, cap) = self.loadable();
        let mut load: Vec<(String, u32)> = self.counts();
        load.retain(|(a, _)| rounds.contains(a));
        match load.iter_mut().find(|(a, _)| a == ammo) {
            Some(x) => x.1 = n.max(0) as u32,
            None => load.push((ammo.to_owned(), n.max(0) as u32)),
        }
        load.retain(|(_, c)| *c > 0);
        let by = sim_data::load_by_class(&self.ds, &load);
        let class = self.ds.ammo(ammo).map(|a| a.stow_class());
        let k = match class {
            Some(StowClass::MainGun) => 0,
            Some(StowClass::Autocannon) => 1,
            _ => 2,
        };
        if by[k] > cap[k] {
            self.status = format!("THE RACKS HOLD {} OF THESE", cap[k]);
            return;
        }
        // An empty list means the stock load; keep at least one round listed.
        if load.is_empty() {
            self.status = "AT LEAST ONE ROUND".into();
            return;
        }
        self.cfg.load = load;
        self.status.clear();
    }

    fn step(&mut self, f: WField, d: i32, shift: bool) {
        let ds = self.ds.clone();
        match f {
            WField::Saved if !self.saved.is_empty() => {
                let i = self.saved.iter().position(|c| c.id() == self.cfg.id()).map_or(-1, |i| i as i32);
                let n = self.saved.len() as i32;
                self.cfg = self.saved[((i + d).rem_euclid(n)) as usize].clone();
            }
            WField::Base => {
                let list = bases(&ds, self.year);
                if list.is_empty() {
                    return;
                }
                let n = list.len() as i32;
                let i = list.iter().position(|b| b == &self.cfg.base).map_or(0, |i| i as i32);
                let name = self.cfg.name.clone();
                self.cfg = VehicleConfig::stock(&list[((i + d).rem_euclid(n)) as usize], &name);
            }
            WField::Year => self.year = (self.year + d).clamp(1970, 2030),
            WField::Opponent => {
                let list = opponents(&ds, self.year);
                if list.is_empty() {
                    return;
                }
                let n = list.len() as i32;
                let i = list.iter().position(|v| v == &self.opponent).map_or(-1, |i| i as i32);
                self.opponent = list[((i + d).rem_euclid(n)) as usize].clone();
            }
            WField::Rules => {
                self.cfg.what_if = !self.cfg.what_if;
                // Leaving WHAT-IF drops modules that only fit there.
                let base = self.cfg.base.clone();
                let what_if = self.cfg.what_if;
                self.cfg.modules.retain(|m| ds.module(m).is_some_and(|m| m.fits(&base, what_if)));
            }
            WField::Slot(s) => {
                let list = ds.modules_for(&self.cfg.base, s, self.cfg.what_if);
                let cur = self.module_in(s).map(|m| m.id.clone()).unwrap_or_default();
                let n = list.len() as i32;
                let i = list.iter().position(|m| m.id == cur).map_or(0, |i| i as i32);
                let next = list[((i + d).rem_euclid(n)) as usize];
                let base = self.cfg.base.clone();
                self.cfg.modules.retain(|m| ds.module(m).is_none_or(|x| x.slot != s));
                if !next.is_stock(&base) {
                    self.cfg.modules.push(next.id.clone());
                }
                // A new gun takes other rounds: back to its stock load.
                if s == Slot::MainGun {
                    self.cfg.load.clear();
                }
                let (r, _) = ds.loadable(&VehicleConfig { load: Vec::new(), ..self.cfg.clone() }).unwrap_or_default();
                self.cfg.load.retain(|(a, _)| r.contains(a));
            }
            WField::Round(i) => {
                let Some(id) = self.loadable().0.get(i).cloned() else { return };
                let n = self.counts().iter().find(|(a, _)| a == &id).map_or(0, |x| x.1) as i64;
                let k = if shift { 5 } else { 1 } * d as i64;
                self.set_load(&id, n + k);
                return;
            }
            _ => {}
        }
        self.scroll = 0.0;
        self.status.clear();
    }

    pub fn buttons(&self, screen: P2) -> Vec<Button<WAction>> {
        let mut out = Vec::new();
        let x = 40.0;
        let mut y = TOP;
        for (k, f) in self.fields().into_iter().enumerate() {
            if matches!(f, WField::Slot(_)) && !matches!(self.fields().get(k.wrapping_sub(1)), Some(WField::Slot(_))) {
                y += 28.0;
            }
            if matches!(f, WField::Round(0) | WField::Opponent) {
                y += 28.0;
            }
            if y + ROW_H > screen[1] - 110.0 {
                break;
            }
            let rw = COL_W - 2.0 * (STEP_W + 2.0);
            let act = if f == WField::Name { WAction::Focus(f) } else { WAction::Step(f, 1) };
            out.push(
                Button::new(Rect::new(x, y, rw, ROW_H), Look::Row, self.label(f), act)
                    .value(self.value(f))
                    .tip(Self::tip(f))
                    .active(k == self.focus),
            );
            if f != WField::Name {
                let sx = x + rw + 2.0;
                out.push(Button::new(Rect::new(sx, y, STEP_W, ROW_H), Look::Bar, "-", WAction::Step(f, -1)).key("-"));
                out.push(
                    Button::new(Rect::new(sx + STEP_W + 2.0, y, STEP_W, ROW_H), Look::Bar, "+", WAction::Step(f, 1))
                        .key("="),
                );
            }
            y += ROW_STEP;
        }
        let y = screen[1] - 80.0;
        let ok = self.resolved().is_ok();
        let saved = self.saved.iter().any(|c| c.id() == self.cfg.id());
        let mut items: Vec<(&str, WAction, &'static str, bool, &str)> = vec![
            ("BACK", WAction::Back, "ESC", true, "BACK (UNSAVED CHANGES ARE DROPPED)"),
            ("NEW", WAction::New, "F2", true, "START AGAIN FROM THE STOCK VEHICLE"),
            ("SAVE", WAction::Save, "CTRL+S", ok, "SAVE NEXT TO THE OPTIONS FILE (CONFIGS/)"),
            ("DELETE", WAction::Delete, "DEL", saved, "DELETE THE SAVED CONFIGURATION"),
            (
                "DUEL",
                WAction::Duel,
                "F5",
                ok && self.duel_rx.is_none() && !self.opponent.is_empty(),
                "BOTH FIRING, FRONT ON, AT 1, 2 AND 3 KM: WHO KNOCKS OUT THE OTHER FIRST (40 TRIALS EACH)",
            ),
        ];
        if self.platoon.is_some() {
            items.push(("USE IN PLATOON", WAction::Use, "ENTER", ok, "SAVE AND FIELD IT IN THE PLATOON"));
        }
        let mut bx = 40.0;
        for (label, a, key, en, tip) in items {
            let bw = hud::text_w(label, style::FONT_M) + hud::text_w(key, style::FONT_S) + 44.0;
            out.push(Button::new(Rect::new(bx, y, bw, 38.0), Look::Menu, label, a).key(key).enabled(en).tip(tip));
            bx += bw + 8.0;
        }
        out
    }

    pub fn update(&mut self, inp: &Input) -> Option<Request> {
        self.poll_duel();
        let fields = self.fields();
        self.focus = self.focus.min(fields.len().saturating_sub(1));
        let f = fields.get(self.focus).copied().unwrap_or(WField::Base);
        let b = self.buttons(inp.screen);
        let mut a = hud::clicked(&b, inp.mouse, inp.left_pressed);
        if inp.right_pressed
            && let Some(Button { action: WAction::Step(g, _), .. }) = hud::hovered(&b, inp.mouse)
        {
            a = Some(WAction::Step(*g, -1));
        }
        let naming = f == WField::Name;
        if naming && !inp.ctrl {
            for k in &inp.pressed {
                let c = match k {
                    Key::Char(c) if c.is_ascii_alphanumeric() => Some(c.to_ascii_uppercase()),
                    Key::Num(n) => char::from_digit(*n as u32, 10),
                    Key::Space => Some(' '),
                    Key::Minus => Some('-'),
                    _ => None,
                };
                if let Some(c) = c
                    && self.cfg.name.chars().count() < NAME_MAX
                {
                    self.cfg.name.push(c);
                }
            }
            if inp.hit(Key::Backspace) {
                self.cfg.name.pop();
            }
        } else {
            for (k, act) in [
                (Key::Minus, WAction::Step(f, -1)),
                (Key::Left, WAction::Step(f, -1)),
                (Key::Equal, WAction::Step(f, 1)),
                (Key::Right, WAction::Step(f, 1)),
                (Key::Delete, WAction::Delete),
            ] {
                if inp.hit(k) {
                    a = Some(act);
                }
            }
        }
        if inp.hit(Key::Escape) {
            a = Some(WAction::Back);
        }
        if inp.hit(Key::F(2)) {
            a = Some(WAction::New);
        }
        if inp.hit(Key::F(5)) {
            a = Some(WAction::Duel);
        }
        if inp.ctrl && inp.hit(Key::Char('s')) {
            a = Some(WAction::Save);
        }
        if inp.hit(Key::Enter) && self.platoon.is_some() {
            a = Some(WAction::Use);
        }
        let n = fields.len();
        if inp.hit(Key::Down) || inp.hit(Key::PageDown) || inp.hit(Key::Tab) {
            self.focus = (self.focus + 1) % n;
        }
        if inp.hit(Key::Up) || inp.hit(Key::PageUp) {
            self.focus = (self.focus + n - 1) % n;
        }
        let sheet = database::sheet_body(self.sheet_frame(inp.screen));
        if sheet.contains(inp.mouse) {
            self.scroll = (self.scroll - inp.wheel * 60.0).max(0.0);
        }
        let a = a?;
        if b.iter().any(|x| x.action == a && !x.enabled) {
            return None;
        }
        match a {
            WAction::Step(g, d) => {
                if let Some(k) = fields.iter().position(|x| *x == g) {
                    self.focus = k;
                }
                self.step(g, d, inp.shift);
            }
            WAction::Focus(g) => {
                if let Some(k) = fields.iter().position(|x| *x == g) {
                    self.focus = k;
                }
            }
            WAction::Back => return Some(Request::Back),
            WAction::Duel => self.start_duel(),
            WAction::New => {
                let base = self.cfg.base.clone();
                self.cfg = VehicleConfig::stock(&base, "CUSTOM");
                self.status = "STOCK VEHICLE".into();
            }
            WAction::Save | WAction::Use => {
                if self.cfg.name.trim().is_empty() {
                    self.status = "NAME IT FIRST".into();
                    return None;
                }
                self.cfg.name = self.cfg.name.trim().to_owned();
                match userdata::save_config(&self.cfg) {
                    Ok(p) => {
                        self.status = format!("SAVED {}", p.display());
                        self.saved = userdata::load_configs();
                    }
                    Err(e) => {
                        self.status = format!("NOT SAVED: {e}");
                        return None;
                    }
                }
                if a == WAction::Use {
                    return Some(Request::Use(self.cfg.clone(), self.platoon));
                }
            }
            WAction::Delete => {
                self.status = match userdata::delete_config(&self.cfg) {
                    Ok(()) => "DELETED".into(),
                    Err(e) => format!("NOT DELETED: {e}"),
                };
                self.saved = userdata::load_configs();
            }
        }
        None
    }

    fn sheet_frame(&self, screen: P2) -> Rect {
        let x = 40.0 + COL_W + 20.0;
        Rect::new(x, TOP - 10.0, (screen[0] - 40.0 - x).max(300.0), screen[1] - TOP - 100.0)
    }

    pub fn draw(&self, f: &mut Frame, bd: &Backdrop, inp: &Input) {
        let screen = inp.screen;
        bd.draw(f, screen);
        menu::heading(
            f,
            40.0,
            50.0,
            "WORKSHOP",
            "CONFIGURE A VEHICLE: MODULES BORROW THEIR NUMBERS FROM REAL DESIGNS' DATA FILES",
        );
        let d = self.sheet_frame(screen);
        hud::panel(f, d);
        let (sheet, err): (Sheet, Option<String>) = match self.resolved() {
            Ok(v) => (database::vehicle_sheet(&self.ds, &v), None),
            Err(e) => {
                let base = self.ds.vehicle(&self.cfg.base);
                match base {
                    Some(v) => (database::vehicle_sheet(&self.ds, v), Some(e)),
                    None => return,
                }
            }
        };
        let max = (database::content_h(&sheet) - database::sheet_body(d).h + 10.0).max(0.0);
        database::draw_sheet(f, &sheet, d, self.scroll.min(max), inp.mouse);
        // Load and rack summary, and whether the configuration is in service in the year.
        let (_, cap) = self.loadable();
        let have = sim_data::load_by_class(&self.ds, &self.counts());
        let mut info = vec![format!(
            "RACKS  MAIN GUN {}/{}   AUTOCANNON {}/{}   MISSILES {}/{}",
            have[0], cap[0], have[1], cap[1], have[2], cap[2]
        )];
        let mut colour = style::TEXT_DIM;
        match (&err, self.resolved()) {
            (Some(e), _) => {
                info.push(format!("CANNOT BUILD: {e}"));
                colour = style::HOSTILE;
            }
            (None, Ok(v)) if !v.in_service.contains(self.year) => {
                info.push(format!("NOT IN SERVICE IN {} (FROM {})", self.year, v.in_service.from));
                colour = style::AMBER;
            }
            (None, Ok(v)) => info.push(format!(
                "{} · {:.1} T · IN SERVICE FROM {}",
                v.id.to_uppercase(),
                v.mobility.combat_mass_kg.get() / 1000.0,
                v.in_service.from
            )),
            _ => {}
        }
        // The last duel test, if it is of this configuration.
        if let Some((id, name, rows)) = &self.duel
            && *id == self.cfg.id()
        {
            let cells: Vec<String> = rows
                .iter()
                .map(|r| {
                    format!("{:.0} KM {:.0}/{:.0}", r.range_m / 1000.0, r.shooter_wins * 100.0, r.target_wins * 100.0)
                })
                .collect();
            info.push(format!("DUEL VS {name}, % WON/LOST OF {DUEL_TRIALS}: {}", cells.join(" · ")));
        } else if self.duel_rx.is_some() {
            info.push("DUEL RUNNING...".into());
        }
        let mut y = screen[1] - 110.0;
        for l in info.iter().rev() {
            f.text(l, 40.0, y, style::FONT_S, colour);
            y -= 18.0;
        }
        let bs = self.buttons(screen);
        menu::draw_buttons(f, &bs, inp.mouse, screen);
        if !self.status.is_empty() {
            f.text(&self.status, 40.0, screen[1] - 30.0, style::FONT_S, style::AMBER);
        }
    }
}
