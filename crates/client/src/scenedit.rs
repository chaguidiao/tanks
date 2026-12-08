//! Scenario editor (DESIGN.md §10.4, §11): place and orient units, group them into platoons, put
//! squads on the ground or into carriers (TODO G9), set objectives, supply points (M8c), date and
//! start time, weather, then save to `data/scenarios/<id>.ron` and play.
//!
//! The left panel has one page per area (UNITS, TIME / WEATHER). Each page is a list of value
//! rows: a click or `+` steps a value forward, `-` back; PGUP / PGDN move the keyboard focus over
//! the rows and `-` / `=` step the focused one. The panel is built by [`ScenarioEditor::buttons`]
//! (the same layout for hit-testing and drawing) and every hotkey issues the same [`EdAction`].

use sim_data::{
    BatteryAssign, DataSet, Mission, ObjectiveDef, ObstacleDef, ScenarioDef, SideDef, SupplyPointDef, UnitDef,
    VictoryDef,
};

mod ai;
mod air;
mod comms;
mod logi;
mod text;
mod weather;

use crate::format;
use crate::hud::{self, Button, Look, Rect};
use crate::render::{Frame, Input, Key, P2, Rgba};
use crate::style;
use crate::symbols;
use crate::view::Camera;

/// Pick radius for units and objectives (px).
const PICK_PX: f32 = 14.0;
/// Tanks per platoon (ATP 3-20.15 ch. 1: four-tank platoon).
const PLATOON_SIZE: usize = 4;
/// Squads per dismounted platoon (ATP 3-21.8 (2016) ch. 1: three rifle squads).
const SQUAD_PLATOON_SIZE: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sel {
    Unit(usize, usize),
    Objective(usize),
    /// A fire-support battery: (side, index in `fire_support`).
    Battery(usize, usize),
    /// Supply point (side, index).
    Supply(usize, usize),
    /// Obstacle (side, index) (M8d).
    Obstacle(usize, usize),
    /// Ground jammer (side, index) (M8e).
    Jammer(usize, usize),
    /// Weapon-locating radar (side, index) (F13/F14).
    Radar(usize, usize),
    /// Bridge demolition (side, index) (M8d).
    Demolition(usize, usize),
    /// The side's maintenance collection point (TODO C6).
    Umcp(usize),
}

#[derive(Debug, Default)]
pub struct Effects {
    pub save: bool,
    pub play: bool,
}

// ---------------------------------------------------------------------------------------------
// Panel model: pages, value rows and the actions the buttons and hotkeys issue.
// ---------------------------------------------------------------------------------------------

/// A page of the editor panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Units,
    Weather,
    Fires,
    Victory,
    Obstacles,
    Text,
    Comms,
    Logi,
    Cargo,
    Ai,
}

impl Page {
    pub const ALL: [Page; 10] = [
        Page::Units,
        Page::Weather,
        Page::Fires,
        Page::Victory,
        Page::Obstacles,
        Page::Text,
        Page::Comms,
        Page::Logi,
        Page::Cargo,
        Page::Ai,
    ];

    fn label(self) -> &'static str {
        match self {
            Page::Units => "UNITS",
            Page::Weather => "TIME/WX",
            Page::Fires => "FIRES",
            Page::Victory => "VICTORY",
            Page::Obstacles => "OBST",
            Page::Text => "TEXT",
            Page::Comms => "COMMS",
            Page::Logi => "LOGI",
            Page::Cargo => "CARGO",
            Page::Ai => "AI",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Page::Units => "1",
            Page::Weather => "2",
            Page::Fires => "3",
            Page::Victory => "4",
            Page::Obstacles => "5",
            Page::Text => "6",
            Page::Comms => "7",
            Page::Logi => "8",
            Page::Cargo => "9",
            Page::Ai => "0",
        }
    }

    fn tip(self) -> &'static str {
        match self {
            Page::Units => "SIDES, DOCTRINE, VEHICLES, SQUADS AND PLATOONS",
            Page::Weather => "DATE, START TIME, WEATHER PRESET, WIND, LATITUDE, MOON AND WEATHER CHANGES",
            Page::Fires => "FIRE SUPPORT: BATTERIES PER SIDE (B PLACES ONE AT THE CURSOR) AND AIR ASSETS",
            Page::Victory => "VICTORY CONDITIONS: TIME LIMIT, OBJECTIVE, ATTACKER, LOSS LIMIT",
            Page::Obstacles => {
                "OBSTACLES PER SIDE: DITCH, WIRE, ABATIS, TEETH, MINEFIELD (X AT EACH END); BRIDGE DEMOLITIONS (D)"
            }
            Page::Text => "SCENARIO NAME, SIDE NAMES, OBJECTIVE NAMES AND THE BRIEFING",
            Page::Comms => "JAMMERS (J), DIRECTION FINDERS (F), COUNTER-BATTERY RADARS (K) AND THE REALISM OPTIONS",
            Page::Logi => "RE-ARM, REFUEL AND BATTERY RESTOCK EVENTS AT SET TIMES (OFF-MAP LOGPACS)",
            Page::Cargo => "WHAT THE SELECTED SUPPLY TRUCK CARRIES",
            Page::Ai => {
                "COMMANDER AI TASKS OF A SIDE: MISSION, PLATOONS, START, RELEASE ON CONTACT (A, B, N AT THE CURSOR)"
            }
        }
    }

    fn fields(self) -> &'static [Field] {
        use Field as F;
        match self {
            Page::Units => {
                &[F::Side, F::Doctrine, F::TechYear, F::Vehicle, F::Squad, F::Platoon, F::Ammo, F::Fuel, F::Kit]
            }
            Page::Obstacles => &[
                F::Side,
                F::ObKind,
                F::ObMine,
                F::ObDensity,
                F::ObWidth,
                F::ObReported,
                F::DemSel,
                F::DemTime,
                F::DemWord,
                F::DemEnemy,
            ],
            Page::Text => &[F::TxName, F::Side, F::TxSideName, F::TxObjective, F::TxObjName, F::TxBriefing],
            Page::Comms => &[
                F::Side,
                F::JamSel,
                F::JamClass,
                F::JamStart,
                F::RadSel,
                F::RadClass,
                F::RadFacing,
                F::Fratricide,
                F::PosLag,
            ],
            Page::Logi => {
                &[F::EvSel, F::EvAdd, F::EvDel, F::EvTime, F::EvSide, F::EvKind, F::EvTarget, F::EvAmount, F::EvSmoke]
            }
            Page::Cargo => &[F::CgFill, F::CgFuel, F::CgSmoke, F::CgRound, F::CgRounds],
            Page::Ai => &[
                F::Side,
                F::AiTask,
                F::AiAdd,
                F::AiDel,
                F::AiMission,
                F::AiPlatoons,
                F::AiStart,
                F::AiRelease,
                F::AiLatest,
                F::AiObjective,
                F::AiRadius,
                F::AiFacing,
                F::AiAxis,
                F::AiAlt,
            ],
            Page::Fires => &[
                F::Side,
                F::Battery,
                F::BatteryType,
                F::BatteryHe,
                F::BatterySmoke,
                F::BatteryResupply,
                F::AirSel,
                F::AirAdd,
                F::AirDel,
                F::AirType,
                F::AirCount,
                F::AirSorties,
                F::AirFrom,
                F::AirResponse,
                F::AirBase,
            ],
            Page::Victory => &[F::VicOn, F::VicTime, F::VicObjective, F::VicAttacker, F::VicLoss],
            Page::Weather => &[
                F::Year,
                F::Month,
                F::Day,
                F::Start,
                F::Preset,
                F::WindFrom,
                F::WindSpeed,
                F::Latitude,
                F::Moon,
                F::WxSel,
                F::WxAdd,
                F::WxDel,
                F::WxTime,
                F::WxPreset,
                F::WxWindFrom,
                F::WxWindSpeed,
            ],
        }
    }
}

/// One editable value of the scenario.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Side,
    Doctrine,
    TechYear,
    Vehicle,
    Squad,
    Platoon,
    /// The selected vehicle's starting ammunition (`UnitDef::ammo_fraction`).
    Ammo,
    /// The selected vehicle's starting fuel (`UnitDef::fuel_fraction`).
    Fuel,
    /// The selected vehicle's mine plough or roller (`UnitDef::kit`).
    Kit,
    /// Obstacle kind placed by X (sets the selected obstacle too).
    ObKind,
    /// Mine type of a minefield.
    ObMine,
    /// Mines per metre of front.
    ObDensity,
    /// Band width (a minefield's depth).
    ObWidth,
    /// The selected obstacle is known to the other side from the start (`ObstacleDef.reported`).
    ObReported,
    Year,
    Month,
    Day,
    Start,
    Preset,
    WindFrom,
    WindSpeed,
    Latitude,
    Moon,
    /// Scheduled weather changes (TODO J11): select, add, remove, time, preset, wind.
    WxSel,
    WxAdd,
    WxDel,
    WxTime,
    WxPreset,
    WxWindFrom,
    WxWindSpeed,
    Battery,
    BatteryType,
    BatteryHe,
    BatterySmoke,
    VicOn,
    VicTime,
    VicObjective,
    VicAttacker,
    VicLoss,
    /// Battery restock loads in the trains (`BatteryAssign::resupplies`).
    BatteryResupply,
    /// Air assets of the side (`SideDef::air_support`): select, add, remove, then the rows.
    AirSel,
    AirAdd,
    AirDel,
    AirType,
    AirCount,
    AirSorties,
    AirFrom,
    AirResponse,
    AirBase,
    DemSel,
    DemTime,
    DemWord,
    DemEnemy,
    TxName,
    TxSideName,
    TxObjective,
    TxObjName,
    TxBriefing,
    JamSel,
    JamClass,
    JamStart,
    RadSel,
    RadClass,
    RadFacing,
    Fratricide,
    PosLag,
    EvSel,
    EvAdd,
    EvDel,
    EvTime,
    EvSide,
    EvKind,
    EvTarget,
    EvAmount,
    EvSmoke,
    CgFill,
    CgFuel,
    CgSmoke,
    CgRound,
    CgRounds,
    AiTask,
    AiAdd,
    AiDel,
    AiMission,
    AiPlatoons,
    AiStart,
    AiRelease,
    AiLatest,
    AiObjective,
    AiRadius,
    AiFacing,
    AiAxis,
    AiAlt,
}

/// What a panel button or an editor hotkey does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdAction {
    Page(Page),
    /// Step a value: +1 forward / up, -1 back / down.
    Step(Field, i8),
    /// Move the keyboard focus over the page's rows.
    Focus(i8),
}

/// Panel frame and row geometry (px).
const PANEL_X: f32 = 10.0;
const PANEL_Y: f32 = 40.0;
const PANEL_W: f32 = 340.0;
const ROW_H: f32 = 20.0;
const ROW_STEP: f32 = 22.0;
const LINE_H: f32 = 18.0;
/// Offsets from the panel top: page tabs, first value row.
const TABS_Y: f32 = 26.0;
/// Page tabs per row (two rows).
const TABS_PER_ROW: usize = 5;
const ROWS_Y: f32 = 82.0;
const STEP_W: f32 = 22.0;

/// Wind speed limit of the editor (m/s): a strong gale.
const WIND_MAX_MPS: f64 = 25.0;
/// Scenario year range the editor offers (the vehicle data spans the Cold War to today).
const YEARS: (i32, i32) = (1950, 2040);

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Step through a list: the index after (or before) `cur`, wrapping; 0 if `cur` is not in it.
fn cycle<T: PartialEq>(list: &[T], cur: &T, dir: i8) -> usize {
    let n = list.len().max(1) as i64;
    list.iter().position(|v| v == cur).map_or(0, |k| (k as i64 + i64::from(dir)).rem_euclid(n) as usize)
}

/// Compass point of a bearing (deg), for the wind row.
/// A starting ammunition or fuel fraction `dir` 10 % marks on (a value between marks, such as a
/// hand-written 25 %, goes to the next mark that way): None is full, so a step up from 90 % gives
/// None again and a step down from full gives 90 %; 0 % is the floor.
fn step_fraction(v: Option<f64>, dir: i8) -> Option<f64> {
    let x = v.unwrap_or(1.0) * 10.0;
    let base = if dir > 0 { (x + 1e-6).floor() } else { (x - 1e-6).ceil() };
    let tenths = base as i32 + i32::from(dir);
    (tenths < 10).then(|| f64::from(tenths.max(0)) / 10.0)
}

fn compass(deg: f64) -> &'static str {
    const P: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    P[((deg.rem_euclid(360.0) + 22.5) / 45.0) as usize % 8]
}

pub struct ScenarioEditor {
    pub def: ScenarioDef,
    side: usize,
    /// Vehicle id placed by P.
    vehicle: String,
    /// Squad type placed by I.
    squad: String,
    /// Platoon callsign placed into, per side.
    platoon: Vec<Option<String>>,
    /// Platoon callsign squads on the ground are placed into, per side.
    squad_platoon: Vec<Option<String>>,
    sel: Option<Sel>,
    dragging: bool,
    page: Page,
    /// Keyboard focus: index into the page's rows.
    focus: usize,
    pub unsaved: bool,
    pub status: String,
    /// Serving radius of a supply point (`logistics.ron`), for drawing.
    point_radius_m: f64,
    /// Obstacle placed by X: kind id, mine type, mines per metre (M8d).
    ob_kind: String,
    ob_mine: String,
    ob_density: f64,
    /// First end of an obstacle being placed (X pressed once).
    ob_start: Option<[f64; 2]>,
    /// The text field being typed in (J13).
    text: Option<text::TextEdit>,
    /// Objective the TEXT page names.
    text_obj: usize,
    /// Seconds, for the caret.
    blink: f32,
    /// Re-arm event the LOGI page edits.
    ev_sel: usize,
    /// Selected weather change (TODO J11).
    wx_sel: usize,
    /// Round type the CARGO page sets.
    cg_round: String,
    /// AI task the AI page edits, of the current side.
    ai_sel: usize,
    /// Selected air asset of the side (FIRES page).
    air_sel: usize,
    /// Where the map cursor last was (placing defaults for the AI page).
    cursor: [f64; 2],
}

impl ScenarioEditor {
    pub fn new(mut def: ScenarioDef, ds: &DataSet) -> Self {
        while def.sides.len() < 2 {
            let (name, doctrine) =
                if def.sides.is_empty() { ("BLUE", "western-combined") } else { ("RED", "generic-opfor") };
            def.sides.push(SideDef {
                name: name.into(),
                doctrine: doctrine.into(),
                tech_year: None,
                units: Vec::new(),
                ai: None,
                fire_support: vec![],
                supply_points: vec![],
                collection_point: None,
                platoon_crew: Vec::new(),
                crew: None,
                obstacles: vec![],
                demolitions: vec![],
                jammers: vec![],
                radars: Vec::new(),
                air_support: vec![],
            });
        }
        let vehicle =
            def.sides[0].units.first().map(|u| u.vehicle.clone()).unwrap_or_else(|| {
                ds.vehicles_in_service(def.date.0).next().map_or_else(String::new, |v| v.id.clone())
            });
        let last = |s: &SideDef, squads: bool| {
            s.units
                .iter()
                .rev()
                .find(|u| u.squad.is_some() == squads && u.platoon.is_some())
                .and_then(|u| u.platoon.clone())
        };
        let platoon = def.sides.iter().map(|s| last(s, false)).collect();
        let squad_platoon = def.sides.iter().map(|s| last(s, true)).collect();
        // The first squad type the scenario uses, else a rifle squad in service.
        let squad = def.sides[0].units.iter().find_map(|u| u.squad.clone()).unwrap_or_else(|| {
            // Rifle squads are the large ones; anti-tank teams have three men.
            let in_service = ds.squads.iter().filter(|q| q.in_service.contains(def.date.0));
            in_service.max_by_key(|q| q.men).or(ds.squads.first()).map_or_else(String::new, |q| q.id.clone())
        });
        Self {
            def,
            side: 0,
            vehicle,
            squad,
            platoon,
            squad_platoon,
            sel: None,
            dragging: false,
            page: Page::Units,
            focus: 0,
            unsaved: false,
            status: String::new(),
            point_radius_m: ds.logistics.point_radius_m.get(),
            ob_kind: ds.obstacles.kinds.first().map_or_else(String::new, |k| k.id.clone()),
            ob_mine: ds.obstacles.mines.first().map_or_else(String::new, |m| m.id.clone()),
            ob_density: 0.5,
            ob_start: None,
            text: None,
            text_obj: 0,
            blink: 0.0,
            ev_sel: 0,
            wx_sel: 0,
            cg_round: String::new(),
            ai_sel: 0,
            air_sel: 0,
            cursor: [0.0, 0.0],
        }
    }

