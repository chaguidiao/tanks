//! Ground jammers (`SideDef.jammers`, M8e) and the realism options (`ScenarioDef.realism`,
//! M8e2) in the scenario editor. COMMS page: J places a jammer at the cursor.

use super::*;
use sim_data::{JammerAssign, RadarAssign};

/// Start times the START row offers after FROM START and ON CONTACT: every 5 min to an hour.
const START_STEP_S: f64 = 300.0;
const START_MAX_S: f64 = 3600.0;
/// Steps of the radar sector's centre (deg).
const FACING_STEP_DEG: f64 = 15.0;

impl ScenarioEditor {
    /// The selected jammer, if it belongs to the side being edited.
    pub(super) fn jammer_sel(&self) -> Option<usize> {
        match self.sel {
            Some(Sel::Jammer(s, k)) if s == self.side => Some(k),
            _ => None,
        }
    }

    /// The selected radar, if it belongs to the side being edited.
    pub(super) fn radar_sel(&self) -> Option<usize> {
        match self.sel {
            Some(Sel::Radar(s, k)) if s == self.side => Some(k),
            _ => None,
        }
    }

    /// K: a weapon-locating radar of the side at `at`, of the selected one's class, else the
    /// first in service at the side's year, facing the nearest enemy-side object or north.
    pub(super) fn place_radar(&mut self, at: [f64; 2], ds: &DataSet) {
        let year = self.year();
        let class = self
            .radar_sel()
            .map(|k| self.def.sides[self.side].radars[k].radar.clone())
            .or_else(|| ds.fires.radars.iter().find(|r| r.in_service.contains(year)).map(|r| r.id.clone()))
            .or_else(|| ds.fires.radars.first().map(|r| r.id.clone()));
        let Some(radar) = class else {
            self.status = "NO RADAR CLASSES IN DATA".into();
            return;
        };
        // Face the objective: counter-battery radars look toward the enemy's guns.
        let facing_deg = self.def.objectives.first().map_or(0.0, |o| {
            let (dx, dy) = (o.centre[0] - at[0], o.centre[1] - at[1]);
            (dx.atan2(dy).to_degrees().rem_euclid(360.0) / FACING_STEP_DEG).round() * FACING_STEP_DEG % 360.0
        });
        let taken = |c: &str| self.def.sides.iter().flat_map(|s| &s.radars).any(|r| r.callsign == c);
        let callsign = (1..).map(|n| format!("RADAR {n}")).find(|c| !taken(c)).expect("a free callsign");
        let side = &mut self.def.sides[self.side];
        side.radars.push(RadarAssign { radar, callsign: callsign.clone(), position: at, facing_deg });
        self.sel = Some(Sel::Radar(self.side, side.radars.len() - 1));
        self.page = Page::Comms;
        self.focus = 4;
        self.status = format!("PLACED {callsign}");
        self.unsaved = true;
    }

    /// J: a jammer of the side at `at`, of the selected one's class, else the first class in
    /// service at the side's year. F (`df_only`): a direction-finding station (class with a `df`
    /// block), else the same.
    pub(super) fn place_jammer(&mut self, at: [f64; 2], ds: &DataSet, df_only: bool) {
        let year = self.year();
        let wanted = |j: &sim_data::JammerDef| if df_only { j.df.is_some() } else { j.emits() };
        let selected = self
            .jammer_sel()
            .map(|k| self.def.sides[self.side].jammers[k].class.clone())
            .filter(|c| ds.comms.jammer(c).is_some_and(wanted));
        let class = selected
            .or_else(|| {
                ds.comms
                    .jammers
                    .iter()
                    .filter(|j| wanted(j))
                    .find(|j| j.in_service.contains(year))
                    .map(|j| j.id.clone())
            })
            .or_else(|| ds.comms.jammers.iter().find(|j| wanted(j)).map(|j| j.id.clone()))
            .or_else(|| ds.comms.jammers.first().map(|j| j.id.clone()));
        let Some(class) = class else {
            self.status = "NO JAMMER CLASSES IN DATA".into();
            return;
        };
        let taken = |c: &str| self.def.sides.iter().flat_map(|s| &s.jammers).any(|j| j.callsign == c);
        let prefix = if ds.comms.jammer(&class).is_some_and(|j| !j.emits()) { "DF" } else { "JAM" };
        let callsign = (1..).map(|n| format!("{prefix} {n}")).find(|c| !taken(c)).expect("a free callsign");
        let side = &mut self.def.sides[self.side];
        side.jammers.push(JammerAssign { class, callsign: callsign.clone(), at, on_at_s: None, on_contact: false });
        self.sel = Some(Sel::Jammer(self.side, side.jammers.len() - 1));
        self.page = Page::Comms;
        self.focus = 1;
        self.status = format!("PLACED {callsign}");
        self.unsaved = true;
    }

