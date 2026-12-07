//! Air assets in the scenario editor (`SideDef.air_support`, plan AIR-SUPPORT §8, TODO AS8): on
//! the FIRES page, under the batteries. Each asset is an aircraft type in service at the side's
//! year, the number of aircraft, sorties, the time it is available from, its response time and
//! its base beyond a map edge. Air defence vehicles and missile teams are ordinary units (UNITS
//! page).

use super::*;
use sim_data::AirAssign;

const FROM_STEP_S: f64 = 300.0;
const FROM_MAX_S: f64 = 4.0 * 3600.0;
const RESPONSE_STEP_S: f64 = 60.0;
const RESPONSE_MAX_S: f64 = 3600.0;
/// Base points beyond the map edge (m): jets start far out, helicopters near.
const JET_OUT_M: f64 = 9000.0;
const HELO_OUT_M: f64 = 3000.0;
const EDGES: [&str; 4] = ["WEST", "SOUTH", "EAST", "NORTH"];

impl ScenarioEditor {
    fn air_assets(&self) -> &[AirAssign] {
        &self.def.sides[self.side].air_support
    }

    /// The base point beyond `edge` (0 W, 1 S, 2 E, 3 N), level with the side's units.
    fn air_base(&self, edge: usize, helicopter: bool, size: [f64; 2]) -> [f64; 2] {
        let units = &self.def.sides[self.side].units;
        let n = units.len().max(1) as f64;
        let c = [
            units.iter().map(|u| u.position[0]).sum::<f64>() / n,
            units.iter().map(|u| u.position[1]).sum::<f64>() / n,
        ];
        let out = if helicopter { HELO_OUT_M } else { JET_OUT_M };
        match edge {
            0 => [-out, c[1]],
            1 => [c[0], -out],
            2 => [size[0] + out, c[1]],
            _ => [c[0], size[1] + out],
        }
    }

    /// The edge a base point lies beyond.
    fn base_edge(b: [f64; 2], size: [f64; 2]) -> usize {
        if b[0] < 0.0 {
            0
        } else if b[1] < 0.0 {
            1
        } else if b[0] > size[0] {
            2
        } else {
            3
        }
    }