    fn year(&self) -> i32 {
        self.def.sides[self.side].tech_year.unwrap_or(self.def.date.0)
    }

    /// Map extent (m), for base points beyond its edges.
    fn map_size(&self) -> [f64; 2] {
        let s = self.def.map.size_m.max(1000.0);
        [s, s]
    }

    fn pick(&self, cam: &Camera, s: P2) -> Option<Sel> {
        let d = |p: [f64; 2]| {
            let q = cam.to_screen(p);
            ((q[0] - s[0]).powi(2) + (q[1] - s[1]).powi(2)).sqrt()
        };
        let mut best: Option<(f32, Sel)> = None;
        for (si, side) in self.def.sides.iter().enumerate() {
            // A mounted squad has no position of its own: it is picked with its carrier.
            for (ui, u) in side.units.iter().enumerate().filter(|(_, u)| u.mounted_in.is_none()) {
                let dist = d(u.position);
                if dist < PICK_PX && best.is_none_or(|(b, _)| dist < b) {
                    best = Some((dist, Sel::Unit(si, ui)));
                }
            }
        }
        for (si, side) in self.def.sides.iter().enumerate() {
            for (k, b) in side.fire_support.iter().enumerate() {
                let dist = d(b.position);
                if dist < PICK_PX && best.is_none_or(|(b, _)| dist < b) {
                    best = Some((dist, Sel::Battery(si, k)));
                }
            }
            for (k, sp) in side.supply_points.iter().enumerate() {
                // The symbol's pin stands above its point.
                let dist = d(sp.position).min(d([sp.position[0], sp.position[1] + 16.0 * cam.mpp]));
                if dist < PICK_PX && best.is_none_or(|(b, _)| dist < b) {
                    best = Some((dist, Sel::Supply(si, k)));
                }
            }
            if let Some(cp) = side.collection_point {
                let dist = d(cp).min(d([cp[0], cp[1] + 16.0 * cam.mpp]));
                if dist < PICK_PX && best.is_none_or(|(b, _)| dist < b) {
                    best = Some((dist, Sel::Umcp(si)));
                }
            }
            for (k, j) in side.jammers.iter().enumerate() {
                let dist = d(j.at);
                if dist < PICK_PX && best.is_none_or(|(b, _)| dist < b) {
                    best = Some((dist, Sel::Jammer(si, k)));
                }
            }
            for (k, r) in side.radars.iter().enumerate() {
                let dist = d(r.position);
                if dist < PICK_PX && best.is_none_or(|(b, _)| dist < b) {
                    best = Some((dist, Sel::Radar(si, k)));
                }
            }
            for (k, dm) in side.demolitions.iter().enumerate() {
                let dist = d(dm.at);
                if dist < PICK_PX && best.is_none_or(|(b, _)| dist < b) {
                    best = Some((dist, Sel::Demolition(si, k)));
                }
            }
            for (k, o) in side.obstacles.iter().enumerate() {
                let m = cam.to_world(s);
                let dm =
                    o.points.windows(2).map(|w| sim::obstacles::seg_dist(m, w[0], w[1])).fold(f64::INFINITY, f64::min);
                let dist = (dm / cam.mpp) as f32;
                if dist < PICK_PX && best.is_none_or(|(b, _)| dist < b) {
                    best = Some((dist, Sel::Obstacle(si, k)));
                }
            }
        }
        if best.is_none() {
            for (k, o) in self.def.objectives.iter().enumerate() {
                if d(o.centre) < PICK_PX {
                    best = Some((0.0, Sel::Objective(k)));
                }
            }
        }
        best.map(|(_, s)| s)
    }

    /// Next free platoon number across both sides (platoon callsigns are numeric).
    fn new_platoon(&self) -> String {
        let max = self
            .def
            .sides
            .iter()
            .flat_map(|s| &s.units)
            .filter_map(|u| u.platoon.as_deref().and_then(|p| p.parse::<u32>().ok()))
            .max()
            .unwrap_or(0);
        (max + 1).to_string()
    }

    /// Members of platoon `p` of `side`, and whether they are squads (a platoon is all vehicles
    /// or all squads).
    fn platoon_members(&self, side: usize, p: &str) -> (usize, bool) {
        let m: Vec<&UnitDef> = self.def.sides[side].units.iter().filter(|u| u.platoon.as_deref() == Some(p)).collect();
        (m.len(), m.iter().any(|u| u.squad.is_some()))
    }

    fn place(&mut self, at: [f64; 2]) {
        let side = self.side;
        let platoon = match self.platoon[side].clone() {
            Some(p) if matches!(self.platoon_members(side, &p), (n, false) if n < PLATOON_SIZE) => p,
            _ => self.new_platoon(),
        };
        let members = |p: &str| self.platoon_members(side, p).0;
        let n = members(&platoon) + 1;
        let mut callsign = format!("{platoon}-{n}");
        while self.def.sides.iter().flat_map(|s| &s.units).any(|u| u.callsign == callsign) {
            callsign.push('A');
        }
        let heading = self.def.sides[side].units.last().map_or(if side == 0 { 0.0 } else { 180.0 }, |u| u.heading_deg);
        self.def.sides[side].units.push(UnitDef {
            callsign: callsign.clone(),
            vehicle: self.vehicle.clone(),
            position: at,
            heading_deg: heading,
            platoon: Some(platoon.clone()),
            squad: None,
            mounted_in: None,
            cargo: None,
            ammo_fraction: None,
            fuel_fraction: None,
            kit: None,
        });
        self.platoon[side] = Some(platoon);
        self.sel = Some(Sel::Unit(side, self.def.sides[side].units.len() - 1));
        self.status = format!("PLACED {callsign}");
        self.unsaved = true;
    }

    /// Seats of a carrier and the men already in it: (seats, aboard).
    fn seats(&self, side: usize, carrier: &UnitDef, ds: &DataSet) -> Option<(u32, u32)> {
        let cap = ds.vehicle(&carrier.vehicle)?.troops.as_ref()?.capacity_men as u32;
        let aboard = self.def.sides[side]
            .units
            .iter()
            .filter(|u| u.mounted_in.as_deref() == Some(carrier.callsign.as_str()))
            .filter_map(|u| ds.squad(u.squad.as_deref()?))
            .map(|q| q.men as u32)
            .sum();
        Some((cap, aboard))
    }

    /// Place a squad of the chosen type (TODO G9): on one of the side's carriers under the
    /// cursor it rides in it (and joins the carrier platoon's dismount platoon); elsewhere it
    /// stands on the ground in the side's squad platoon.
    fn place_squad(&mut self, at: [f64; 2], over: Option<Sel>, ds: &DataSet) {
        let side = self.side;
        let Some(def) = ds.squad(&self.squad) else {
            self.status = "NO SQUAD TYPES IN DATA".into();
            return;
        };
        let taken = |c: &str| self.def.sides.iter().flat_map(|s| &s.units).any(|u| u.callsign == c);
        let carrier = match over {
            Some(Sel::Unit(s, u)) if s == side && self.def.sides[s].units[u].squad.is_none() => {
                Some(self.def.sides[s].units[u].clone())
            }
            _ => None,
        };
        let unit = if let Some(c) = carrier {
            let Some((cap, aboard)) = self.seats(side, &c, ds) else {
                self.status = format!("{} CARRIES NO TROOPS", c.callsign);
                return;
            };
            if aboard + def.men as u32 > cap {
                self.status = format!("NO ROOM IN {} ({aboard} OF {cap} SEATS TAKEN)", c.callsign);
                return;
            }
            let callsign = (b'A'..=b'Z')
                .map(|l| format!("{}{}", c.callsign, l as char))
                .find(|cs| !taken(cs))
                .expect("a free callsign");
            UnitDef {
                callsign,
                vehicle: String::new(),
                position: [0.0, 0.0],
                heading_deg: 0.0,
                platoon: None,
                squad: Some(def.id.clone()),
                mounted_in: Some(c.callsign.clone()),
                cargo: None,
                ammo_fraction: None,
                fuel_fraction: None,
                kit: None,
            }
        } else {
            let platoon = match self.squad_platoon[side].clone() {
                Some(p) if matches!(self.platoon_members(side, &p), (n, true) if n < SQUAD_PLATOON_SIZE) => p,
                _ => self.new_platoon(),
            };
            let mut callsign = format!("{platoon}-{}", self.platoon_members(side, &platoon).0 + 1);
            while taken(&callsign) {
                callsign.push('A');
            }
            self.squad_platoon[side] = Some(platoon.clone());
            UnitDef {
                callsign,
                vehicle: String::new(),
                position: at,
                heading_deg: if side == 0 { 0.0 } else { 180.0 },
                platoon: Some(platoon),
                squad: Some(def.id.clone()),
                mounted_in: None,
                cargo: None,
                ammo_fraction: None,
                fuel_fraction: None,
                kit: None,
            }
        };
        self.status = match &unit.mounted_in {
            Some(c) => format!("PLACED {} IN {c}", unit.callsign),
            None => format!("PLACED {}", unit.callsign),
        };
        let mounted = unit.mounted_in.is_some();
        self.def.sides[side].units.push(unit);
        if !mounted {
            self.sel = Some(Sel::Unit(side, self.def.sides[side].units.len() - 1));
        }
        self.unsaved = true;
    }

    /// Editor hotkeys, as the same actions the panel buttons issue.
    fn hotkeys(&self, inp: &Input) -> Vec<EdAction> {
        let mut a = Vec::new();
        for (k, p) in Page::ALL.iter().enumerate() {
            if inp.hit(Key::Num((k as u8 + 1) % 10)) {
                a.push(EdAction::Page(*p));
            }
        }
        if inp.hit(Key::PageUp) {
            a.push(EdAction::Focus(-1));
        }
        if inp.hit(Key::PageDown) {
            a.push(EdAction::Focus(1));
        }
        if let Some(&f) = self.page.fields().get(self.focus) {
            if inp.hit(Key::Minus) {
                a.push(EdAction::Step(f, -1));
            }
            if inp.hit(Key::Equal) {
                a.push(EdAction::Step(f, 1));
            }
        }
        let keys = [
            (Key::Tab, Field::Side, 1),
            (Key::Char('v'), Field::Vehicle, 1),
            (Key::Char('n'), Field::Platoon, 1),
            (Key::Char('y'), Field::Year, -1),
            (Key::Char('u'), Field::Year, 1),
            (Key::Char('t'), Field::Start, 1),
        ];
        for (k, f, d) in keys {
            // N is the AI page's alternate position (see `ai_hotkeys`).
            if inp.hit(k) && !(f == Field::Platoon && self.page == Page::Ai) {
                a.push(EdAction::Step(f, d));
            }
        }
        a
    }

    /// A new supply point for the current side, stocked for one refill of a four-tank platoon of
    /// each vehicle type the side fields (a starting point to edit: [ ] halve / double it).
    fn place_supply(&mut self, at: [f64; 2], ds: &DataSet) {
        let side = self.side;
        let (fuel, rounds, smoke) = self.stock_for(side, ds);
        let n = self.def.sides.iter().map(|s| s.supply_points.len()).sum::<usize>() + 1;
        let callsign = format!("SP {n}");
        self.def.sides[side].supply_points.push(SupplyPointDef {
            callsign: callsign.clone(),
            position: at,
            unlimited: false,
            fuel_l: fuel.round(),
            rounds,
            smoke_salvos: smoke,
        });
        self.sel = Some(Sel::Supply(side, self.def.sides[side].supply_points.len() - 1));
        self.status = format!("SUPPLY POINT {callsign}");
        self.unsaved = true;
    }

    /// Stock for one refill of a four-tank platoon of each vehicle type the side fields:
    /// fuel (L), rounds by ammo id and smoke salvos.
    fn stock_for(&self, side: usize, ds: &DataSet) -> (f64, Vec<(String, u32)>, u32) {
        let year = self.def.sides[side].tech_year.unwrap_or(self.def.date.0);
        let mut rounds: Vec<(String, u32)> = Vec::new();
        let (mut fuel, mut smoke) = (0.0f64, 0u32);
        let mut types: Vec<&str> = self.def.sides[side].units.iter().map(|u| u.vehicle.as_str()).collect();
        types.sort_unstable();
        types.dedup();
        for v in types.iter().filter_map(|id| ds.vehicle(id)) {
            fuel = fuel.max(v.mobility.fuel_capacity_l.get() * PLATOON_SIZE as f64);
            smoke = smoke.max(v.smoke_launcher.as_ref().map_or(0, |l| l.salvos) * PLATOON_SIZE as u32);
            for l in &v.armament.load {
                if !l.stowed_in(year) || !ds.ammo(&l.ammo).is_some_and(|a| a.in_service.contains(year)) {
                    continue;
                }
                let n = l.count * PLATOON_SIZE as u32;
                match rounds.iter_mut().find(|(id, _)| *id == l.ammo) {
                    Some(r) => r.1 = r.1.max(n),
                    None => rounds.push((l.ammo.clone(), n)),
                }
            }
        }
        (fuel, rounds, smoke)
    }