    /// Step a COMMS row. False if nothing changed.
    pub(super) fn step_comms(&mut self, f: Field, dir: i8, ds: &DataSet) -> bool {
        let s = self.side;
        match f {
            Field::Fratricide => {
                self.def.realism.fratricide = !self.def.realism.fratricide;
                return true;
            }
            Field::PosLag => {
                self.def.realism.position_lag = !self.def.realism.position_lag;
                return true;
            }
            Field::JamSel => {
                let n = self.def.sides[s].jammers.len();
                if n == 0 {
                    self.status = "NO JAMMER: J PLACES ONE AT THE CURSOR".into();
                    return false;
                }
                let k = self.jammer_sel().map_or(0, |k| (k as i64 + i64::from(dir)).rem_euclid(n as i64) as usize);
                self.sel = Some(Sel::Jammer(s, k));
                return false;
            }
            Field::RadSel => {
                let n = self.def.sides[s].radars.len();
                if n == 0 {
                    self.status = "NO RADAR: K PLACES ONE AT THE CURSOR".into();
                    return false;
                }
                let k = self.radar_sel().map_or(0, |k| (k as i64 + i64::from(dir)).rem_euclid(n as i64) as usize);
                self.sel = Some(Sel::Radar(s, k));
                return false;
            }
            Field::RadClass | Field::RadFacing => {
                let Some(k) = self.radar_sel() else {
                    self.status = "SELECT A RADAR FIRST".into();
                    return false;
                };
                let year = self.year();
                let r = &mut self.def.sides[s].radars[k];
                if f == Field::RadFacing {
                    r.facing_deg = (r.facing_deg + f64::from(dir) * FACING_STEP_DEG).rem_euclid(360.0);
                } else {
                    let list: Vec<&str> =
                        ds.fires.radars.iter().filter(|c| c.in_service.contains(year)).map(|c| c.id.as_str()).collect();
                    if list.is_empty() {
                        return false;
                    }
                    r.radar = list[cycle(&list, &r.radar.as_str(), dir)].to_owned();
                }
                return true;
            }
            _ => {}
        }
        let Some(k) = self.jammer_sel() else {
            self.status = "SELECT A JAMMER FIRST".into();
            return false;
        };
        let year = self.year();
        let j = &mut self.def.sides[s].jammers[k];
        match f {
            Field::JamClass => {
                let list: Vec<&str> =
                    ds.comms.jammers.iter().filter(|c| c.in_service.contains(year)).map(|c| c.id.as_str()).collect();
                if list.is_empty() {
                    return false;
                }
                j.class = list[cycle(&list, &j.class.as_str(), dir)].to_owned();
            }
            Field::JamStart => {
                // FROM START, ON CONTACT, then 5, 10 ... 60 min.
                let n = (START_MAX_S / START_STEP_S) as i64;
                let cur = match (j.on_at_s, j.on_contact) {
                    (Some(t), _) => 1 + (t / START_STEP_S).round() as i64,
                    (None, true) => 1,
                    (None, false) => 0,
                };
                let next = (cur + i64::from(dir)).rem_euclid(n + 2);
                (j.on_at_s, j.on_contact) = match next {
                    0 => (None, false),
                    1 => (None, true),
                    k => (Some((k - 1) as f64 * START_STEP_S), false),
                };
            }
            _ => return false,
        }
        true
    }