    /// Step an air row. False if nothing changed.
    pub(super) fn step_air(&mut self, f: Field, dir: i8, ds: &DataSet, size: [f64; 2]) -> bool {
        let year = self.year();
        let n = self.air_assets().len();
        match f {
            Field::AirSel => {
                if n == 0 {
                    self.status = "NO AIR ASSET: ADD ONE".into();
                } else {
                    self.air_sel = (self.air_sel as i64 + i64::from(dir)).rem_euclid(n as i64) as usize;
                }
                return false;
            }
            Field::AirAdd => {
                let Some(a) = ds.aircraft.iter().find(|a| a.in_service.contains(year)) else {
                    self.status = format!("NO AIRCRAFT IN SERVICE IN {year}");
                    return false;
                };
                let heli = a.kind == sim_data::AirKind::Helicopter;
                let taken = |c: &str| self.def.sides.iter().flat_map(|s| &s.air_support).any(|x| x.callsign == c);
                let callsign = (1..).map(|n| format!("AIR {n}")).find(|c| !taken(c)).expect("a free callsign");
                let base = self.air_base(if self.side == 0 { 0 } else { 2 }, heli, size);
                let id = a.id.clone();
                let side = &mut self.def.sides[self.side];
                side.air_support.push(AirAssign {
                    callsign: callsign.clone(),
                    aircraft: id,
                    count: 2,
                    sorties: 1,
                    from_s: 0.0,
                    until_s: None,
                    response_s: None,
                    base: [base[0].round(), base[1].round()],
                    load: None,
                });
                self.air_sel = side.air_support.len() - 1;
                self.status = format!("ADDED {callsign}");
                return true;
            }
            Field::AirDel => {
                if self.air_sel >= n {
                    return false;
                }
                let a = self.def.sides[self.side].air_support.remove(self.air_sel);
                self.air_sel = self.air_sel.saturating_sub(1);
                self.status = format!("REMOVED {}", a.callsign);
                return true;
            }
            _ => {}
        }
        let k = self.air_sel;
        if k >= n {
            self.status = "NO AIR ASSET: ADD ONE".into();
            return false;
        }
        let list: Vec<&str> =
            ds.aircraft.iter().filter(|a| a.in_service.contains(year)).map(|a| a.id.as_str()).collect();
        let heli_of = |id: &str| ds.aircraft(id).is_some_and(|a| a.kind == sim_data::AirKind::Helicopter);
        let edge = Self::base_edge(self.air_assets()[k].base, size);
        let a = &mut self.def.sides[self.side].air_support[k];
        let d = f64::from(dir);
        match f {
            Field::AirType => {
                if list.is_empty() {
                    return false;
                }
                let was = heli_of(&a.aircraft);
                a.aircraft = list[cycle(&list, &a.aircraft.as_str(), dir)].to_owned();
                a.load = None;
                if heli_of(&a.aircraft) != was {
                    let heli = heli_of(&a.aircraft);
                    let b = self.air_base(edge, heli, size);
                    self.def.sides[self.side].air_support[k].base = [b[0].round(), b[1].round()];
                }
            }
            Field::AirCount => a.count = (a.count as i64 + i64::from(dir)).clamp(1, 4) as u32,
            Field::AirSorties => a.sorties = (a.sorties as i64 + i64::from(dir)).clamp(1, 4) as u32,
            Field::AirFrom => a.from_s = (a.from_s + d * FROM_STEP_S).clamp(0.0, FROM_MAX_S),
            Field::AirResponse => {
                let type_s = ds.aircraft(&a.aircraft).map_or(900.0, |x| x.flight.response_s.get());
                let v = (a.response_s.unwrap_or(type_s) + d * RESPONSE_STEP_S).clamp(RESPONSE_STEP_S, RESPONSE_MAX_S);
                a.response_s = ((v - type_s).abs() > 1.0).then_some(v);
            }
            Field::AirBase => {
                let heli = heli_of(&a.aircraft);
                let e = (edge as i64 + i64::from(dir)).rem_euclid(4) as usize;
                let b = self.air_base(e, heli, size);
                self.def.sides[self.side].air_support[k].base = [b[0].round(), b[1].round()];
            }
            _ => return false,
        }
        true
    }

    pub(super) fn value_air(&self, f: Field, ds: &DataSet, size: [f64; 2]) -> String {
        let n = self.air_assets().len();
        match f {
            Field::AirSel => {
                return match self.air_assets().get(self.air_sel) {
                    Some(a) => format!("{} ({} OF {n})", a.callsign, self.air_sel + 1),
                    None => "NONE".into(),
                };
            }
            Field::AirAdd | Field::AirDel => return String::new(),
            _ => {}
        }
        let Some(a) = self.air_assets().get(self.air_sel) else { return "-".into() };
        let def = ds.aircraft(&a.aircraft);
        match f {
            Field::AirType => def.map_or(a.aircraft.to_uppercase(), |d| d.name.clone()),
            Field::AirCount => a.count.to_string(),
            Field::AirSorties => a.sorties.to_string(),
            Field::AirFrom => {
                if a.from_s <= 0.0 {
                    "START".into()
                } else {
                    format!("H+{:.0} MIN", a.from_s / 60.0)
                }
            }
            Field::AirResponse => match (a.response_s, def) {
                (Some(s), _) => format!("{:.0} MIN", s / 60.0),
                (None, Some(d)) => format!("{:.0} MIN (TYPE DEFAULT)", d.flight.response_s.get() / 60.0),
                (None, None) => "-".into(),
            },
            Field::AirBase => format!("{} OF THE MAP", EDGES[Self::base_edge(a.base, size)]),
            _ => String::new(),
        }
    }
}