    pub fn update(
        &mut self,
        inp: &Input,
        cam: &Camera,
        ds: &DataSet,
        over_ui: bool,
        click: Option<EdAction>,
    ) -> Effects {
        let mut fx = Effects::default();
        let m = cam.to_world(inp.mouse);

        if !over_ui {
            self.cursor = m;
        }
        if inp.left_pressed && !over_ui {
            self.sel = self.pick(cam, inp.mouse);
            self.dragging = self.sel.is_some();
            if let Some(Sel::Objective(k)) = self.sel {
                self.text_obj = k;
            }
            // A jammer, direction finder or radar picked on the map opens its rows.
            if let Some(Sel::Jammer(s, _) | Sel::Radar(s, _)) = self.sel
                && self.page != Page::Comms
            {
                self.side = s;
                self.page = Page::Comms;
                self.focus = 0;
            }
        }
        if inp.left_released {
            self.dragging = false;
        }
        if self.dragging && inp.left_down && (inp.mouse_delta[0] != 0.0 || inp.mouse_delta[1] != 0.0) {
            match self.sel {
                Some(Sel::Unit(s, u)) => self.def.sides[s].units[u].position = m,
                Some(Sel::Objective(k)) => self.def.objectives[k].centre = m,
                Some(Sel::Battery(s, k)) => self.def.sides[s].fire_support[k].position = m,
                Some(Sel::Supply(s, k)) => self.def.sides[s].supply_points[k].position = m,
                Some(Sel::Umcp(s)) => self.def.sides[s].collection_point = Some(m),
                Some(Sel::Jammer(s, k)) => self.def.sides[s].jammers[k].at = m,
                Some(Sel::Radar(s, k)) => self.def.sides[s].radars[k].position = m,
                Some(Sel::Demolition(s, k)) => self.def.sides[s].demolitions[k].at = m,
                Some(Sel::Obstacle(s, k)) => {
                    let d = [inp.mouse_delta[0] as f64 * cam.mpp, -(inp.mouse_delta[1] as f64) * cam.mpp];
                    for p in &mut self.def.sides[s].obstacles[k].points {
                        p[0] += d[0];
                        p[1] += d[1];
                    }
                }
                None => {}
            }
            self.unsaved = true;
        }
        if inp.hit(Key::Char('s')) && !inp.ctrl && !over_ui {
            self.place_supply(m, ds);
        }
        // The side's maintenance collection point (TODO C6): placed, or moved, at the cursor.
        if inp.hit(Key::Char('m')) && !inp.ctrl && !over_ui && self.page == Page::Units {
            self.def.sides[self.side].collection_point = Some(m);
            self.sel = Some(Sel::Umcp(self.side));
            self.status = "UMCP: RECOVERY TOWS HERE".into();
            self.unsaved = true;
        }

        if inp.hit(Key::Char('p')) && !over_ui {
            self.place(m);
        }
        if inp.hit(Key::Char('i')) && !over_ui {
            let over = self.pick(cam, inp.mouse);
            self.place_squad(m, over, ds);
        }
        if inp.hit(Key::Char('b')) && !over_ui && self.page != Page::Ai {
            self.place_battery(m, ds);
        }
        if inp.hit(Key::Char('j')) && !over_ui {
            self.place_jammer(m, ds, false);
        }
        if inp.hit(Key::Char('f')) && !over_ui {
            self.place_jammer(m, ds, true);
        }
        if inp.hit(Key::Char('k')) && !over_ui {
            self.place_radar(m, ds);
        }
        if inp.hit(Key::Char('d')) && !over_ui {
            self.place_demolition(m);
        }
        if self.page == Page::Ai && !over_ui {
            self.ai_hotkeys(inp, m);
        }
        if inp.hit(Key::Char('x')) && !over_ui {
            self.place_obstacle_point(m);
        }
        if inp.hit(Key::Char('o')) && !over_ui {
            let taken = |n: &str| self.def.objectives.iter().any(|o| o.name == n);
            let name = (1..).map(|n| format!("OBJ {n}")).find(|n| !taken(n)).expect("a free name");
            self.def.objectives.push(ObjectiveDef { name: name.clone(), centre: m, radius_m: 300.0 });
            self.sel = Some(Sel::Objective(self.def.objectives.len() - 1));
            self.status = format!("OBJECTIVE {name}");
            self.unsaved = true;
        }
        if inp.hit(Key::Delete) || inp.hit(Key::Backspace) {
            self.delete_selected();
        }
        if let Some(Sel::Objective(k)) = self.sel {
            let o = &mut self.def.objectives[k];
            if inp.hit(Key::LeftBracket) {
                o.radius_m = (o.radius_m - 50.0).max(100.0);
                self.unsaved = true;
            }
            if inp.hit(Key::RightBracket) {
                o.radius_m = (o.radius_m + 50.0).min(1500.0);
                self.unsaved = true;
            }
        }
        if let Some(Sel::Supply(s, k)) = self.sel {
            let sp = &mut self.def.sides[s].supply_points[k];
            let scale = match (inp.hit(Key::LeftBracket), inp.hit(Key::RightBracket)) {
                (true, _) => Some(0.5),
                (_, true) => Some(2.0),
                _ => None,
            };
            if let Some(f) = scale {
                sp.fuel_l = (sp.fuel_l * f).round();
                sp.smoke_salvos = (sp.smoke_salvos as f64 * f) as u32;
                for r in &mut sp.rounds {
                    r.1 = (r.1 as f64 * f) as u32;
                }
                self.unsaved = true;
            }
            if inp.hit(Key::Char('r')) && !inp.ctrl {
                sp.unlimited = !sp.unlimited;
                self.unsaved = true;
            }
        }
        if inp.hit(Key::Char('r'))
            && !inp.ctrl
            && let Some(Sel::Unit(s, u)) = self.sel
        {
            let h = &mut self.def.sides[s].units[u].heading_deg;
            *h = (*h + 45.0).rem_euclid(360.0);
            self.unsaved = true;
        }
        let mut actions = self.hotkeys(inp);
        actions.extend(click);
        for a in actions {
            self.act(a, ds);
        }
        if inp.ctrl && inp.hit(Key::Char('s')) {
            self.prepare_save();
            fx.save = true;
        }
        if inp.hit(Key::F(9)) {
            fx.play = true;
        }
        fx
    }

    fn delete_selected(&mut self) {
        match self.sel.take() {
            Some(Sel::Unit(s, u)) => {
                let gone = self.def.sides[s].units.remove(u);
                // Its squads go with a carrier.
                let units = &mut self.def.sides[s].units;
                let before = units.len();
                units.retain(|q| q.mounted_in.as_deref() != Some(gone.callsign.as_str()));
                self.status = match before - units.len() {
                    0 => format!("REMOVED {}", gone.callsign),
                    n => format!("REMOVED {} AND {n} SQUAD{}", gone.callsign, if n > 1 { "S" } else { "" }),
                };
            }
            Some(Sel::Objective(k)) => {
                let gone = self.def.objectives.remove(k);
                self.status = format!("REMOVED {}", gone.name);
            }
            Some(Sel::Battery(s, k)) => {
                let gone = self.def.sides[s].fire_support.remove(k);
                self.status = format!("REMOVED {}", gone.callsign);
            }
            Some(Sel::Supply(s, k)) => {
                let gone = self.def.sides[s].supply_points.remove(k);
                self.status = format!("REMOVED {}", gone.callsign);
            }
            Some(Sel::Umcp(s)) => {
                self.def.sides[s].collection_point = None;
                self.status = "REMOVED UMCP".into();
            }
            Some(Sel::Obstacle(s, k)) => {
                let gone = self.def.sides[s].obstacles.remove(k);
                self.status = format!("REMOVED {}", gone.kind.to_uppercase());
            }
            Some(Sel::Jammer(s, k)) => {
                let gone = self.def.sides[s].jammers.remove(k);
                self.status = format!("REMOVED {}", gone.callsign);
            }
            Some(Sel::Radar(s, k)) => {
                let gone = self.def.sides[s].radars.remove(k);
                self.status = format!("REMOVED {}", gone.callsign);
            }
            Some(Sel::Demolition(s, k)) => {
                self.def.sides[s].demolitions.remove(k);
                self.status = "REMOVED DEMOLITION".into();
            }
            None => return,
        }
        self.unsaved = true;
    }

    /// Run one panel action (button or hotkey).
    pub fn act(&mut self, a: EdAction, ds: &DataSet) {
        match a {
            EdAction::Page(p) => {
                self.page = p;
                self.focus = 0;
                self.ob_start = None;
                self.text = None;
            }
            EdAction::Focus(d) => {
                let n = self.page.fields().len().max(1) as i64;
                self.focus = (self.focus as i64 + i64::from(d)).rem_euclid(n) as usize;
            }
            EdAction::Step(f, d) => {
                if let Some(k) = self.page.fields().iter().position(|x| *x == f) {
                    self.focus = k;
                }
                self.step(f, d, ds);
            }
        }
    }

    /// Change one value by one step in direction `dir` (+1 / -1).
    fn step(&mut self, f: Field, dir: i8, ds: &DataSet) {
        let d = f64::from(dir);
        let s = self.side;
        match f {
            Field::Side => {
                let n = self.def.sides.len() as i64;
                self.side = (s as i64 + i64::from(dir)).rem_euclid(n) as usize;
                self.sel = None;
                self.ai_sel = 0;
                self.air_sel = 0;
                self.status = format!("SIDE {}", self.def.sides[self.side].name);
                return;
            }
            Field::Vehicle => {
                let list: Vec<&str> = ds.vehicles_in_service(self.year()).map(|v| v.id.as_str()).collect();
                if list.is_empty() {
                    return;
                }
                self.vehicle = list[cycle(&list, &self.vehicle.as_str(), dir)].to_owned();
                let Some(Sel::Unit(s, u)) = self.sel else { return };
                let unit = &mut self.def.sides[s].units[u];
                if unit.squad.is_some() {
                    return;
                }
                unit.vehicle = self.vehicle.clone();
            }
            Field::Squad => {
                let year = self.year();
                let list: Vec<&str> =
                    ds.squads.iter().filter(|q| q.in_service.contains(year)).map(|q| q.id.as_str()).collect();
                if list.is_empty() {
                    return;
                }
                self.squad = list[cycle(&list, &self.squad.as_str(), dir)].to_owned();
                let Some(Sel::Unit(s, u)) = self.sel else { return };
                let unit = &mut self.def.sides[s].units[u];
                if unit.squad.is_none() {
                    return;
                }
                unit.squad = Some(self.squad.clone());
            }
            Field::Kit => {
                let Some(Sel::Unit(s, u)) = self.sel else {
                    self.status = "SELECT A VEHICLE".into();
                    return;
                };
                let year = self.year();
                let unit = &mut self.def.sides[s].units[u];
                let mut list: Vec<Option<String>> = vec![None];
                list.extend(
                    ds.obstacles
                        .kits
                        .iter()
                        .filter(|k| k.fits.contains(&unit.vehicle) && k.in_service.contains(year))
                        .map(|k| Some(k.id.clone())),
                );
                if list.len() == 1 {
                    self.status = "NO KIT FITS THIS VEHICLE".into();
                    return;
                }
                unit.kit = list[cycle(&list, &unit.kit, dir)].clone();
            }
            Field::ObKind | Field::ObMine | Field::ObDensity | Field::ObWidth | Field::ObReported => {
                if !self.step_obstacles(f, dir, ds) {
                    return;
                }
            }
            Field::Ammo | Field::Fuel => {
                let Some(Sel::Unit(s, u)) = self.sel else {
                    self.status = "SELECT A VEHICLE".into();
                    return;
                };
                let unit = &mut self.def.sides[s].units[u];
                if unit.squad.is_some() {
                    return;
                }
                let v = if f == Field::Ammo { &mut unit.ammo_fraction } else { &mut unit.fuel_fraction };
                *v = step_fraction(*v, dir);
            }
            Field::Platoon => {
                self.platoon[s] = Some(self.new_platoon());
                self.status = format!("NEW PLATOON {}", self.platoon[s].as_deref().unwrap_or(""));
                return;
            }
            Field::Doctrine => {
                let list: Vec<&str> = ds.doctrine.iter().map(|p| p.id.as_str()).collect();
                if list.is_empty() {
                    return;
                }
                let cur = self.def.sides[s].doctrine.clone();
                self.def.sides[s].doctrine = list[cycle(&list, &cur.as_str(), dir)].to_owned();
            }
            Field::TechYear => {
                let date = self.def.date.0;
                let t = (self.year() + i32::from(dir)).clamp(YEARS.0, YEARS.1);
                self.def.sides[s].tech_year = (t != date).then_some(t);
            }
            Field::Year => {
                let y = &mut self.def.date.0;
                *y = (*y + i32::from(dir)).clamp(YEARS.0, YEARS.1);
                self.clamp_day();
            }
            Field::Month => {
                let m = i32::from(self.def.date.1) - 1 + i32::from(dir);
                self.def.date.1 = m.rem_euclid(12) as u8 + 1;
                self.clamp_day();
            }
            Field::Day => {
                let n = i32::from(days_in_month(self.def.date.0, self.def.date.1));
                let day = i32::from(self.def.date.2) - 1 + i32::from(dir);
                self.def.date.2 = day.rem_euclid(n) as u8 + 1;
            }
            Field::Start => {
                let t = i64::from(self.def.start_time_s) + i64::from(dir) * 1800;
                self.def.start_time_s = t.rem_euclid(86_400) as u32;
            }
            Field::Preset => {
                let list: Vec<&str> = ds.weather.presets.iter().map(|p| p.id.as_str()).collect();
                if list.is_empty() {
                    return;
                }
                let cur = self.def.weather.preset.clone();
                self.def.weather.preset = list[cycle(&list, &cur.as_str(), dir)].to_owned();
            }
            Field::WindFrom => {
                let w = &mut self.def.weather.wind_from_deg;
                *w = (*w + 15.0 * d).rem_euclid(360.0);
            }
            Field::WindSpeed => {
                let w = &mut self.def.weather.wind_speed_mps;
                *w = (*w + d).clamp(0.0, WIND_MAX_MPS);
            }
            Field::Latitude => {
                let l = &mut self.def.weather.latitude_deg;
                *l = (*l + 5.0 * d).clamp(-70.0, 70.0);
            }
            Field::Battery | Field::BatteryType | Field::BatteryHe | Field::BatterySmoke => {
                if !self.step_fires(f, dir, ds) {
                    return;
                }
            }
            Field::VicOn | Field::VicTime | Field::VicObjective | Field::VicAttacker | Field::VicLoss => {
                if !self.step_victory(f, dir) {
                    return;
                }
            }
            Field::Moon => {
                let m = &mut self.def.weather.moon_phase;
                *m = (*m + 0.25 * d).clamp(0.0, 1.0);
            }
            Field::BatteryResupply => {
                if !self.step_resupplies(dir, ds) {
                    return;
                }
            }
            Field::AirSel
            | Field::AirAdd
            | Field::AirDel
            | Field::AirType
            | Field::AirCount
            | Field::AirSorties
            | Field::AirFrom
            | Field::AirResponse
            | Field::AirBase => {
                if !self.step_air(f, dir, ds, self.map_size()) {
                    return;
                }
            }
            Field::DemSel | Field::DemTime | Field::DemWord | Field::DemEnemy => {
                if !self.step_demo(f, dir, ds) {
                    return;
                }
            }
            Field::TxName | Field::TxSideName | Field::TxObjective | Field::TxObjName | Field::TxBriefing => {
                if !self.step_text(f, dir) {
                    return;
                }
            }
            Field::JamSel
            | Field::JamClass
            | Field::JamStart
            | Field::RadSel
            | Field::RadClass
            | Field::RadFacing
            | Field::Fratricide
            | Field::PosLag => {
                if !self.step_comms(f, dir, ds) {
                    return;
                }
            }
            Field::EvSel
            | Field::EvAdd
            | Field::EvDel
            | Field::EvTime
            | Field::EvSide
            | Field::EvKind
            | Field::EvTarget
            | Field::EvAmount
            | Field::EvSmoke => {
                if !self.step_events(f, dir) {
                    return;
                }
            }
            Field::WxSel
            | Field::WxAdd
            | Field::WxDel
            | Field::WxTime
            | Field::WxPreset
            | Field::WxWindFrom
            | Field::WxWindSpeed => {
                if !self.step_wx(f, dir, ds) {
                    return;
                }
            }
            Field::CgFill | Field::CgFuel | Field::CgSmoke | Field::CgRound | Field::CgRounds => {
                if !self.step_cargo(f, dir, ds) {
                    return;
                }
            }
            Field::AiTask
            | Field::AiAdd
            | Field::AiDel
            | Field::AiMission
            | Field::AiPlatoons
            | Field::AiStart
            | Field::AiRelease
            | Field::AiLatest
            | Field::AiObjective
            | Field::AiRadius
            | Field::AiFacing
            | Field::AiAxis
            | Field::AiAlt => {
                if !self.step_ai(f, dir) {
                    return;
                }
            }
        }
        self.unsaved = true;
    }

    fn clamp_day(&mut self) {
        let (y, m, _) = self.def.date;
        self.def.date.2 = self.def.date.2.clamp(1, days_in_month(y, m));
    }