    pub(super) fn value_comms(&self, f: Field, ds: &DataSet) -> String {
        match f {
            Field::Fratricide => on_off(self.def.realism.fratricide),
            Field::PosLag => on_off(self.def.realism.position_lag),
            Field::JamSel => match self.jammer_sel() {
                Some(k) => self.def.sides[self.side].jammers[k].callsign.clone(),
                None => format!("{} OF THE SIDE", self.def.sides[self.side].jammers.len()),
            },
            Field::RadSel => match self.radar_sel() {
                Some(k) => self.def.sides[self.side].radars[k].callsign.clone(),
                None => format!("{} OF THE SIDE", self.def.sides[self.side].radars.len()),
            },
            Field::RadClass | Field::RadFacing => {
                let Some(k) = self.radar_sel() else { return "-".into() };
                let r = &self.def.sides[self.side].radars[k];
                if f == Field::RadFacing {
                    format!("{:03.0} DEG  {}", r.facing_deg, format::mils(r.facing_deg.to_radians()))
                } else {
                    ds.fires.radar(&r.radar).map_or(r.radar.to_uppercase(), |d| d.name.clone())
                }
            }
            _ => {
                let Some(k) = self.jammer_sel() else { return "-".into() };
                let j = &self.def.sides[self.side].jammers[k];
                match f {
                    Field::JamClass => ds.comms.jammer(&j.class).map_or(j.class.to_uppercase(), |d| d.name.clone()),
                    Field::JamStart => match (j.on_at_s, j.on_contact) {
                        (Some(t), _) => format!("AT +{:.0} MIN", t / 60.0),
                        (None, true) => "ON CONTACT".into(),
                        (None, false) => "FROM START".into(),
                    },
                    _ => String::new(),
                }
            }
        }
    }

    pub(super) fn lines_comms(&self, ds: &DataSet) -> Vec<(String, Rgba)> {
        let mut v: Vec<(String, Rgba)> = self
            .def
            .sides
            .iter()
            .map(|s| {
                let df = s.jammers.iter().filter(|j| ds.comms.jammer(&j.class).is_some_and(|d| !d.emits())).count();
                let text = format!("{}: {} JAMMER  {} DF  {} RADAR", s.name, s.jammers.len() - df, df, s.radars.len());
                (text, style::TEXT_DIM)
            })
            .collect();
        match self.jammer_sel().and_then(|k| ds.comms.jammer(&self.def.sides[self.side].jammers[k].class)) {
            Some(d) => {
                if d.emits() {
                    v.push((
                        format!(
                            "RADIUS {} (VS HOPPING X{:.1})   MAST {:.0} M",
                            format::distance(d.radius_m.get()),
                            d.vs_hopping.get(),
                            d.mast_m.get()
                        ),
                        style::TEXT_DIM,
                    ));
                }
                if let Some(df) = &d.df {
                    v.push((
                        format!(
                            "DF: BEARING {:.1} DEG (1 SIGMA), HEARS TO {}, FIX EVERY {:.0} S AT LEAST; TWO STATIONS CROSS",
                            df.bearing_sigma_deg.get(),
                            format::distance(df.range_m.get()),
                            df.fix_interval_s.get()
                        ),
                        style::TEXT_DIM,
                    ));
                }
            }
            None => v.push((
                "J PLACES A JAMMER, F A DIRECTION FINDER (TWO NEEDED FOR A FIX), K A RADAR".into(),
                style::TEXT_DIM,
            )),
        }
        if let Some(d) = self.radar_sel().and_then(|k| ds.fires.radar(&self.def.sides[self.side].radars[k].radar)) {
            v.push((
                format!(
                    "RADAR: LOCATES BATTERIES TO {}, SECTOR {:.0} DEG, ERROR {:.0} M PER KM, REPORT {:.0} S AFTER THE VOLLEY",
                    format::distance(d.max_range_m.get()),
                    d.sector_deg.get(),
                    d.error_m_per_km.get(),
                    d.process_s.get()
                ),
                style::TEXT_DIM,
            ));
        }
        let r = self.def.realism.names();
        v.push((
            format!("REALISM   {}", if r.is_empty() { "NONE".to_owned() } else { r.join(" · ") }),
            style::TEXT_DIM,
        ));
        v
    }

