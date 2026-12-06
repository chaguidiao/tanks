//! Sustainment in the scenario editor: re-arm and refuel events (`ScenarioDef.logistics`, C1/C4),
//! truck cargo (`UnitDef.cargo`, C5), battery restock loads (`BatteryAssign.resupplies`, C3) and
//! bridge demolitions (`SideDef.demolitions`, D8). LOGI and CARGO pages; D places a demolition
//! at the cursor on the OBST page.

use super::*;
use sim_data::{CargoAssign, DemolitionDef, LogisticsEventDef, LogisticsKind};

/// Event time step and limit (s).
const EV_STEP_S: f64 = 300.0;
const EV_MAX_S: f64 = 6.0 * 3600.0;
const FRACTION_STEP: f64 = 0.1;
const CARGO_FUEL_STEP: f64 = 100.0;
const CARGO_ROUNDS_STEP: u32 = 10;
const DEMO_TIME_STEP_S: f64 = 300.0;
const DEMO_DIST_STEP_M: f64 = 100.0;

impl ScenarioEditor {
    // ------------------------------------------------------------------ events (C1, C4)

    fn event(&self) -> Option<&LogisticsEventDef> {
        self.def.logistics.get(self.ev_sel)
    }

    /// Callsigns of the side's platoons, in unit order.
    fn platoons_of(&self, side: usize) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for p in self.def.sides[side].units.iter().filter_map(|u| u.platoon.clone()) {
            if !v.contains(&p) {
                v.push(p);
            }
        }
        v
    }

    pub(super) fn step_events(&mut self, f: Field, dir: i8) -> bool {
        match f {
            Field::EvSel => {
                let n = self.def.logistics.len();
                if n == 0 {
                    self.status = "NO EVENT: ADD ONE".into();
                    return false;
                }
                self.ev_sel = (self.ev_sel as i64 + i64::from(dir)).rem_euclid(n as i64) as usize;
                return false;
            }
            Field::EvAdd => {
                self.def.logistics.push(LogisticsEventDef {
                    at_s: 1800.0,
                    side: self.side,
                    platoons: vec![],
                    kind: LogisticsKind::Rearm { fraction: 1.0 },
                });
                self.ev_sel = self.def.logistics.len() - 1;
                self.status = "EVENT ADDED".into();
                return true;
            }
            Field::EvDel => {
                if self.ev_sel >= self.def.logistics.len() {
                    return false;
                }
                self.def.logistics.remove(self.ev_sel);
                self.ev_sel = self.ev_sel.saturating_sub(1);
                self.status = "EVENT REMOVED".into();
                return true;
            }
            _ => {}
        }
        let sides = self.def.sides.len();
        let Some(side_now) = self.event().map(|e| e.side) else {
            self.status = "ADD AN EVENT FIRST".into();
            return false;
        };
        let batteries: Vec<String> =
            self.def.sides[side_now.min(sides - 1)].fire_support.iter().map(|b| b.callsign.clone()).collect();
        let platoons = self.platoons_of(side_now.min(sides - 1));
        let d = f64::from(dir);
        let e = &mut self.def.logistics[self.ev_sel];
        match f {
            Field::EvTime => e.at_s = (e.at_s + EV_STEP_S * d).clamp(0.0, EV_MAX_S),
            Field::EvSide => {
                e.side = (e.side as i64 + i64::from(dir)).rem_euclid(sides as i64) as usize;
                e.platoons.clear();
                if let LogisticsKind::Battery { callsign, .. } = &mut e.kind {
                    callsign.clear();
                }
            }
            Field::EvKind => {
                let kinds = ["REARM", "REFUEL", "BATTERY"];
                let cur = match e.kind {
                    LogisticsKind::Rearm { .. } => 0,
                    LogisticsKind::Refuel { .. } => 1,
                    LogisticsKind::Battery { .. } => 2,
                };
                let next = (cur + i64::from(dir)).rem_euclid(kinds.len() as i64);
                let fraction = match e.kind {
                    LogisticsKind::Rearm { fraction } | LogisticsKind::Refuel { fraction } => fraction,
                    _ => 1.0,
                };
                e.kind = match next {
                    0 => LogisticsKind::Rearm { fraction },
                    1 => LogisticsKind::Refuel { fraction },
                    _ => {
                        let Some(first) = batteries.first() else {
                            self.status = "THE SIDE HAS NO BATTERY (FIRES PAGE)".into();
                            return false;
                        };
                        e.platoons.clear();
                        LogisticsKind::Battery { callsign: first.clone(), he: 100, smoke: 0 }
                    }
                };
            }
            Field::EvTarget => match &mut e.kind {
                LogisticsKind::Battery { callsign, .. } => {
                    let list: Vec<&str> = batteries.iter().map(String::as_str).collect();
                    if list.is_empty() {
                        return false;
                    }
                    *callsign = list[cycle(&list, &callsign.as_str(), dir)].to_owned();
                }
                _ => {
                    // ALL, then each platoon.
                    let mut list: Vec<Option<&String>> = vec![None];
                    list.extend(platoons.iter().map(Some));
                    let cur = e.platoons.first();
                    let at = list.iter().position(|p| *p == cur).unwrap_or(0);
                    let next = list[(at as i64 + i64::from(dir)).rem_euclid(list.len() as i64) as usize];
                    e.platoons = next.cloned().into_iter().collect();
                }
            },
            Field::EvAmount => match &mut e.kind {
                LogisticsKind::Rearm { fraction } | LogisticsKind::Refuel { fraction } => {
                    *fraction = (((*fraction + FRACTION_STEP * d).clamp(0.1, 1.0)) * 10.0).round() / 10.0;
                }
                LogisticsKind::Battery { he, .. } => {
                    *he = (i64::from(*he) + i64::from(dir) * 10).clamp(0, 999) as u32;
                }
            },
            Field::EvSmoke => match &mut e.kind {
                LogisticsKind::Battery { smoke, .. } => {
                    *smoke = (i64::from(*smoke) + i64::from(dir) * 10).clamp(0, 999) as u32;
                }
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    pub(super) fn value_events(&self, f: Field) -> String {
        match f {
            Field::EvSel => {
                format!(
                    "{} OF {}",
                    if self.def.logistics.is_empty() { 0 } else { self.ev_sel + 1 },
                    self.def.logistics.len()
                )
            }
            Field::EvAdd | Field::EvDel => String::new(),
            _ => {
                let Some(e) = self.event() else { return "-".into() };
                match f {
                    Field::EvTime => format::clock(f64::from(self.def.start_time_s) + e.at_s),
                    Field::EvSide => self.def.sides.get(e.side).map_or("-".into(), |s| s.name.clone()),
                    Field::EvKind => match e.kind {
                        LogisticsKind::Rearm { .. } => "REARM",
                        LogisticsKind::Refuel { .. } => "REFUEL",
                        LogisticsKind::Battery { .. } => "BATTERY",
                    }
                    .into(),
                    Field::EvTarget => match &e.kind {
                        LogisticsKind::Battery { callsign, .. } => callsign.clone(),
                        _ if e.platoons.is_empty() => "ALL PLATOONS".into(),
                        _ => format!("PLATOON {}", e.platoons.join(" ")),
                    },
                    Field::EvAmount => match e.kind {
                        LogisticsKind::Rearm { fraction } | LogisticsKind::Refuel { fraction } => {
                            format!("{:.0} %", fraction * 100.0)
                        }
                        LogisticsKind::Battery { he, .. } => format!("{he} HE"),
                    },
                    Field::EvSmoke => match e.kind {
                        LogisticsKind::Battery { smoke, .. } => format!("{smoke} SMOKE"),
                        _ => "-".into(),
                    },
                    _ => String::new(),
                }
            }
        }
    }

    pub(super) fn lines_events(&self) -> Vec<(String, Rgba)> {
        let mut v = vec![(
            "OFF-MAP LOGPAC: AT THE TIME THE PLATOONS (OR BATTERY) ARE REFILLED AT ONCE".into(),
            style::TEXT_DIM,
        )];
        for (k, e) in self.def.logistics.iter().enumerate().take(4) {
            let what = match &e.kind {
                LogisticsKind::Rearm { fraction } => format!("REARM {:.0} %", fraction * 100.0),
                LogisticsKind::Refuel { fraction } => format!("REFUEL {:.0} %", fraction * 100.0),
                LogisticsKind::Battery { callsign, he, smoke } => format!("{callsign} +{he} HE +{smoke} SMOKE"),
            };
            let side = self.def.sides.get(e.side).map_or("-", |s| s.name.as_str());
            let mark = if k == self.ev_sel { ">" } else { " " };
            v.push((
                format!("{mark}{} {side} {what}", format::clock(f64::from(self.def.start_time_s) + e.at_s)),
                if k == self.ev_sel { style::TEXT } else { style::TEXT_DIM },
            ));
        }
        v
    }

    // ------------------------------------------------------------------ truck cargo (C5)

    /// The selected supply truck, if it is a vehicle whose type carries cargo.
    fn truck_sel(&self, ds: &DataSet) -> Option<(usize, usize)> {
        let Some(Sel::Unit(s, u)) = self.sel else { return None };
        let unit = &self.def.sides[s].units[u];
        (unit.squad.is_none() && ds.vehicle(&unit.vehicle).is_some_and(|v| v.cargo.is_some())).then_some((s, u))
    }

    /// Round types the side's vehicles carry, in service at its year: what a truck can bring.
    fn cargo_round_types(&self, side: usize, ds: &DataSet) -> Vec<String> {
        let year = self.def.sides[side].tech_year.unwrap_or(self.def.date.0);
        let mut v: Vec<String> = Vec::new();
        for u in &self.def.sides[side].units {
            let Some(d) = ds.vehicle(&u.vehicle) else { continue };
            for l in &d.armament.load {
                if l.stowed_in(year)
                    && ds.ammo(&l.ammo).is_some_and(|a| a.in_service.contains(year))
                    && !v.contains(&l.ammo)
                {
                    v.push(l.ammo.clone());
                }
            }
        }
        for u in &self.def.sides[side].units {
            for (id, _) in u.cargo.iter().flat_map(|c| &c.rounds) {
                if !v.contains(id) {
                    v.push(id.clone());
                }
            }
        }
        v.sort();
        v
    }

    pub(super) fn step_cargo(&mut self, f: Field, dir: i8, ds: &DataSet) -> bool {
        let Some((s, u)) = self.truck_sel(ds) else {
            self.status = "SELECT A SUPPLY TRUCK".into();
            return false;
        };
        let types = self.cargo_round_types(s, ds);
        let (fuel, rounds, smoke) = self.stock_for(s, ds);
        let truck = &mut self.def.sides[s].units[u];
        if f == Field::CgFill {
            truck.cargo = match truck.cargo {
                Some(_) => None,
                None => Some(CargoAssign {
                    fuel_l: fuel.min(
                        ds.vehicle(&truck.vehicle).and_then(|v| v.cargo.as_ref()).map_or(fuel, |c| c.fuel_l.get()),
                    ),
                    rounds,
                    smoke_salvos: smoke,
                }),
            };
            return true;
        }
        let Some(c) = &mut truck.cargo else {
            self.status = "CARGO IS THE TYPE'S DEFAULT: CLICK CARGO FIRST".into();
            return false;
        };
        match f {
            Field::CgFuel => c.fuel_l = (c.fuel_l + CARGO_FUEL_STEP * f64::from(dir)).clamp(0.0, 20_000.0),
            Field::CgSmoke => c.smoke_salvos = (i64::from(c.smoke_salvos) + i64::from(dir) * 4).clamp(0, 999) as u32,
            Field::CgRound => {
                if types.is_empty() {
                    return false;
                }
                self.cg_round = types[cycle(&types, &self.cg_round, dir)].clone();
                return false;
            }
            Field::CgRounds => {
                if !types.contains(&self.cg_round) {
                    match types.first() {
                        Some(t) => self.cg_round = t.clone(),
                        None => return false,
                    }
                }
                let id = self.cg_round.clone();
                let cur = c.rounds.iter().find(|r| r.0 == id).map_or(0, |r| r.1);
                let n = (i64::from(cur) + i64::from(dir) * i64::from(CARGO_ROUNDS_STEP)).clamp(0, 9999) as u32;
                c.rounds.retain(|r| r.0 != id);
                if n > 0 {
                    c.rounds.push((id, n));
                    c.rounds.sort();
                }
            }
            _ => return false,
        }
        true
    }

    pub(super) fn value_cargo(&self, f: Field, ds: &DataSet) -> String {
        let Some((s, u)) = self.truck_sel(ds) else { return "-".into() };
        let truck = &self.def.sides[s].units[u];
        let Some(c) = &truck.cargo else {
            return if f == Field::CgFill { "TYPE DEFAULT".into() } else { "-".into() };
        };
        match f {
            Field::CgFill => "CUSTOM".into(),
            Field::CgFuel => format!("{:.0} L", c.fuel_l),
            Field::CgSmoke => format!("{} SALVOS", c.smoke_salvos),
            Field::CgRound => {
                let id = if self.cg_round.is_empty() { "-" } else { self.cg_round.as_str() };
                ds.ammo(id).map_or(id.to_uppercase(), |a| a.name.to_uppercase())
            }
            Field::CgRounds => {
                format!("{}", c.rounds.iter().find(|r| r.0 == self.cg_round).map_or(0, |r| r.1))
            }
            _ => String::new(),
        }
    }

    pub(super) fn lines_cargo(&self, ds: &DataSet) -> Vec<(String, Rgba)> {
        let Some((s, u)) = self.truck_sel(ds) else {
            return vec![("SELECT A SUPPLY TRUCK (LMB) TO SET WHAT IT CARRIES".into(), style::TEXT_DIM)];
        };
        let truck = &self.def.sides[s].units[u];
        let mut v = vec![(format!("{} ({})", truck.callsign, self.def.sides[s].name), style::AMBER)];
        match &truck.cargo {
            None => v.push(("THE TYPE'S DEFAULT FILL: THE ROUNDS ITS SIDE CARRIES".into(), style::TEXT_DIM)),
            Some(c) => {
                let total: u32 = c.rounds.iter().map(|r| r.1).sum();
                v.push((
                    format!("{:.0} L   {total} ROUNDS   {} SMOKE SALVOS (NOT CAPPED)", c.fuel_l, c.smoke_salvos),
                    style::TEXT,
                ));
            }
        }
        v
    }

    // ------------------------------------------------------------------ demolitions (D8)

    /// The selected demolition, if it belongs to the side being edited.
    pub(super) fn demo_sel(&self) -> Option<usize> {
        match self.sel {
            Some(Sel::Demolition(s, k)) if s == self.side => Some(k),
            _ => None,
        }
    }

    /// D: a bridge demolition of the side at `at` (the bridge nearest it is blown), set to fire
    /// when an enemy comes within 300 m.
    pub(super) fn place_demolition(&mut self, at: [f64; 2]) {
        let side = self.side;
        self.def.sides[side].demolitions.push(DemolitionDef {
            at,
            at_s: None,
            code_word: None,
            enemy_within_m: Some(300.0),
        });
        self.sel = Some(Sel::Demolition(side, self.def.sides[side].demolitions.len() - 1));
        self.page = Page::Obstacles;
        self.focus = 5;
        self.status = "DEMOLITION PLACED: PUT IT ON A BRIDGE".into();
        self.unsaved = true;
    }

    pub(super) fn step_demo(&mut self, f: Field, dir: i8, ds: &DataSet) -> bool {
        let s = self.side;
        if f == Field::DemSel {
            let n = self.def.sides[s].demolitions.len();
            if n == 0 {
                self.status = "NO DEMOLITION: D PLACES ONE AT THE CURSOR".into();
                return false;
            }
            let k = self.demo_sel().map_or(0, |k| (k as i64 + i64::from(dir)).rem_euclid(n as i64) as usize);
            self.sel = Some(Sel::Demolition(s, k));
            return false;
        }
        let Some(k) = self.demo_sel() else {
            self.status = "SELECT A DEMOLITION FIRST".into();
            return false;
        };
        let words: Vec<String> = ds
            .doctrine
            .iter()
            .find(|p| p.id == self.def.sides[s].doctrine)
            .map(|p| p.code_words.clone())
            .unwrap_or_default();
        let dm = &mut self.def.sides[s].demolitions[k];
        let d = f64::from(dir);
        match f {
            Field::DemTime => {
                let v = dm.at_s.unwrap_or(0.0) + DEMO_TIME_STEP_S * d;
                dm.at_s = (v >= DEMO_TIME_STEP_S).then_some(v.min(7200.0));
            }
            Field::DemWord => {
                let mut list: Vec<Option<String>> = vec![None];
                list.extend(words.into_iter().map(Some));
                dm.code_word = list[cycle(&list, &dm.code_word, dir)].clone();
            }
            Field::DemEnemy => {
                let v = dm.enemy_within_m.unwrap_or(0.0) + DEMO_DIST_STEP_M * d;
                dm.enemy_within_m = (v >= DEMO_DIST_STEP_M).then_some(v.min(3000.0));
            }
            _ => return false,
        }
        true
    }

    pub(super) fn value_demo(&self, f: Field) -> String {
        if f == Field::DemSel {
            return match self.demo_sel() {
                Some(k) => format!("{} OF {}", k + 1, self.def.sides[self.side].demolitions.len()),
                None => format!("{} OF THE SIDE", self.def.sides[self.side].demolitions.len()),
            };
        }
        let Some(k) = self.demo_sel() else { return "-".into() };
        let d = &self.def.sides[self.side].demolitions[k];
        match f {
            Field::DemTime => d.at_s.map_or("NEVER".into(), |t| format::clock(f64::from(self.def.start_time_s) + t)),
            Field::DemWord => d.code_word.clone().unwrap_or_else(|| "NONE".into()),
            Field::DemEnemy => d.enemy_within_m.map_or("NEVER".into(), |m| format!("{m:.0} M")),
            _ => String::new(),
        }
    }

    pub(super) fn lines_demo(&self) -> Vec<(String, Rgba)> {
        let n: Vec<String> = self.def.sides.iter().map(|s| format!("{} {}", s.name, s.demolitions.len())).collect();
        vec![
            (format!("DEMOLITIONS   {}   D PLACES ONE ON A BRIDGE", n.join("   ")), style::TEXT_DIM),
            ("FIRES AT THE FIRST OF ITS TRIGGERS; NONE SET = NEVER".into(), style::TEXT_DIM),
        ]
    }

    pub(super) fn draw_demolitions(&self, f: &mut Frame, cam: &Camera) {
        for (si, side) in self.def.sides.iter().enumerate() {
            let c = if si == 0 { style::FRIENDLY } else { style::HOSTILE };
            for (k, d) in side.demolitions.iter().enumerate() {
                let sel = self.sel == Some(Sel::Demolition(si, k));
                let c = if sel { style::SELECT } else { c };
                let p = cam.to_screen(d.at);
                // A cross in a circle: the charge on the bridge.
                f.circle_lines(p, 9.0, c);
                f.line([p[0] - 6.0, p[1] - 6.0], [p[0] + 6.0, p[1] + 6.0], 1.5, c);
                f.line([p[0] - 6.0, p[1] + 6.0], [p[0] + 6.0, p[1] - 6.0], 1.5, c);
                f.text("DEMO", p[0] + 13.0, p[1] - 6.0, style::FONT_L - 10, c);
                if sel && let Some(m) = d.enemy_within_m {
                    f.circle_lines(p, (m / cam.mpp) as f32, style::TEXT_DIM);
                }
            }
        }
    }

    // ------------------------------------------------------------------ battery restock (C3)

    pub(super) fn step_resupplies(&mut self, dir: i8, ds: &DataSet) -> bool {
        let Some(k) = self.battery_sel() else {
            self.status = "SELECT A BATTERY FIRST".into();
            return false;
        };
        let b = &mut self.def.sides[self.side].fire_support[k];
        let stock = ds.fires.battery(&b.battery).and_then(|d| d.resupply.as_ref()).map_or(0, |r| r.loads);
        let v = i64::from(b.resupplies.unwrap_or(stock)) + i64::from(dir);
        let v = v.clamp(0, 9) as u32;
        b.resupplies = (v != stock).then_some(v);
        true
    }

    pub(super) fn value_resupplies(&self, ds: &DataSet) -> String {
        let Some(k) = self.battery_sel() else { return "-".into() };
        let b = &self.def.sides[self.side].fire_support[k];
        let stock = ds.fires.battery(&b.battery).and_then(|d| d.resupply.as_ref());
        match (b.resupplies, stock) {
            (Some(n), _) => format!("{n} LOADS"),
            (None, Some(r)) => format!("{} (TYPE DEFAULT)", r.loads),
            (None, None) => "NO RESTOCK".into(),
        }
    }
}