    fn field_label(f: Field) -> &'static str {
        match f {
            Field::Side => "SIDE",
            Field::Doctrine => "DOCTRINE",
            Field::TechYear => "TECH YEAR",
            Field::Vehicle => "VEHICLE",
            Field::Squad => "SQUAD",
            Field::Platoon => "PLATOON",
            Field::Ammo => "AMMO",
            Field::Fuel => "FUEL",
            Field::Kit => "KIT",
            Field::ObKind => "KIND",
            Field::ObMine => "MINES",
            Field::ObDensity => "DENSITY",
            Field::ObWidth => "WIDTH",
            Field::ObReported => "REPORTED",
            Field::Year => "YEAR",
            Field::Month => "MONTH",
            Field::Day => "DAY",
            Field::Start => "START TIME",
            Field::Preset => "WEATHER",
            Field::WindFrom => "WIND FROM",
            Field::WindSpeed => "WIND SPEED",
            Field::Latitude => "LATITUDE",
            Field::Moon => "MOON",
            Field::Battery => "BATTERY",
            Field::BatteryType => "TYPE",
            Field::BatteryHe => "HE ROUNDS",
            Field::BatterySmoke => "SMOKE ROUNDS",
            Field::VicOn => "VICTORY",
            Field::VicTime => "TIME LIMIT",
            Field::VicObjective => "OBJECTIVE",
            Field::VicAttacker => "ATTACKER",
            Field::VicLoss => "LOSS LIMIT",
            Field::BatteryResupply => "RESTOCK LOADS",
            Field::AirSel => "AIR ASSET",
            Field::AirAdd => "ADD AIR ASSET",
            Field::AirDel => "REMOVE AIR ASSET",
            Field::AirType => "AIRCRAFT",
            Field::AirCount => "NUMBER",
            Field::AirSorties => "SORTIES",
            Field::AirFrom => "AVAILABLE FROM",
            Field::AirResponse => "RESPONSE",
            Field::AirBase => "BASE",
            Field::DemSel => "DEMOLITION",
            Field::DemTime => "BLOW AT",
            Field::DemWord => "BLOW ON WORD",
            Field::DemEnemy => "ENEMY WITHIN",
            Field::TxName => "SCENARIO NAME",
            Field::TxSideName => "SIDE NAME",
            Field::TxObjective => "OBJECTIVE",
            Field::TxObjName => "OBJECTIVE NAME",
            Field::TxBriefing => "BRIEFING",
            Field::JamSel => "JAMMER",
            Field::JamClass => "CLASS",
            Field::JamStart => "SWITCHED ON",
            Field::RadSel => "RADAR",
            Field::RadClass => "RADAR CLASS",
            Field::RadFacing => "SECTOR CENTRE",
            Field::Fratricide => "FRATRICIDE",
            Field::PosLag => "POSITION LAG",
            Field::WxSel => "WX CHANGE",
            Field::WxAdd => "ADD WX CHANGE",
            Field::WxDel => "REMOVE WX CHANGE",
            Field::WxTime => "CHANGE AT",
            Field::WxPreset => "CHANGE TO",
            Field::WxWindFrom => "NEW WIND FROM",
            Field::WxWindSpeed => "NEW WIND",
            Field::EvSel => "EVENT",
            Field::EvAdd => "ADD EVENT",
            Field::EvDel => "REMOVE EVENT",
            Field::EvTime => "AT",
            Field::EvSide => "SIDE",
            Field::EvKind => "KIND",
            Field::EvTarget => "TARGET",
            Field::EvAmount => "AMOUNT",
            Field::EvSmoke => "SMOKE",
            Field::CgFill => "CARGO",
            Field::CgFuel => "FUEL",
            Field::CgSmoke => "SMOKE SALVOS",
            Field::CgRound => "ROUND TYPE",
            Field::CgRounds => "ROUNDS",
            Field::AiTask => "TASK",
            Field::AiAdd => "ADD TASK",
            Field::AiDel => "REMOVE TASK",
            Field::AiMission => "MISSION",
            Field::AiPlatoons => "PLATOONS",
            Field::AiStart => "START",
            Field::AiRelease => "RELEASE",
            Field::AiLatest => "LATEST",
            Field::AiObjective => "OBJECTIVE",
            Field::AiRadius => "POSITION RADIUS",
            Field::AiFacing => "FACING",
            Field::AiAxis => "AXIS",
            Field::AiAlt => "ALTERNATES",
        }
    }

    fn field_tip(f: Field) -> &'static str {
        match f {
            Field::Side => "SIDE THAT P PLACES UNITS FOR",
            Field::Doctrine => "DOCTRINE PACK OF THE SIDE (DATA/DOCTRINE)",
            Field::TechYear => "PRETEND THE SIDE LIVES IN THIS YEAR (OLDER OR NEWER EQUIPMENT)",
            Field::Vehicle => "VEHICLE TYPE P PLACES (IN SERVICE AT THE SIDE'S YEAR); ALSO SETS THE SELECTED UNIT",
            Field::Squad => {
                "SQUAD TYPE I PLACES (ON A CARRIER UNDER THE CURSOR IT RIDES IN IT); ALSO SETS THE SELECTED SQUAD"
            }
            Field::Platoon => "START A NEW PLATOON FOR THE NEXT PLACED VEHICLE",
            Field::Ammo => "SELECTED VEHICLE'S AMMUNITION AT THE START, 10 % STEPS (A UNIT THAT HAS ALREADY FOUGHT)",
            Field::Fuel => "SELECTED VEHICLE'S FUEL AT THE START, 10 % STEPS",
            Field::Kit => "SELECTED TANK'S MINE PLOUGH OR ROLLER (KITS THAT FIT IT, IN SERVICE AT THE SIDE'S YEAR)",
            Field::ObKind => {
                "OBSTACLE KIND X PLACES (AND THE SELECTED OBSTACLE'S): DITCH, WIRE, ABATIS, TEETH, MINEFIELD"
            }
            Field::ObMine => "MINE TYPE OF A MINEFIELD (DATA/COMBAT/OBSTACLES.RON)",
            Field::ObDensity => "MINES PER METRE OF FRONT (FM 20-32: 0.5 DISRUPT, 1.0 TURN, 1.1+ BLOCK)",
            Field::ObWidth => "WIDTH OF THE BAND (A MINEFIELD'S DEPTH); DEFAULT = THE KIND'S",
            Field::ObReported => {
                "YES: THE OTHER SIDE KNOWS THE SELECTED OBSTACLE FROM THE START (RECONNAISSANCE OR INTELLIGENCE BEFORE THE BATTLE)"
            }
            Field::Year => "SCENARIO YEAR: DECIDES WHICH VEHICLES EXIST",
            Field::Month => "SCENARIO MONTH: SUN AND DAY LENGTH",
            Field::Day => "SCENARIO DAY OF THE MONTH",
            Field::Start => "LOCAL SOLAR TIME AT THE START, 30 MIN STEPS",
            Field::Preset => {
                "WEATHER PRESET: VISIBILITY, THERMAL EXTINCTION, SKY LIGHT, GOING (DATA/COMBAT/WEATHER.RON)"
            }
            Field::WindFrom => "DIRECTION THE WIND BLOWS FROM: DRIFTS SMOKE, 15° STEPS",
            Field::WindSpeed => "WIND SPEED: HOW FAST SMOKE DRIFTS",
            Field::Latitude => "LATITUDE OF THE MAP: SUN ELEVATION, DAWN AND DUSK",
            Field::Moon => "MOON ILLUMINATION AT NIGHT (0 NEW, 1 FULL)",
            Field::Battery => "SELECT THE NEXT BATTERY OF THE SIDE (B PLACES A NEW ONE AT THE CURSOR, DEL REMOVES)",
            Field::BatteryType => "BATTERY TYPE (DATA/COMBAT/FIRES.RON), IN SERVICE AT THE SIDE'S YEAR",
            Field::BatteryHe => "HE ROUNDS IN STOCK; TYPE = THE TYPE'S OWN STOCK",
            Field::BatterySmoke => "SMOKE ROUNDS IN STOCK; TYPE = THE TYPE'S OWN STOCK",
            Field::VicOn => "VICTORY CONDITIONS ON OR OFF (OFF: THE SCENARIO RUNS UNTIL STOPPED)",
            Field::VicTime => {
                "SCENARIO LENGTH, 5 MIN STEPS: AT THE END THE OBJECTIVE HOLDER WINS, TIES TO THE DEFENDER"
            }
            Field::VicObjective => "OBJECTIVE THE ATTACKER MUST SEIZE (HOLD ALONE FOR 2 MIN)",
            Field::VicAttacker => "ATTACKING SIDE; THE OTHER SIDE DEFENDS",
            Field::VicLoss => "A SIDE THAT LOSES THIS SHARE OF ITS VEHICLES LOSES AT ONCE",
            Field::BatteryResupply => "BASIC LOADS HELD IN THE TRAINS FOR THE SELECTED BATTERY; TYPE = THE TYPE'S OWN",
            Field::AirSel => "SELECT THE NEXT AIR ASSET OF THE SIDE (ATTACK AIRCRAFT OR ATTACK HELICOPTERS ON CALL)",
            Field::AirAdd => "ADD AN AIR ASSET: THE FIRST AIRCRAFT IN SERVICE AT THE SIDE'S YEAR, A PAIR, ONE SORTIE",
            Field::AirDel => "REMOVE THE SELECTED AIR ASSET",
            Field::AirType => "AIRCRAFT TYPE (DATA/AIRCRAFT), IN SERVICE AT THE SIDE'S YEAR",
            Field::AirCount => "AIRCRAFT IN THE FLIGHT OR TEAM (1-4)",
            Field::AirSorties => "SORTIES IN THE BATTLE: AFTER EACH THE ASSET REARMS FOR ITS TURNAROUND TIME",
            Field::AirFrom => "TIME AFTER THE START FROM WHICH IT TAKES REQUESTS, 5 MIN STEPS",
            Field::AirResponse => "TIME FROM AN ACCEPTED REQUEST TO ON STATION, 1 MIN STEPS; TYPE = THE AIRCRAFT'S OWN",
            Field::AirBase => "THE MAP EDGE THE AIRCRAFT COME FROM (BASE BEYOND IT, LEVEL WITH THE SIDE'S UNITS)",
            Field::DemSel => "SELECT THE NEXT DEMOLITION OF THE SIDE (D PLACES ONE ON A BRIDGE, DEL REMOVES)",
            Field::DemTime => "BLOW THE BRIDGE NEAREST THE MARK AT THIS TIME OF DAY, 5 MIN STEPS; NEVER = NOT ON TIME",
            Field::DemWord => "BLOW IT WHEN THE SIDE SENDS THIS CODE WORD (ITS DOCTRINE'S LIST)",
            Field::DemEnemy => "BLOW IT WHEN A REPORTED ENEMY COMES WITHIN THIS DISTANCE, 100 M STEPS",
            Field::TxName => "CLICK TO TYPE THE SCENARIO NAME (SAVING ADDS (CUSTOM) TO A SHIPPED ONE)",
            Field::TxSideName => "CLICK TO TYPE THE NAME OF THE SIDE SHOWN IN THE SIDE ROW",
            Field::TxObjective => "SELECT THE NEXT OBJECTIVE (OR CLICK ONE ON THE MAP)",
            Field::TxObjName => "CLICK TO TYPE THE SELECTED OBJECTIVE'S NAME (VICTORY AND AI TASKS FOLLOW)",
            Field::TxBriefing => "CLICK TO TYPE THE SITUATION AND MISSION TEXT OF THE SELECT SCREEN",
            Field::JamSel => "SELECT THE NEXT JAMMER OF THE SIDE (J PLACES ONE AT THE CURSOR, DEL REMOVES)",
            Field::JamClass => "JAMMER CLASS (DATA/COMBAT/COMMS.RON), IN SERVICE AT THE SIDE'S YEAR",
            Field::RadSel => "SELECT THE NEXT RADAR OF THE SIDE (K PLACES ONE AT THE CURSOR, DEL REMOVES)",
            Field::RadClass => "WEAPON-LOCATING RADAR CLASS (DATA/COMBAT/FIRES.RON), IN SERVICE AT THE SIDE'S YEAR",
            Field::RadFacing => "COMPASS DIRECTION OF THE CENTRE OF THE SEARCH SECTOR (STEP 15 DEG)",
            Field::JamStart => "FROM THE START, WHEN THE SIDE FIRST HAS AN ENEMY CONTACT, OR AT A TIME",
            Field::Fratricide => "CREWS CAN MISTAKE FRIENDS FOR ENEMIES (REALISM OPTION OF THIS SCENARIO)",
            Field::PosLag => "OWN UNITS SHOW WHERE THEY LAST REPORTED, BY THE ERA'S POSITION REPORTING",
            Field::WxSel => "SELECT THE NEXT SCHEDULED WEATHER CHANGE",
            Field::WxAdd => "ADD A WEATHER CHANGE 30 MIN AFTER THE LAST ONE (A FRONT PASSING: IT TAKES EFFECT AT ONCE)",
            Field::WxDel => "REMOVE THE SELECTED WEATHER CHANGE",
            Field::WxTime => "WHEN THE SELECTED CHANGE TAKES EFFECT, 15 MIN STEPS",
            Field::WxPreset => "THE WEATHER FROM THAT TIME: VISIBILITY, LIGHT, GOING",
            Field::WxWindFrom => "THE WIND FROM THAT TIME (SAME = UNCHANGED), 15° STEPS",
            Field::WxWindSpeed => "THE WIND SPEED FROM THAT TIME (SAME = UNCHANGED)",
            Field::EvSel => "SELECT THE NEXT RE-ARM EVENT",
            Field::EvAdd => "ADD AN EVENT (A LOGPAC 30 MIN INTO THE SCENARIO)",
            Field::EvDel => "REMOVE THE SELECTED EVENT",
            Field::EvTime => "WHEN THE LOGPAC ARRIVES, 5 MIN STEPS",
            Field::EvSide => "SIDE THE LOGPAC SUPPLIES",
            Field::EvKind => "REARM (ROUNDS AND SMOKE), REFUEL, OR BATTERY ROUNDS",
            Field::EvTarget => "ALL PLATOONS OF THE SIDE, ONE PLATOON, OR THE BATTERY",
            Field::EvAmount => "SHARE OF THE FULL LOAD RESTORED, 10 % STEPS; BATTERY: HE ROUNDS ADDED",
            Field::EvSmoke => "BATTERY EVENTS: SMOKE ROUNDS ADDED",
            Field::CgFill => "CLICK: THE TYPE'S DEFAULT FILL OR A CUSTOM CARGO OF THE SELECTED TRUCK",
            Field::CgFuel => "FUEL THE TRUCK CARRIES, 100 L STEPS (NOT CAPPED BY ITS TANK)",
            Field::CgSmoke => "SMOKE SALVOS THE TRUCK CARRIES",
            Field::CgRound => "SELECT THE ROUND TYPE THE ROUNDS ROW SETS",
            Field::CgRounds => "ROUNDS OF THE SELECTED TYPE, 10 STEPS; 0 REMOVES THEM FROM THE CARGO",
            Field::AiTask => "SELECT THE NEXT TASK OF THE SIDE'S COMMANDER AI",
            Field::AiAdd => "ADD A TASK (DEFEND AT THE CURSOR); GIVE IT A MISSION AND PLATOONS",
            Field::AiDel => "REMOVE THE SELECTED TASK",
            Field::AiMission => {
                "ATTACK ALONG AN AXIS, DEFEND A POSITION, RECON AHEAD, OR RESERVE (CHANGING KEEPS WHAT IT CAN)"
            }
            Field::AiPlatoons => "+ GIVES THE TASK THE NEXT PLATOON WITHOUT ONE, - TAKES THE LAST ONE AWAY",
            Field::AiStart => "SECONDS AFTER THE START BEFORE THE TASK BEGINS, 1 MIN STEPS",
            Field::AiRelease => "HOLD AT THE START UNTIL THE SIDE HAS A CONTACT (RECON FOUND THE ENEMY)",
            Field::AiLatest => "LATEST RELEASE FOR RELEASE ON CONTACT, 5 MIN STEPS; NONE = WAIT FOR CONTACT ONLY",
            Field::AiObjective => "OBJECTIVE TO SEIZE (ATTACK, RESERVE) OR TO RETAKE WITH A COUNTER-ATTACK (DEFEND)",
            Field::AiRadius => "RADIUS OF THE BATTLE POSITION, 50 M STEPS (B PUTS ITS CENTRE AT THE CURSOR)",
            Field::AiFacing => "DIRECTION OF THE EXPECTED THREAT, 15° STEPS",
            Field::AiAxis => "AXIS OF ADVANCE: A ADDS A POINT AT THE CURSOR, - REMOVES THE LAST",
            Field::AiAlt => "ALTERNATE POSITIONS A DEFENDER DISPLACES TO: N ADDS ONE AT THE CURSOR, - REMOVES THE LAST",
        }
    }

    fn field_value(&self, f: Field, ds: &DataSet) -> String {
        let side = &self.def.sides[self.side];
        let w = &self.def.weather;
        match f {
            Field::Side => side.name.clone(),
            Field::Doctrine => side.doctrine.to_uppercase(),
            Field::TechYear => side.tech_year.map_or("AS DATE".into(), |y| y.to_string()),
            Field::Vehicle => ds.vehicle(&self.vehicle).map_or("-".to_owned(), |v| v.name.to_uppercase()),
            Field::Squad => ds.squad(&self.squad).map_or("-".to_owned(), |q| q.name.to_uppercase()),
            Field::Platoon => self.platoon[self.side].as_deref().unwrap_or("-").to_owned(),
            Field::Kit => match self.sel {
                Some(Sel::Unit(s, u)) if self.def.sides[s].units[u].squad.is_none() => {
                    let unit = &self.def.sides[s].units[u];
                    unit.kit
                        .as_deref()
                        .map_or("NONE".into(), |k| ds.obstacles.kit(k).map_or(k.to_uppercase(), |d| d.name.clone()))
                }
                _ => "-".into(),
            },
            Field::ObKind | Field::ObMine | Field::ObDensity | Field::ObWidth | Field::ObReported => {
                self.obstacle_value(f, ds)
            }
            Field::Ammo | Field::Fuel => match self.sel {
                Some(Sel::Unit(s, u)) if self.def.sides[s].units[u].squad.is_none() => {
                    let unit = &self.def.sides[s].units[u];
                    let v = if f == Field::Ammo { unit.ammo_fraction } else { unit.fuel_fraction };
                    v.map_or("FULL".into(), |v| format!("{:.0} %", v * 100.0))
                }
                _ => "-".into(),
            },
            Field::Year => self.def.date.0.to_string(),
            Field::Month => format!("{:02}", self.def.date.1),
            Field::Day => format!("{:02}", self.def.date.2),
            Field::Start => format::clock(f64::from(self.def.start_time_s)),
            Field::Preset => ds.weather.preset(&w.preset).map_or(w.preset.to_uppercase(), |p| p.name.to_uppercase()),
            Field::WindFrom => format!("{} {:03.0}°", compass(w.wind_from_deg), w.wind_from_deg),
            Field::WindSpeed => format!("{:.0} M/S", w.wind_speed_mps),
            Field::Latitude => {
                format!("{:.0}° {}", w.latitude_deg.abs(), if w.latitude_deg < 0.0 { "S" } else { "N" })
            }
            Field::Moon => format!("{:.2}", w.moon_phase),
            Field::Battery | Field::BatteryType | Field::BatteryHe | Field::BatterySmoke => self.fires_value(f, ds),
            Field::VicOn | Field::VicTime | Field::VicObjective | Field::VicAttacker | Field::VicLoss => {
                self.victory_value(f)
            }
            Field::BatteryResupply => self.value_resupplies(ds),
            Field::AirSel
            | Field::AirAdd
            | Field::AirDel
            | Field::AirType
            | Field::AirCount
            | Field::AirSorties
            | Field::AirFrom
            | Field::AirResponse
            | Field::AirBase => self.value_air(f, ds, self.map_size()),
            Field::DemSel | Field::DemTime | Field::DemWord | Field::DemEnemy => self.value_demo(f),
            Field::TxName | Field::TxSideName | Field::TxObjective | Field::TxObjName | Field::TxBriefing => {
                self.value_text(f)
            }
            Field::JamSel
            | Field::JamClass
            | Field::JamStart
            | Field::RadSel
            | Field::RadClass
            | Field::RadFacing
            | Field::Fratricide
            | Field::PosLag => self.value_comms(f, ds),
            Field::EvSel
            | Field::EvAdd
            | Field::EvDel
            | Field::EvTime
            | Field::EvSide
            | Field::EvKind
            | Field::EvTarget
            | Field::EvAmount
            | Field::EvSmoke => self.value_events(f),
            Field::WxSel
            | Field::WxAdd
            | Field::WxDel
            | Field::WxTime
            | Field::WxPreset
            | Field::WxWindFrom
            | Field::WxWindSpeed => self.value_wx(f, ds),
            Field::CgFill | Field::CgFuel | Field::CgSmoke | Field::CgRound | Field::CgRounds => {
                self.value_cargo(f, ds)
            }
            Field::AiTask
            | Field::AiAdd
            | Field::AiDel
            | Field::AiMission
            | Field::AiPlatoons
            | Field::AiStart
            | Field::AiRelease
            | Field::AiLatest
            | Field::AiObjective
            | Field::AiRadius
            | Field::AiFacing
            | Field::AiAxis
            | Field::AiAlt => self.value_ai(f),
        }
    }

    /// Panel buttons: page tabs, then the page's value rows with their - / + steps.
    pub fn buttons(&self, ds: &DataSet) -> Vec<Button<EdAction>> {
        let mut out = Vec::new();
        let (x, y, w) = (PANEL_X, PANEL_Y, PANEL_W);
        let n = TABS_PER_ROW as f32;
        let tw = (w - 12.0 - (n - 1.0) * 4.0) / n;
        for (k, p) in Page::ALL.iter().enumerate() {
            let (col, row) = ((k % TABS_PER_ROW) as f32, (k / TABS_PER_ROW) as f32);
            let r = Rect::new(x + 6.0 + col * (tw + 4.0), y + TABS_Y + row * (ROW_H + 6.0), tw, ROW_H + 2.0);
            out.push(
                Button::new(r, Look::Bar, format!("{} {}", p.key(), p.label()), EdAction::Page(*p))
                    .key(p.key())
                    .tip(p.tip())
                    .active(self.page == *p),
            );
        }
        for (k, f) in self.page.fields().iter().enumerate() {
            let ry = y + ROWS_Y + k as f32 * ROW_STEP;
            let rw = w - 12.0 - 2.0 * (STEP_W + 2.0);
            let focus = self.focus == k;
            out.push(
                Button::new(Rect::new(x + 6.0, ry, rw, ROW_H), Look::Row, Self::field_label(*f), EdAction::Step(*f, 1))
                    .value(self.field_value(*f, ds))
                    .tip(Self::field_tip(*f))
                    .active(focus),
            );
            let sx = x + 6.0 + rw + 2.0;
            out.push(
                Button::new(Rect::new(sx, ry, STEP_W, ROW_H), Look::Bar, "-", EdAction::Step(*f, -1))
                    .key("-")
                    .tip("PREVIOUS VALUE (PGUP / PGDN FOCUS A ROW)"),
            );
            out.push(
                Button::new(Rect::new(sx + STEP_W + 2.0, ry, STEP_W, ROW_H), Look::Bar, "+", EdAction::Step(*f, 1))
                    .key("=")
                    .tip("NEXT VALUE (PGUP / PGDN FOCUS A ROW)"),
            );
        }
        out
    }

    /// Info lines below the rows: page notes, totals, save state and problems.
    fn info_lines(&self, ds: &DataSet) -> Vec<(String, Rgba)> {
        let mut lines = Vec::new();
        match self.page {
            Page::Units => {
                let units = self.def.sides.iter().flat_map(|s| &s.units);
                let squads = units.clone().filter(|u| u.squad.is_some()).count();
                lines.push((
                    format!(
                        "VEHICLES {}   SQUADS {squads}   OBJECTIVES {}",
                        units.count() - squads,
                        self.def.objectives.len()
                    ),
                    style::TEXT_DIM,
                ));
                lines.extend(self.carrier_line(ds));
            }
            Page::Weather => {
                lines.extend(self.weather_lines(ds));
                lines.extend(self.lines_wx(ds));
            }
            Page::Fires => lines.extend(self.fires_lines(ds)),
            Page::Victory => lines.extend(self.victory_lines()),
            Page::Obstacles => {
                lines.extend(self.obstacle_lines());
                lines.extend(self.lines_demo());
            }
            Page::Text => lines.extend(self.lines_text()),
            Page::Comms => lines.extend(self.lines_comms(ds)),
            Page::Logi => lines.extend(self.lines_events()),
            Page::Cargo => lines.extend(self.lines_cargo(ds)),
            Page::Ai => lines.extend(self.lines_ai()),
        }
        lines.extend(self.supply_lines(ds));
        lines.push((if self.unsaved { "UNSAVED  CTRL+S".to_owned() } else { "SAVED".to_owned() }, style::TEXT_DIM));
        for p in self.problems(ds).into_iter().take(4) {
            lines.push((p, style::HOSTILE));
        }
        // Wrap to the panel (lines are measured with the layout's own estimate).
        let max = PANEL_W - 20.0;
        let mut out = Vec::new();
        for (text, c) in lines {
            let mut cur = String::new();
            for word in text.split(' ') {
                let next = if cur.is_empty() { word.to_owned() } else { format!("{cur} {word}") };
                if !cur.is_empty() && crate::hud::text_w(&next, style::FONT_S) > max {
                    out.push((std::mem::take(&mut cur), c));
                    cur = format!("  {word}");
                } else {
                    cur = next;
                }
            }
            out.push((cur, c));
        }
        out
    }

    /// The selected carrier's squads and seats.
    fn carrier_line(&self, ds: &DataSet) -> Option<(String, Rgba)> {
        let Some(Sel::Unit(s, u)) = self.sel else { return None };
        let c = &self.def.sides[s].units[u];
        let (cap, aboard) = self.seats(s, c, ds)?;
        let names: Vec<&str> = self.def.sides[s]
            .units
            .iter()
            .filter(|q| q.mounted_in.as_deref() == Some(c.callsign.as_str()))
            .map(|q| q.callsign.as_str())
            .collect();
        let who = if names.is_empty() { "EMPTY".to_owned() } else { names.join(" ") };
        Some((format!("{} CARRIES {who}   {aboard} OF {cap} SEATS", c.callsign), style::TEXT))
    }

    /// The selected supply point's stock (M8c), on every page.
    fn supply_lines(&self, ds: &DataSet) -> Vec<(String, Rgba)> {
        let Some(Sel::Supply(s, k)) = self.sel else { return Vec::new() };
        let sp = &self.def.sides[s].supply_points[k];
        let mut lines = vec![(
            format!("{} ({})   [ ] HALF/DOUBLE  R UNLIMITED", sp.callsign, self.def.sides[s].name),
            style::AMBER,
        )];
        if sp.unlimited {
            lines.push(("STOCK   UNLIMITED".into(), style::TEXT));
        } else {
            lines.push((format!("STOCK   {:.0} L   SMOKE SALVOS {}", sp.fuel_l, sp.smoke_salvos), style::TEXT));
            let rounds: Vec<String> = sp
                .rounds
                .iter()
                .map(|(id, n)| format!("{} {n}", ds.ammo(id).map_or(id.to_uppercase(), |a| a.kind.label().to_owned())))
                .collect();
            lines.push((
                format!("        {}", if rounds.is_empty() { "NO ROUNDS".into() } else { rounds.join(" · ") }),
                style::TEXT,
            ));
        }
        lines
    }

    /// What the weather page's settings give at the start time (sim formulas, display only).
    fn weather_lines(&self, ds: &DataSet) -> Vec<(String, Rgba)> {
        let w = &self.def.weather;
        let Some(p) = ds.weather.preset(&w.preset) else {
            return vec![(format!("UNKNOWN WEATHER {}", w.preset.to_uppercase()), style::HOSTILE)];
        };
        let hour = f64::from(self.def.start_time_s) / 3600.0;
        let sun = sim::weather::sun_elevation_deg(w.latitude_deg, self.def.date, 0, hour);
        let light = sim::weather::light_factor(sun, w.moon_phase, p.sky_light.get(), &ds.detection);
        let mut v = vec![
            (format!("VISIBILITY {}", format::distance(p.visibility_m.get())), style::TEXT_DIM),
            (format!("SUN {sun:+.0}° AT START   LIGHT {:.0} %", light * 100.0), style::TEXT_DIM),
        ];
        if p.traction_factor.get() < 0.9 {
            v.push(("GOING SOFT".into(), style::TEXT_DIM));
        }
        v
    }

    /// Panel frame (also the area that swallows map clicks).
    fn panel_rect(&self, ds: &DataSet) -> Rect {
        let rows = self.page.fields().len() as f32;
        let lines = self.info_lines(ds).len() as f32;
        Rect::new(PANEL_X, PANEL_Y, PANEL_W, ROWS_Y + rows * ROW_STEP + 6.0 + lines * LINE_H + 6.0)
    }

    /// Saving never overwrites a shipped scenario: edits go to `<id>-custom`.
    pub fn prepare_save(&mut self) {
        if !self.def.id.ends_with("-custom") {
            self.def.id.push_str("-custom");
            self.def.name.push_str(" (CUSTOM)");
        }
    }

    /// Problems that make the scenario unplayable (shown in the panel).
    fn problems(&self, ds: &DataSet) -> Vec<String> {
        sim_data::scenario_problems(&self.def, ds)
    }

    pub fn draw_world(&self, f: &mut Frame, cam: &Camera, ds: &DataSet) {
        self.draw_batteries(f, cam, ds);
        self.draw_obstacles(f, cam, ds);
        self.draw_jammers(f, cam, ds);
        self.draw_demolitions(f, cam);
        if self.page == Page::Ai {
            self.draw_ai(f, cam);
        }
        for (k, o) in self.def.objectives.iter().enumerate() {
            let c = if self.sel == Some(Sel::Objective(k)) { style::SELECT } else { style::AMBER };
            let p = cam.to_screen(o.centre);
            f.circle_lines(p, (o.radius_m / cam.mpp) as f32, c);
            if self.page == Page::Victory && self.victory_objective() == Some(o.name.as_str()) {
                f.circle_lines(p, (o.radius_m / cam.mpp) as f32 + 4.0, c);
            }
            f.text(&o.name, p[0] - 16.0, p[1] - 6.0, style::FONT_L - 8, c);
        }
        for (si, side) in self.def.sides.iter().enumerate() {
            let c = if si == 0 { style::FRIENDLY } else { style::HOSTILE };
            for (k, sp) in side.supply_points.iter().enumerate() {
                let c = if self.sel == Some(Sel::Supply(si, k)) { style::SELECT } else { c };
                symbols::supply_point(f, cam, sp.position, self.point_radius_m, &sp.callsign, c);
            }
            if let Some(cp) = side.collection_point {
                let c = if self.sel == Some(Sel::Umcp(si)) { style::SELECT } else { c };
                symbols::collection_point(f, cam, cp, c);
            }
        }
        for (si, side) in self.def.sides.iter().enumerate() {
            let c = if si == 0 { style::FRIENDLY } else { style::HOSTILE };
            for (ui, u) in side.units.iter().enumerate().filter(|(_, u)| u.mounted_in.is_none()) {
                let p = cam.to_screen(u.position);
                let truck = ds.vehicle(&u.vehicle).is_some_and(|v| v.cargo.is_some());
                match (si == 0, u.squad.is_some()) {
                    (true, false) if truck => symbols::friendly_supply(f, p, c),
                    (false, false) if truck => symbols::hostile_supply(f, p, c),
                    (true, false) => symbols::friendly_armour(f, p, c),
                    (false, false) => symbols::hostile_armour(f, p, c),
                    (true, true) => symbols::friendly_infantry(f, p, c, symbols::SQUAD_SCALE),
                    (false, true) => symbols::hostile_infantry(f, p, c, symbols::SQUAD_SCALE),
                }
                if u.squad.is_some() {
                    symbols::echelon_squad(f, p, 6.0, c);
                }
                symbols::heading_staff(f, p, u.heading_deg.to_radians(), 14.0, c);
                // Men aboard a carrier, as on the game map ("1-1 +6").
                let men: u32 = side
                    .units
                    .iter()
                    .filter(|q| q.mounted_in.as_deref() == Some(u.callsign.as_str()))
                    .filter_map(|q| ds.squad(q.squad.as_deref()?))
                    .map(|q| q.men as u32)
                    .sum();
                let label = if men > 0 { format!("{} +{men}", u.callsign) } else { u.callsign.clone() };
                f.text(&label, p[0] + 18.0, p[1] - 6.0, style::FONT_L - 10, c);
                if self.sel == Some(Sel::Unit(si, ui)) {
                    symbols::selection(f, p);
                }
            }
        }
    }

    /// Panel frame, title and info lines; the buttons are drawn by the map screen.
    pub fn draw_ui(&self, f: &mut Frame, screen: P2, ds: &DataSet) {
        let r = self.panel_rect(ds);
        f.rect(r.x, r.y, r.w, r.h, style::PANEL);
        f.rect_lines(r.x, r.y, r.w, r.h, style::PANEL_EDGE);
        f.text("SCENARIO", r.x + 10.0, r.y + 6.0, style::FONT_S, style::AMBER);
        let name = self.def.name.to_uppercase();
        let nw = f.text_width(&name, style::FONT_S);
        let nx = (r.x + r.w - 10.0 - nw).max(r.x + 90.0);
        f.text(&name, nx, r.y + 6.0, style::FONT_S, style::TEXT);
        let y0 = r.y + ROWS_Y + self.page.fields().len() as f32 * ROW_STEP + 6.0;
        for (k, (l, c)) in self.info_lines(ds).iter().enumerate() {
            f.text(l, r.x + 10.0, y0 + k as f32 * LINE_H, style::FONT_S, *c);
        }
        let help = match self.page {
            Page::Units => {
                "P PLACE  I SQUAD (ON A CARRIER: MOUNTED)  LMB SELECT/DRAG  R ROTATE  DEL REMOVE  O OBJECTIVE ([ ] RADIUS)  S SUPPLY POINT  M UMCP"
            }
            Page::Weather => "CLICK OR + NEXT VALUE  - PREVIOUS  PGUP/PGDN FOCUS, - / = STEP",
            Page::Fires => "B PLACE BATTERY AT CURSOR  LMB SELECT/DRAG  DEL REMOVE",
            Page::Victory => "O OBJECTIVE AT CURSOR ([ ] RADIUS)  CLICK OR + NEXT VALUE  - PREVIOUS",
            Page::Obstacles => {
                "X AT ONE END, X AT THE OTHER: OBSTACLE OF THE SIDE  D DEMOLITION ON A BRIDGE  LMB SELECT/DRAG  DEL REMOVE"
            }
            Page::Text => "CLICK A TEXT ROW AND TYPE  ENTER KEEPS  ESC DROPS  O OBJECTIVE AT CURSOR",
            Page::Comms => {
                "J JAMMER  F DIRECTION FINDER  K RADAR AT CURSOR  LMB SELECT/DRAG  DEL REMOVE  CLICK OR + NEXT VALUE  - PREVIOUS"
            }
            Page::Logi => "CLICK OR + NEXT VALUE  - PREVIOUS  ADD EVENT / REMOVE EVENT ROWS",
            Page::Cargo => "LMB SELECT A SUPPLY TRUCK  CLICK CARGO FOR A CUSTOM FILL",
            Page::Ai => "A AXIS POINT  B BATTLE POSITION  N ALTERNATE (ALL AT THE CURSOR)  CLICK OR + NEXT  - PREVIOUS",
        };
        hud::backed_text(
            f,
            &format!("{help}   1-{} PAGES  CTRL+S SAVE  F9 PLAY TEST  ESC MENU", Page::ALL.len()),
            10.0,
            screen[1] - 44.0,
            style::FONT_S,
            style::TEXT_DIM,
        );
        hud::backed_text(f, &self.status, r.x + r.w + 12.0, 44.0, style::FONT_S, style::AMBER);
    }

    pub fn over_ui(&self, s: P2, ds: &DataSet) -> bool {
        self.panel_rect(ds).contains(s)
    }
}