    /// Jammers on the map; the selected one shows its radius against a single-channel net.
    pub(super) fn draw_jammers(&self, f: &mut Frame, cam: &Camera, ds: &DataSet) {
        for (si, side) in self.def.sides.iter().enumerate() {
            let c = if si == 0 { style::FRIENDLY } else { style::HOSTILE };
            for (k, j) in side.jammers.iter().enumerate() {
                let sel = self.sel == Some(Sel::Jammer(si, k));
                let c = if sel { style::SELECT } else { c };
                let p = cam.to_screen(j.at);
                let listens = ds.comms.jammer(&j.class).is_some_and(|d| !d.emits());
                // Frame with a lightning bolt: electronic warfare; a listening station (direction
                // finder) has a bearing line instead, as it emits nothing.
                f.rect_lines(p[0] - 10.0, p[1] - 8.0, 20.0, 16.0, c);
                if listens {
                    f.line([p[0] - 6.0, p[1] + 6.0], [p[0] + 6.0, p[1] - 6.0], 1.5, c);
                    f.line([p[0] - 6.0, p[1] - 6.0], [p[0], p[1]], 1.0, c);
                } else {
                    f.line([p[0] + 3.0, p[1] - 7.0], [p[0] - 3.0, p[1] + 1.0], 1.5, c);
                    f.line([p[0] - 3.0, p[1] + 1.0], [p[0] + 3.0, p[1] - 1.0], 1.5, c);
                    f.line([p[0] + 3.0, p[1] - 1.0], [p[0] - 3.0, p[1] + 7.0], 1.5, c);
                }
                f.text(&j.callsign, p[0] + 14.0, p[1] - 6.0, style::FONT_L - 10, c);
                if sel && let Some(d) = ds.comms.jammer(&j.class) {
                    if d.emits() {
                        f.circle_lines(p, (d.radius_m.get() / cam.mpp) as f32, style::TEXT_DIM);
                    } else if let Some(df) = &d.df {
                        f.circle_lines(p, (df.range_m.get() / cam.mpp) as f32, style::TEXT_DIM);
                    }
                }
            }
            for (k, r) in side.radars.iter().enumerate() {
                let sel = self.sel == Some(Sel::Radar(si, k));
                let c = if sel { style::SELECT } else { c };
                let p = cam.to_screen(r.position);
                // A dish in a frame, and the sector's centre line; the selected one shows the
                // whole sector out to its range.
                f.rect_lines(p[0] - 10.0, p[1] - 8.0, 20.0, 16.0, c);
                f.circle_lines(p, 4.0, c);
                f.text(&r.callsign, p[0] + 14.0, p[1] - 6.0, style::FONT_L - 10, c);
                let Some(d) = ds.fires.radar(&r.radar) else { continue };
                let (len, half) = ((d.max_range_m.get() / cam.mpp) as f32, d.sector_deg.get() / 2.0);
                let edge = |deg: f64| {
                    let a = deg.to_radians();
                    [p[0] + len * a.sin() as f32, p[1] - len * a.cos() as f32]
                };
                if sel {
                    // The sector: both edges and the arc at the radar's range.
                    let dim = Rgba(c.0, c.1, c.2, 150);
                    f.line(p, edge(r.facing_deg - half), 1.5, dim);
                    f.line(p, edge(r.facing_deg + half), 1.5, dim);
                    const ARC_STEPS: usize = 24;
                    for i in 0..ARC_STEPS {
                        let a = r.facing_deg - half + 2.0 * half * i as f64 / ARC_STEPS as f64;
                        let b = r.facing_deg - half + 2.0 * half * (i + 1) as f64 / ARC_STEPS as f64;
                        f.line(edge(a), edge(b), 1.5, dim);
                    }
                }
                f.line(
                    p,
                    [
                        p[0] + 40.0 * r.facing_deg.to_radians().sin() as f32,
                        p[1] - 40.0 * r.facing_deg.to_radians().cos() as f32,
                    ],
                    1.5,
                    c,
                );
            }
        }
    }
}

fn on_off(b: bool) -> String {
    if b { "ON" } else { "OFF" }.into()
}