// ---------------------------------------------------------------------------------------------
// Fire support (M7d): batteries per side, `SideDef.fire_support`.
// ---------------------------------------------------------------------------------------------

/// Rounds step of the HE and smoke stock rows.
const ROUNDS_STEP: u32 = 10;

impl ScenarioEditor {
    /// The selected battery, if it belongs to the side being edited.
    fn battery_sel(&self) -> Option<usize> {
        match self.sel {
            Some(Sel::Battery(s, k)) if s == self.side => Some(k),
            _ => None,
        }
    }

    /// Place a battery of the side at `at`: the type of the selected one, else the first type in
    /// service at the side's year.
    fn place_battery(&mut self, at: [f64; 2], ds: &DataSet) {
        let year = self.year();
        let kind = self
            .battery_sel()
            .map(|k| self.def.sides[self.side].fire_support[k].battery.clone())
            .or_else(|| ds.fires.batteries.iter().find(|b| b.in_service.contains(year)).map(|b| b.id.clone()))
            .or_else(|| ds.fires.batteries.first().map(|b| b.id.clone()));
        let Some(battery) = kind else {
            self.status = "NO BATTERY TYPES IN DATA".into();
            return;
        };
        let taken = |c: &str| self.def.sides.iter().flat_map(|s| &s.fire_support).any(|b| b.callsign == c);
        let callsign = (1..).map(|n| format!("ARTY {n}")).find(|c| !taken(c)).expect("a free callsign");
        let side = &mut self.def.sides[self.side];
        side.fire_support.push(BatteryAssign {
            callsign: callsign.clone(),
            battery,
            position: at,
            he_rounds: None,
            smoke_rounds: None,
            resupplies: None,
        });
        self.sel = Some(Sel::Battery(self.side, side.fire_support.len() - 1));
        self.page = Page::Fires;
        self.focus = 1;
        self.status = format!("PLACED {callsign}");
        self.unsaved = true;
    }

    /// Step a battery row. False if nothing changed.
    fn step_fires(&mut self, f: Field, dir: i8, ds: &DataSet) -> bool {
        let s = self.side;
        if f == Field::Battery {
            let n = self.def.sides[s].fire_support.len();
            if n == 0 {
                self.status = "NO BATTERY: B PLACES ONE AT THE CURSOR".into();
                return false;
            }
            let k = self.battery_sel().map_or(0, |k| (k as i64 + i64::from(dir)).rem_euclid(n as i64) as usize);
            self.sel = Some(Sel::Battery(s, k));
            return false;
        }
        let Some(k) = self.battery_sel() else {
            self.status = "SELECT A BATTERY FIRST".into();
            return false;
        };
        let b = &mut self.def.sides[s].fire_support[k];
        let def = ds.fires.battery(&b.battery);
        let step = |cur: Option<u32>, stock: u32| {
            let v = i64::from(cur.unwrap_or(stock)) + i64::from(dir) * i64::from(ROUNDS_STEP);
            let v = v.clamp(0, 999) as u32;
            (v != stock).then_some(v)
        };
        match f {
            Field::BatteryType => {
                let list: Vec<&str> = ds.fires.batteries.iter().map(|b| b.id.as_str()).collect();
                if list.is_empty() {
                    return false;
                }
                b.battery = list[cycle(&list, &b.battery.as_str(), dir)].to_owned();
            }
            Field::BatteryHe => b.he_rounds = step(b.he_rounds, def.map_or(0, |d| d.he_rounds)),
            Field::BatterySmoke => b.smoke_rounds = step(b.smoke_rounds, def.map_or(0, |d| d.smoke_rounds)),
            _ => return false,
        }
        true
    }

    fn fires_value(&self, f: Field, ds: &DataSet) -> String {
        let Some(k) = self.battery_sel() else {
            return if f == Field::Battery {
                format!("{} OF THE SIDE", self.def.sides[self.side].fire_support.len())
            } else {
                "-".into()
            };
        };
        let b = &self.def.sides[self.side].fire_support[k];
        let def = ds.fires.battery(&b.battery);
        let rounds = |n: Option<u32>, stock: u32| n.map_or(format!("{stock} (TYPE DEFAULT)"), |n| n.to_string());
        match f {
            Field::Battery => b.callsign.clone(),
            Field::BatteryType => def.map_or(b.battery.to_uppercase(), |d| d.name.to_uppercase()),
            Field::BatteryHe => rounds(b.he_rounds, def.map_or(0, |d| d.he_rounds)),
            Field::BatterySmoke => rounds(b.smoke_rounds, def.map_or(0, |d| d.smoke_rounds)),
            _ => String::new(),
        }
    }

    fn fires_lines(&self, ds: &DataSet) -> Vec<(String, Rgba)> {
        let counts: Vec<String> =
            self.def.sides.iter().map(|s| format!("{} {}", s.name, s.fire_support.len())).collect();
        let mut v = vec![(format!("BATTERIES   {}", counts.join("   ")), style::TEXT_DIM)];
        let sel = self.battery_sel().and_then(|k| ds.fires.battery(&self.def.sides[self.side].fire_support[k].battery));
        match sel {
            Some(d) => v.push((
                format!(
                    "{} TUBES   RANGE {} - {}",
                    d.tubes,
                    format::distance(d.min_range_m.get()),
                    format::distance(d.max_range_m.get())
                ),
                style::TEXT_DIM,
            )),
            None => v.push(("B PLACES A BATTERY AT THE CURSOR".into(), style::TEXT_DIM)),
        }
        v
    }

    /// Batteries on the map (field artillery: frame with a filled dot); the selected one shows
    /// its minimum and maximum range.
    fn draw_batteries(&self, f: &mut Frame, cam: &Camera, ds: &DataSet) {
        for (si, side) in self.def.sides.iter().enumerate() {
            let c = if si == 0 { style::FRIENDLY } else { style::HOSTILE };
            for (k, b) in side.fire_support.iter().enumerate() {
                let p = cam.to_screen(b.position);
                symbols::field_artillery(f, p, c, si == 0);
                f.text(&b.callsign, p[0] + 18.0, p[1] - 6.0, style::FONT_L - 10, c);
                if self.sel == Some(Sel::Battery(si, k)) {
                    symbols::selection(f, p);
                    if let Some(d) = ds.fires.battery(&b.battery) {
                        for r in [d.min_range_m.get(), d.max_range_m.get()] {
                            f.circle_lines(p, (r / cam.mpp) as f32, style::TEXT_DIM);
                        }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Victory conditions (`ScenarioDef.victory`, sim::victory).
// ---------------------------------------------------------------------------------------------

/// Time-limit step and range (s).
const VIC_TIME_STEP_S: f64 = 300.0;
const VIC_TIME_S: (f64, f64) = (600.0, 6.0 * 3600.0);
/// Loss-limit step and range (share of a side's vehicles).
const VIC_LOSS_STEP: f64 = 0.05;
const VIC_LOSS: (f64, f64) = (0.1, 1.0);

impl ScenarioEditor {
    fn victory_objective(&self) -> Option<&str> {
        self.def.victory.as_ref().and_then(|v| v.objective.as_deref())
    }

    /// Step a victory row. False if nothing changed.
    fn step_victory(&mut self, f: Field, dir: i8) -> bool {
        let d = f64::from(dir);
        if f == Field::VicOn {
            self.def.victory = match self.def.victory {
                Some(_) => None,
                None => Some(VictoryDef {
                    time_limit_s: 3600.0,
                    objective: self.def.objectives.first().map(|o| o.name.clone()),
                    attacker: 0,
                    destroyed_fraction: 0.7,
                    meeting: false,
                }),
            };
            return true;
        }
        let names: Vec<Option<String>> =
            std::iter::once(None).chain(self.def.objectives.iter().map(|o| Some(o.name.clone()))).collect();
        let sides = self.def.sides.len();
        let Some(v) = &mut self.def.victory else {
            self.status = "VICTORY CONDITIONS ARE OFF".into();
            return false;
        };
        match f {
            Field::VicTime => {
                v.time_limit_s = (v.time_limit_s + VIC_TIME_STEP_S * d).clamp(VIC_TIME_S.0, VIC_TIME_S.1);
            }
            Field::VicObjective => v.objective = names[cycle(&names, &v.objective, dir)].clone(),
            Field::VicAttacker => {
                v.attacker = (v.attacker as i64 + i64::from(dir)).rem_euclid(sides.max(1) as i64) as usize;
            }
            Field::VicLoss => {
                let x = (v.destroyed_fraction + VIC_LOSS_STEP * d).clamp(VIC_LOSS.0, VIC_LOSS.1);
                // Keep the value on the 5 % grid (no drift from repeated float steps).
                v.destroyed_fraction = (x / VIC_LOSS_STEP).round() * VIC_LOSS_STEP;
            }
            _ => return false,
        }
        true
    }

    fn victory_value(&self, f: Field) -> String {
        let Some(v) = &self.def.victory else {
            return if f == Field::VicOn { "OFF".into() } else { "-".into() };
        };
        match f {
            Field::VicOn => "ON".into(),
            Field::VicTime => format!("{:.0} MIN", v.time_limit_s / 60.0),
            Field::VicObjective => v.objective.clone().unwrap_or_else(|| "NONE".into()),
            Field::VicAttacker => self.def.sides.get(v.attacker).map_or("-".into(), |s| s.name.clone()),
            Field::VicLoss => format!("{:.0} %", v.destroyed_fraction * 100.0),
            _ => String::new(),
        }
    }

    fn victory_lines(&self) -> Vec<(String, Rgba)> {
        let Some(v) = &self.def.victory else {
            return vec![("NO VICTORY CONDITIONS: RUNS UNTIL STOPPED".into(), style::TEXT_DIM)];
        };
        let end = format::clock(f64::from(self.def.start_time_s) + v.time_limit_s);
        let defender = self.def.sides.get((v.attacker + 1) % self.def.sides.len().max(1)).map_or("-", |s| &s.name);
        let mut out = vec![(format!("ENDS AT {end}; TIES GO TO {defender}"), style::TEXT_DIM)];
        if let Some(o) = &v.objective {
            out.push((format!("SEIZED: ATTACKER ALONE ON {o} FOR 2 MIN"), style::TEXT_DIM));
        }
        out
    }
}

// ---------------------------------------------------------------------------------------------
// Obstacles (M8d): `SideDef.obstacles`, placed by X at each end.
// ---------------------------------------------------------------------------------------------

/// Density step of the minefield row (mines per metre of front).
const DENSITY_STEP: f64 = 0.1;
/// Width step of the band row (m).
const WIDTH_STEP: f64 = 10.0;

impl ScenarioEditor {
    /// The selected obstacle, if it belongs to the side being edited.
    fn obstacle_sel(&self) -> Option<usize> {
        match self.sel {
            Some(Sel::Obstacle(s, k)) if s == self.side => Some(k),
            _ => None,
        }
    }

    /// X: the first press marks one end, the second places the obstacle to the other end.
    fn place_obstacle_point(&mut self, at: [f64; 2]) {
        let Some(a) = self.ob_start.take() else {
            self.ob_start = Some(at);
            self.status = format!("{}: X AT THE OTHER END", self.ob_kind.to_uppercase());
            return;
        };
        if ((at[0] - a[0]).powi(2) + (at[1] - a[1]).powi(2)).sqrt() < 10.0 {
            self.status = "OBSTACLE TOO SHORT".into();
            return;
        }
        let mines = if mined_kind(&self.ob_kind) { vec![(self.ob_mine.clone(), self.ob_density)] } else { vec![] };
        let side = self.side;
        self.def.sides[side].obstacles.push(ObstacleDef {
            kind: self.ob_kind.clone(),
            points: vec![a, at],
            width_m: None,
            height_m: None,
            mines,
            reported: false,
        });
        self.sel = Some(Sel::Obstacle(side, self.def.sides[side].obstacles.len() - 1));
        self.status = format!("{} PLACED", self.ob_kind.to_uppercase());
        self.unsaved = true;
    }

    /// Step an obstacle row: the placing default, and the selected obstacle with it. False if
    /// nothing changed.
    fn step_obstacles(&mut self, f: Field, dir: i8, ds: &DataSet) -> bool {
        let year = self.year();
        let sel = self.obstacle_sel();
        match f {
            Field::ObKind => {
                let list: Vec<&str> = ds.obstacles.kinds.iter().map(|k| k.id.as_str()).collect();
                if list.is_empty() {
                    return false;
                }
                self.ob_kind = list[cycle(&list, &self.ob_kind.as_str(), dir)].to_owned();
                if let Some(k) = sel {
                    let (kind, mine, density) = (self.ob_kind.clone(), self.ob_mine.clone(), self.ob_density);
                    let o = &mut self.def.sides[self.side].obstacles[k];
                    o.kind = kind;
                    o.width_m = None;
                    o.mines = if mined_kind(&o.kind) { vec![(mine, density)] } else { vec![] };
                }
            }
            Field::ObMine => {
                let list: Vec<&str> =
                    ds.obstacles.mines.iter().filter(|m| m.in_service.contains(year)).map(|m| m.id.as_str()).collect();
                if list.is_empty() {
                    return false;
                }
                self.ob_mine = list[cycle(&list, &self.ob_mine.as_str(), dir)].to_owned();
                if let Some(k) = sel {
                    let mine = self.ob_mine.clone();
                    for m in &mut self.def.sides[self.side].obstacles[k].mines {
                        m.0 = mine.clone();
                    }
                }
            }
            Field::ObDensity => {
                let cur = sel.and_then(|k| self.def.sides[self.side].obstacles[k].mines.first().map(|m| m.1));
                let d = (cur.unwrap_or(self.ob_density) + DENSITY_STEP * f64::from(dir)).clamp(0.1, 3.0);
                self.ob_density = (d * 10.0).round() / 10.0;
                if let Some(k) = sel {
                    let density = self.ob_density;
                    for m in &mut self.def.sides[self.side].obstacles[k].mines {
                        m.1 = density;
                    }
                }
            }
            Field::ObWidth => {
                let Some(k) = sel else {
                    self.status = "SELECT AN OBSTACLE".into();
                    return false;
                };
                let o = &mut self.def.sides[self.side].obstacles[k];
                let base = ds.obstacles.kind(&o.kind).map_or(10.0, |d| d.width_m.get());
                let w = (o.width_m.unwrap_or(base) + WIDTH_STEP * f64::from(dir)).clamp(2.0, 500.0);
                o.width_m = ((w - base).abs() > 1e-6).then_some(w);
            }
            Field::ObReported => {
                let Some(k) = sel else {
                    self.status = "SELECT AN OBSTACLE".into();
                    return false;
                };
                let o = &mut self.def.sides[self.side].obstacles[k];
                o.reported = !o.reported;
            }
            _ => return false,
        }
        true
    }

    fn obstacle_value(&self, f: Field, ds: &DataSet) -> String {
        let sel = self.obstacle_sel().map(|k| &self.def.sides[self.side].obstacles[k]);
        let kind = sel.map_or(self.ob_kind.as_str(), |o| o.kind.as_str());
        let mined = mined_kind(kind);
        match f {
            Field::ObKind => ds.obstacles.kind(kind).map_or(kind.to_uppercase(), |k| k.name.clone()),
            Field::ObMine if !mined => "-".into(),
            Field::ObMine => {
                let id = sel.and_then(|o| o.mines.first().map(|m| m.0.as_str())).unwrap_or(self.ob_mine.as_str());
                ds.obstacles.mine(id).map_or(id.to_uppercase(), |m| m.name.clone())
            }
            Field::ObDensity if !mined => "-".into(),
            Field::ObDensity => {
                let d = sel.and_then(|o| o.mines.first().map(|m| m.1)).unwrap_or(self.ob_density);
                format!("{d:.1} / M")
            }
            Field::ObWidth => match sel {
                Some(o) => {
                    let base = ds.obstacles.kind(&o.kind).map_or(0.0, |d| d.width_m.get());
                    format!("{:.0} M{}", o.width_m.unwrap_or(base), if o.width_m.is_none() { " (KIND)" } else { "" })
                }
                None => "-".into(),
            },
            Field::ObReported => match sel {
                Some(o) if o.reported => "YES".into(),
                Some(_) => "NO".into(),
                None => "-".into(),
            },
            _ => String::new(),
        }
    }

    fn obstacle_lines(&self) -> Vec<(String, Rgba)> {
        let n: Vec<String> = self.def.sides.iter().map(|s| format!("{} {}", s.name, s.obstacles.len())).collect();
        let mut out = vec![(format!("OBSTACLES   {}", n.join("   ")), style::TEXT_DIM)];
        if self.ob_start.is_some() {
            out.push(("X AT THE OTHER END TO PLACE IT".into(), style::AMBER));
        }
        out
    }

    /// Obstacles of both sides, as the game draws them (side 1 friendly, side 2 hostile colour).
    fn draw_obstacles(&self, f: &mut Frame, cam: &Camera, ds: &DataSet) {
        for (si, side) in self.def.sides.iter().enumerate() {
            let c = if si == 0 { style::FRIENDLY } else { style::HOSTILE };
            for (k, o) in side.obstacles.iter().enumerate() {
                let kd = ds.obstacles.kind(&o.kind);
                let view = sim::view::ObstacleView {
                    id: k as u32,
                    kind: o.kind.clone(),
                    name: kd.map_or(o.kind.to_uppercase(), |d| d.name.clone()),
                    points: o.points.clone(),
                    width_m: o.width_m.unwrap_or_else(|| kd.map_or(10.0, |d| d.width_m.get())),
                    own: si == 0,
                    blocks: kd.is_none_or(|d| !matches!(d.vehicle, sim_data::VehicleRule::Slow(_))),
                    breachable: true,
                    kit_breach: kd.is_some_and(|d| d.kit_breach),
                    blade_breach: kd.is_some_and(|d| d.blade_breach),
                    gap: kd.is_some_and(|d| d.vehicle == sim_data::VehicleRule::Gap),
                    hand_breach: kd.is_some_and(|d| d.hand_breach_s.is_some()),
                    lanes: Vec::new(),
                };
                let sel = self.sel == Some(Sel::Obstacle(si, k));
                symbols::obstacle(f, cam, &view, if sel { style::SELECT } else { c });
                if sel {
                    for p in &o.points {
                        f.circle_lines(cam.to_screen(*p), 5.0, style::SELECT);
                    }
                }
            }
        }
        if let Some(a) = self.ob_start {
            f.circle(cam.to_screen(a), 4.0, style::AMBER);
        }
    }
}

/// Obstacle kinds laid with mines (the editor gives them a mine type and density).
fn mined_kind(kind: &str) -> bool {
    matches!(kind, "minefield" | "scatterable")
}

#[cfg(test)]
fn test_data_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn data_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
    }

    /// Every field, exactly (`f64` debug output round-trips).
    fn dump(def: &ScenarioDef) -> String {
        format!("{def:?}")
    }

    #[test]
    fn steps_wrap_and_clamp() {
        let ds = DataSet::load(&data_dir()).unwrap();
        let def = DataSet::load_scenario(&data_dir(), "m1-move").unwrap();
        let mut ed = ScenarioEditor::new(def, &ds);
        ed.def.date = (2000, 1, 31);
        ed.act(EdAction::Step(Field::Month, 1), &ds);
        assert_eq!(ed.def.date, (2000, 2, 29), "leap February clamps the day");
        ed.act(EdAction::Step(Field::Month, -1), &ds);
        ed.act(EdAction::Step(Field::Month, -1), &ds);
        assert_eq!(ed.def.date.1, 12, "months wrap");
        ed.def.start_time_s = 600;
        ed.act(EdAction::Step(Field::Start, -1), &ds);
        assert_eq!(ed.def.start_time_s, 86_400 - 1200);
        ed.act(EdAction::Step(Field::WindFrom, -1), &ds);
        assert_eq!(ed.def.weather.wind_from_deg, 345.0);
        ed.act(EdAction::Step(Field::WindSpeed, -1), &ds);
        assert_eq!(ed.def.weather.wind_speed_mps, 0.0);
        for _ in 0..10 {
            ed.act(EdAction::Step(Field::Moon, 1), &ds);
        }
        assert_eq!(ed.def.weather.moon_phase, 1.0);
        let presets = ds.weather.presets.len();
        for _ in 0..presets {
            ed.act(EdAction::Step(Field::Preset, 1), &ds);
        }
        assert_eq!(ed.def.weather.preset, "clear", "presets cycle back");
        ed.act(EdAction::Step(Field::TechYear, 1), &ds);
        assert_eq!(ed.def.sides[0].tech_year, Some(ed.def.date.0 + 1));
        ed.act(EdAction::Step(Field::TechYear, -1), &ds);
        assert_eq!(ed.def.sides[0].tech_year, None, "back at the scenario date means no override");
    }

    #[test]
    fn weather_changes_are_scheduled_on_the_time_page() {
        // TODO J11: add, time, preset and wind rows, in time order; saved and loaded back.
        let ds = DataSet::load(&data_dir()).unwrap();
        let def = DataSet::load_scenario(&data_dir(), "m1-move").unwrap();
        let mut ed = ScenarioEditor::new(def, &ds);
        ed.act(EdAction::Page(Page::Weather), &ds);
        assert_eq!(ed.value_wx(Field::WxSel, &ds), "0 OF 0");
        ed.act(EdAction::Step(Field::WxAdd, 1), &ds);
        ed.act(EdAction::Step(Field::WxAdd, 1), &ds);
        let ch = &ed.def.weather.changes;
        assert_eq!((ch.len(), ch[0].at_s, ch[1].at_s), (2, 1800.0, 3600.0));
        assert_ne!(ch[0].preset, "clear", "a change changes the weather");
        // Moving the second change before the first re-sorts and keeps it selected.
        for _ in 0..4 {
            ed.act(EdAction::Step(Field::WxTime, -1), &ds);
        }
        assert_eq!(ed.def.weather.changes[0].at_s, 0.0);
        assert_eq!(ed.wx_sel, 0);
        ed.act(EdAction::Step(Field::WxWindFrom, 1), &ds);
        ed.act(EdAction::Step(Field::WxWindSpeed, 1), &ds);
        ed.act(EdAction::Step(Field::WxWindSpeed, 1), &ds);
        let c = &ed.def.weather.changes[0];
        assert_eq!((c.wind_from_deg, c.wind_speed_mps), (Some(0.0), Some(1.0)));
        assert_eq!(ed.value_wx(Field::WxWindSpeed, &ds), "1 M/S");
        let tmp = std::env::temp_dir().join(format!("tanks-scenedit-wx-{}", std::process::id()));
        std::fs::create_dir_all(tmp.join("scenarios")).unwrap();
        ed.prepare_save();
        DataSet::save_scenario(&tmp, &ed.def).unwrap();
        let back = DataSet::load_scenario(&tmp, &ed.def.id).unwrap();
        assert_eq!(back.weather.changes, ed.def.weather.changes);
        ed.act(EdAction::Step(Field::WxDel, 1), &ds);
        assert_eq!(ed.def.weather.changes.len(), 1);
    }

    #[test]
    fn ammo_and_fuel_rows_set_the_selected_vehicle() {
        // TODO C7: 10 % steps, full is no override, 0 % the floor; nothing without a selection.
        let ds = DataSet::load(&data_dir()).unwrap();
        let def = DataSet::load_scenario(&data_dir(), "m1-move").unwrap();
        let mut ed = ScenarioEditor::new(def, &ds);
        ed.sel = None;
        ed.act(EdAction::Step(Field::Ammo, -1), &ds);
        assert_eq!(ed.status, "SELECT A VEHICLE");
        assert_eq!(ed.field_value(Field::Ammo, &ds), "-");
        ed.sel = Some(Sel::Unit(0, 0));
        assert_eq!(ed.field_value(Field::Ammo, &ds), "FULL");
        for _ in 0..4 {
            ed.act(EdAction::Step(Field::Ammo, -1), &ds);
        }
        assert_eq!(ed.def.sides[0].units[0].ammo_fraction, Some(0.6));
        assert_eq!(ed.field_value(Field::Ammo, &ds), "60 %");
        for _ in 0..12 {
            ed.act(EdAction::Step(Field::Fuel, -1), &ds);
        }
        assert_eq!(ed.def.sides[0].units[0].fuel_fraction, Some(0.0));
        for _ in 0..12 {
            ed.act(EdAction::Step(Field::Fuel, 1), &ds);
        }
        assert_eq!(ed.def.sides[0].units[0].fuel_fraction, None, "back to full: no override");
        assert_eq!(step_fraction(Some(0.25), 1), Some(0.3));
        assert_eq!(step_fraction(Some(0.25), -1), Some(0.2));
        assert_eq!(step_fraction(Some(0.3), 1), Some(0.4));
        assert!(ed.unsaved);
        assert!(ed.problems(&ds).is_empty(), "{:?}", ed.problems(&ds));
    }

    #[test]
    fn obstacles_and_kits_are_placed_and_edited() {
        // M8d: X at each end places an obstacle of the side; the rows edit the selected one.
        let ds = DataSet::load(&data_dir()).unwrap();
        let def = DataSet::load_scenario(&data_dir(), "m1-move").unwrap();
        let mut ed = ScenarioEditor::new(def, &ds);
        ed.act(EdAction::Page(Page::Obstacles), &ds);
        while ed.ob_kind != "minefield" {
            ed.act(EdAction::Step(Field::ObKind, 1), &ds);
        }
        ed.place_obstacle_point([1000.0, 2000.0]);
        assert!(ed.def.sides[0].obstacles.is_empty(), "one end only");
        ed.place_obstacle_point([1400.0, 2000.0]);
        let o = &ed.def.sides[0].obstacles[0];
        assert_eq!((o.kind.as_str(), o.points.len()), ("minefield", 2));
        assert_eq!(o.mines.len(), 1);
        ed.act(EdAction::Step(Field::ObDensity, 1), &ds);
        assert!((ed.def.sides[0].obstacles[0].mines[0].1 - 0.6).abs() < 1e-9);
        ed.act(EdAction::Step(Field::ObWidth, -1), &ds);
        assert_eq!(ed.def.sides[0].obstacles[0].width_m, Some(90.0));
        while ed.def.sides[0].obstacles[0].kind != "wire" {
            ed.act(EdAction::Step(Field::ObKind, 1), &ds);
        }
        assert!(ed.def.sides[0].obstacles[0].mines.is_empty(), "no longer a minefield");
        // TODO D11: REPORTED toggles the obstacle's `reported`.
        assert_eq!(ed.obstacle_value(Field::ObReported, &ds), "NO");
        ed.act(EdAction::Step(Field::ObReported, 1), &ds);
        assert!(ed.def.sides[0].obstacles[0].reported);
        assert_eq!(ed.obstacle_value(Field::ObReported, &ds), "YES");
        // A plough on the first tank (m1a1, 1990).
        ed.sel = Some(Sel::Unit(0, 0));
        ed.act(EdAction::Step(Field::Kit, 1), &ds);
        assert!(ed.def.sides[0].units[0].kit.is_some());
        assert!(ed.problems(&ds).is_empty(), "{:?}", ed.problems(&ds));
        // Saved and loaded back as it was.
        let tmp = std::env::temp_dir().join(format!("tanks-scenedit-ob-{}", std::process::id()));
        std::fs::create_dir_all(tmp.join("scenarios")).unwrap();
        ed.prepare_save();
        DataSet::save_scenario(&tmp, &ed.def).unwrap();
        let back = DataSet::load_scenario(&tmp, &ed.def.id).unwrap();
        assert_eq!(dump(&back), dump(&ed.def));
        // Deleted with DEL.
        ed.sel = Some(Sel::Obstacle(0, 0));
        ed.delete_selected();
        assert!(ed.def.sides[0].obstacles.is_empty());
    }

    #[test]
    fn squads_go_into_carriers_or_on_the_ground() {
        let ds = DataSet::load(&data_dir()).unwrap();
        let def = DataSet::load_scenario(&data_dir(), "m1-move").unwrap();
        let mut ed = ScenarioEditor::new(def, &ds);
        ed.def.date.0 = 1990;
        ed.def.sides[0].units.clear();
        ed.vehicle = "m2_bradley".into();
        ed.place([1000.0, 1000.0]);
        let carrier = ed.sel;
        ed.squad = "rifle_squad_b".into();
        ed.place_squad([1000.0, 1000.0], carrier, &ds);
        let units = &ed.def.sides[0].units;
        assert_eq!(units.len(), 2);
        assert_eq!(units[1].mounted_in.as_deref(), Some(units[0].callsign.as_str()));
        assert_eq!(units[1].platoon, None, "it joins the carrier platoon's dismount platoon");
        // Six seats, six men: a second squad does not fit.
        ed.place_squad([1000.0, 1000.0], carrier, &ds);
        assert_eq!(ed.def.sides[0].units.len(), 2, "{}", ed.status);
        // Off the carrier: on the ground, in a squad platoon of its own.
        for k in 0..4 {
            ed.place_squad([1500.0 + 40.0 * k as f64, 1000.0], None, &ds);
        }
        let ground: Vec<&UnitDef> =
            ed.def.sides[0].units.iter().filter(|u| u.squad.is_some() && u.mounted_in.is_none()).collect();
        assert_eq!(ground.len(), 4);
        assert_eq!(ground[0].platoon, ground[2].platoon, "three squads to a platoon");
        assert_ne!(ground[0].platoon, ground[3].platoon);
        assert_ne!(ground[0].platoon, ed.def.sides[0].units[0].platoon, "never mixed with vehicles");
        assert!(
            ed.problems(&ds).iter().all(|p| !p.starts_with(&ed.def.sides[0].units[1].callsign)),
            "{:?}",
            ed.problems(&ds)
        );
        // The carrier takes its squad with it.
        ed.sel = carrier;
        ed.delete_selected();
        assert_eq!(ed.def.sides[0].units.iter().filter(|u| u.mounted_in.is_some()).count(), 0);
        assert!(ed.status.contains("1 SQUAD"), "{}", ed.status);
    }

    #[test]
    fn shipped_infantry_scenarios_have_no_problems() {
        let ds = DataSet::load(&data_dir()).unwrap();
        for id in ["m8b-dismounts", "m8b-ambush"] {
            let ed = ScenarioEditor::new(DataSet::load_scenario(&data_dir(), id).unwrap(), &ds);
            assert!(ed.problems(&ds).is_empty(), "{id}: {:?}", ed.problems(&ds));
        }
    }

    /// AIR rows (AS8): add an asset in service at the year, change its rows, validate, remove.
    #[test]
    fn air_assets_are_added_edited_and_removed() {
        let ds = DataSet::load(&data_dir()).unwrap();
        let mut def = DataSet::load_scenario(&data_dir(), "m1-move").unwrap();
        def.date = (1987, 6, 1);
        let mut ed = ScenarioEditor::new(def, &ds);
        ed.side = 0;
        assert_eq!(ed.field_value(Field::AirSel, &ds), "NONE");
        ed.act(EdAction::Step(Field::AirAdd, 1), &ds);
        let a = ed.def.sides[0].air_support[0].clone();
        assert!(ds.aircraft(&a.aircraft).unwrap().in_service.contains(1987));
        assert!(a.base[0] < 0.0, "Blue's aircraft come from beyond the west edge: {:?}", a.base);
        ed.act(EdAction::Step(Field::AirType, 1), &ds);
        ed.act(EdAction::Step(Field::AirCount, 1), &ds);
        ed.act(EdAction::Step(Field::AirSorties, 1), &ds);
        ed.act(EdAction::Step(Field::AirFrom, 1), &ds);
        ed.act(EdAction::Step(Field::AirResponse, -1), &ds);
        ed.act(EdAction::Step(Field::AirBase, 1), &ds);
        let b = &ed.def.sides[0].air_support[0];
        assert_ne!(b.aircraft, a.aircraft);
        assert_eq!((b.count, b.sorties, b.from_s), (3, 2, 300.0));
        assert!(b.response_s.is_some() && b.base[1] < 0.0, "{b:?}");
        assert_eq!(ed.field_value(Field::AirFrom, &ds), "H+5 MIN");
        assert_eq!(ed.field_value(Field::AirBase, &ds), "SOUTH OF THE MAP");
        assert!(ed.problems(&ds).iter().all(|p| !p.contains("AIR")), "{:?}", ed.problems(&ds));
        ed.act(EdAction::Step(Field::AirDel, 1), &ds);
        assert!(ed.def.sides[0].air_support.is_empty());
    }

    #[test]
    fn jammers_events_cargo_demolitions_and_ai_tasks_are_edited_and_saved() {
        let ds = DataSet::load(&data_dir()).unwrap();
        let def = DataSet::load_scenario(&data_dir(), "m1-move").unwrap();
        let mut ed = ScenarioEditor::new(def, &ds);
        // Jammer: placed, classed, scheduled; realism toggles.
        ed.side = 1;
        ed.place_jammer([4000.0, 4000.0], &ds, false);
        assert_eq!(ed.def.sides[1].jammers[0].callsign, "JAM 1");
        ed.act(EdAction::Step(Field::JamStart, 1), &ds);
        assert!(ed.def.sides[1].jammers[0].on_contact);
        ed.act(EdAction::Step(Field::JamStart, 1), &ds);
        assert_eq!(ed.def.sides[1].jammers[0].on_at_s, Some(300.0));
        ed.act(EdAction::Step(Field::JamStart, -1), &ds);
        ed.act(EdAction::Step(Field::JamStart, -1), &ds);
        assert_eq!(ed.value_comms(Field::JamStart, &ds), "FROM START");
        ed.act(EdAction::Step(Field::Fratricide, 1), &ds);
        assert!(ed.def.realism.fratricide && !ed.def.realism.position_lag);
        // Events: add, edit, remove.
        ed.side = 0;
        ed.act(EdAction::Step(Field::EvAdd, 1), &ds);
        ed.act(EdAction::Step(Field::EvTime, 1), &ds);
        ed.act(EdAction::Step(Field::EvKind, 1), &ds);
        assert_eq!(ed.def.logistics.len(), 1);
        assert_eq!(ed.def.logistics[0].at_s, 2100.0);
        assert!(matches!(ed.def.logistics[0].kind, sim_data::LogisticsKind::Refuel { .. }));
        ed.act(EdAction::Step(Field::EvAmount, -1), &ds);
        assert_eq!(ed.value_events(Field::EvAmount), "90 %");
        ed.act(EdAction::Step(Field::EvDel, 1), &ds);
        assert!(ed.def.logistics.is_empty());
        // Demolition and AI task.
        ed.place_demolition([1000.0, 1000.0]);
        ed.act(EdAction::Step(Field::DemTime, 1), &ds);
        assert_eq!(ed.def.sides[0].demolitions[0].at_s, Some(300.0));
        for _ in 0..3 {
            ed.act(EdAction::Step(Field::DemEnemy, -1), &ds);
        }
        assert_eq!(ed.def.sides[0].demolitions[0].enemy_within_m, None, "100 m steps down to none");
        ed.act(EdAction::Page(Page::Ai), &ds);
        ed.act(EdAction::Step(Field::AiAdd, 1), &ds);
        ed.act(EdAction::Step(Field::AiMission, -1), &ds);
        ed.act(EdAction::Step(Field::AiAxis, 1), &ds);
        ed.act(EdAction::Step(Field::AiPlatoons, 1), &ds);
        let ai = ed.def.sides[0].ai.as_ref().expect("a plan");
        assert!(matches!(ai.tasks[0].mission, sim_data::Mission::Attack { .. }));
        assert_eq!(ai.tasks[0].platoons.len(), 1);
        ed.act(EdAction::Step(Field::AiRelease, 1), &ds);
        ed.act(EdAction::Step(Field::AiLatest, 1), &ds);
        assert_eq!(ed.def.sides[0].ai.as_ref().unwrap().tasks[0].latest_s, Some(300.0));
        // Round trip through the file.
        let tmp = std::env::temp_dir().join(format!("tanks-scenedit-x-{}", std::process::id()));
        std::fs::create_dir_all(tmp.join("scenarios")).unwrap();
        ed.prepare_save();
        DataSet::save_scenario(&tmp, &ed.def).unwrap();
        let back = DataSet::load_scenario(&tmp, &ed.def.id).unwrap();
        assert_eq!(dump(&back), dump(&ed.def));
        std::fs::remove_dir_all(&tmp).ok();
    }

    /// F14 and E10: K places a weapon-locating radar in service at the side's year facing the
    /// objective, its rows change class and sector; F places a direction-finding station
    /// (a listening class, `DF` callsign); both pass the checks and survive a save.
    #[test]
    fn radars_and_direction_finders_are_placed_edited_and_saved() {
        let ds = DataSet::load(&data_dir()).unwrap();
        let def = DataSet::load_scenario(&data_dir(), "m1-move").unwrap();
        let year = def.date.0;
        let mut ed = ScenarioEditor::new(def, &ds);
        ed.side = 0;
        ed.place_radar([1000.0, 1000.0], &ds);
        let r = ed.def.sides[0].radars[0].clone();
        assert_eq!(r.callsign, "RADAR 1");
        assert!(ds.fires.radar(&r.radar).is_some_and(|d| d.in_service.contains(year)), "{r:?}");
        assert_eq!(r.facing_deg % 15.0, 0.0, "sector centre on the 15 deg steps");
        assert_eq!(ed.page, Page::Comms);
        ed.act(EdAction::Step(Field::RadFacing, 1), &ds);
        assert_eq!(ed.def.sides[0].radars[0].facing_deg, (r.facing_deg + 15.0) % 360.0);
        ed.act(EdAction::Step(Field::RadClass, 1), &ds);
        let other = &ed.def.sides[0].radars[0].radar;
        assert!(ds.fires.radar(other).is_some_and(|d| d.in_service.contains(year)));
        assert!(
            ed.value_comms(Field::RadFacing, &ds).starts_with(&format!("{:03.0} DEG", (r.facing_deg + 15.0) % 360.0))
        );
        // Direction finder: a listening class.
        ed.place_jammer([2000.0, 1000.0], &ds, true);
        let j = &ed.def.sides[0].jammers[0];
        assert_eq!(j.callsign, "DF 1");
        assert!(ds.comms.jammer(&j.class).is_some_and(|d| d.df.is_some() && d.in_service.contains(year)), "{j:?}");
        assert!(ed.problems(&ds).iter().all(|p| !p.contains("RADAR") && !p.contains("DF 1")), "{:?}", ed.problems(&ds));
        // Round trip through the file.
        let tmp = std::env::temp_dir().join(format!("tanks-scenedit-r-{}", std::process::id()));
        std::fs::create_dir_all(tmp.join("scenarios")).unwrap();
        ed.prepare_save();
        DataSet::save_scenario(&tmp, &ed.def).unwrap();
        let back = DataSet::load_scenario(&tmp, &ed.def.id).unwrap();
        assert_eq!(back.sides[0].radars, ed.def.sides[0].radars);
        assert_eq!(back.sides[0].jammers, ed.def.sides[0].jammers);
        std::fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn a_truck_gets_a_custom_cargo_and_a_battery_its_restock_loads() {
        let ds = DataSet::load(&data_dir()).unwrap();
        let def = DataSet::load_scenario(&data_dir(), "m8c-long-defence").unwrap();
        let mut ed = ScenarioEditor::new(def, &ds);
        let (s, u) = (0..ed.def.sides.len())
            .flat_map(|s| (0..ed.def.sides[s].units.len()).map(move |u| (s, u)))
            .find(|&(s, u)| ds.vehicle(&ed.def.sides[s].units[u].vehicle).is_some_and(|v| v.cargo.is_some()))
            .expect("the scenario has a truck");
        ed.sel = Some(Sel::Unit(s, u));
        ed.act(EdAction::Page(Page::Cargo), &ds);
        ed.act(EdAction::Step(Field::CgFill, 1), &ds);
        assert!(ed.def.sides[s].units[u].cargo.is_some());
        ed.act(EdAction::Step(Field::CgFuel, 1), &ds);
        ed.act(EdAction::Step(Field::CgRounds, 1), &ds);
        let c = ed.def.sides[s].units[u].cargo.as_ref().unwrap();
        assert!(c.rounds.iter().any(|r| r.1 >= 10), "{:?}", c.rounds);
        ed.act(EdAction::Step(Field::CgFill, 1), &ds);
        assert!(ed.def.sides[s].units[u].cargo.is_none(), "back to the type's default");
        ed.side = 0;
        ed.place_battery([3000.0, 2000.0], &ds);
        ed.act(EdAction::Step(Field::BatteryResupply, 1), &ds);
        ed.act(EdAction::Step(Field::BatteryResupply, 1), &ds);
        let k = ed.def.sides[0].fire_support.len() - 1;
        let stock = ds.fires.battery(&ed.def.sides[0].fire_support[k].battery).and_then(|b| b.resupply.as_ref());
        match stock {
            Some(r) => assert_eq!(ed.def.sides[0].fire_support[k].resupplies, Some(r.loads + 2)),
            None => assert_eq!(ed.def.sides[0].fire_support[k].resupplies, Some(2)),
        }
    }

    /// A scenario edited and saved by the editor loads back identically, and every shipped
    /// scenario survives an unedited save.
    #[test]
    fn saved_scenarios_load_back_identically() {
        let ds = DataSet::load(&data_dir()).unwrap();
        let tmp = std::env::temp_dir().join(format!("tanks-scenedit-{}", std::process::id()));
        std::fs::create_dir_all(tmp.join("scenarios")).unwrap();
        for id in DataSet::scenario_ids(&data_dir()) {
            let def = DataSet::load_scenario(&data_dir(), &id).unwrap();
            let mut ed = ScenarioEditor::new(def, &ds);
            ed.prepare_save();
            DataSet::save_scenario(&tmp, &ed.def).unwrap();
            let back = DataSet::load_scenario(&tmp, &ed.def.id).unwrap();
            assert_eq!(dump(&back), dump(&ed.def), "{id}");
        }
        let def = DataSet::load_scenario(&data_dir(), "m1-move").unwrap();
        let mut ed = ScenarioEditor::new(def, &ds);
        for (f, d) in [
            (Field::Preset, 1),
            (Field::WindFrom, 1),
            (Field::WindSpeed, 1),
            (Field::Latitude, -1),
            (Field::Moon, 1),
            (Field::Month, 1),
            (Field::Day, 1),
            (Field::Start, 1),
            (Field::TechYear, 1),
            (Field::Doctrine, 1),
        ] {
            ed.act(EdAction::Step(f, d), &ds);
        }
        ed.sel = Some(Sel::Unit(0, 0));
        ed.act(EdAction::Step(Field::Ammo, -3), &ds);
        ed.act(EdAction::Step(Field::Fuel, -1), &ds);
        ed.place_battery([3000.0, 2000.0], &ds);
        ed.act(EdAction::Step(Field::BatteryHe, -1), &ds);
        ed.act(EdAction::Step(Field::BatteryType, 1), &ds);
        ed.side = 1;
        ed.place_battery([5000.0, 6000.0], &ds);
        ed.act(EdAction::Step(Field::BatterySmoke, 1), &ds);
        assert_eq!(ed.def.sides[1].fire_support[0].callsign, "ARTY 2");
        ed.def.victory = None;
        for (f, d) in [
            (Field::VicOn, 1),
            (Field::VicTime, -1),
            (Field::VicObjective, 1),
            (Field::VicAttacker, 1),
            (Field::VicLoss, 1),
        ] {
            ed.act(EdAction::Step(f, d), &ds);
        }
        let v = ed.def.victory.as_ref().expect("victory on");
        assert_eq!((v.time_limit_s, v.attacker), (3300.0, 1));
        assert_eq!(v.destroyed_fraction, 0.75);
        assert!(ed.def.sides[0].fire_support[0].he_rounds.is_some());
        ed.prepare_save();
        DataSet::save_scenario(&tmp, &ed.def).unwrap();
        let back = DataSet::load_scenario(&tmp, &ed.def.id).unwrap();
        assert_eq!(dump(&back), dump(&ed.def));
        assert_ne!(back.weather, sim_data::WeatherDef::default());
        std::fs::remove_dir_all(&tmp).ok();
    }
}
