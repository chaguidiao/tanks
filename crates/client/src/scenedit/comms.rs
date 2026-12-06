//! Ground jammers (`SideDef.jammers`, M8e) and the realism options (`ScenarioDef.realism`,
//! M8e2) in the scenario editor. COMMS page: J places a jammer at the cursor.

use super::*;
use sim_data::JammerAssign;

/// Start times the START row offers after FROM START and ON CONTACT: every 5 min to an hour.
const START_STEP_S: f64 = 300.0;
const START_MAX_S: f64 = 3600.0;

impl ScenarioEditor {
    /// The selected jammer, if it belongs to the side being edited.
    pub(super) fn jammer_sel(&self) -> Option<usize> {
        match self.sel {
            Some(Sel::Jammer(s, k)) if s == self.side => Some(k),
            _ => None,
        }
    }

    /// J: a jammer of the side at `at`, of the selected one's class, else the first class in
    /// service at the side's year.
    pub(super) fn place_jammer(&mut self, at: [f64; 2], ds: &DataSet) {
        let year = self.year();
        let class = self
            .jammer_sel()
            .map(|k| self.def.sides[self.side].jammers[k].class.clone())
            .or_else(|| ds.comms.jammers.iter().find(|j| j.in_service.contains(year)).map(|j| j.id.clone()))
            .or_else(|| ds.comms.jammers.first().map(|j| j.id.clone()));
        let Some(class) = class else {
            self.status = "NO JAMMER CLASSES IN DATA".into();
            return;
        };
        let taken = |c: &str| self.def.sides.iter().flat_map(|s| &s.jammers).any(|j| j.callsign == c);
        let callsign = (1..).map(|n| format!("JAM {n}")).find(|c| !taken(c)).expect("a free callsign");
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
        let counts: Vec<String> = self.def.sides.iter().map(|s| format!("{} {}", s.name, s.jammers.len())).collect();
        let mut v = vec![(format!("JAMMERS   {}", counts.join("   ")), style::TEXT_DIM)];
        match self.jammer_sel().and_then(|k| ds.comms.jammer(&self.def.sides[self.side].jammers[k].class)) {
            Some(d) => v.push((
                format!(
                    "RADIUS {} (VS HOPPING X{:.1})   MAST {:.0} M",
                    format::distance(d.radius_m.get()),
                    d.vs_hopping.get(),
                    d.mast_m.get()
                ),
                style::TEXT_DIM,
            )),
            None => v.push(("J PLACES A JAMMER AT THE CURSOR: IT JAMS THE ENEMY'S NETS".into(), style::TEXT_DIM)),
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
                // Frame with a lightning bolt: electronic warfare.
                f.rect_lines(p[0] - 10.0, p[1] - 8.0, 20.0, 16.0, c);
                f.line([p[0] + 3.0, p[1] - 7.0], [p[0] - 3.0, p[1] + 1.0], 1.5, c);
                f.line([p[0] - 3.0, p[1] + 1.0], [p[0] + 3.0, p[1] - 1.0], 1.5, c);
                f.line([p[0] + 3.0, p[1] - 1.0], [p[0] - 3.0, p[1] + 7.0], 1.5, c);
                f.text(&j.callsign, p[0] + 14.0, p[1] - 6.0, style::FONT_L - 10, c);
                if sel && let Some(d) = ds.comms.jammer(&j.class) {
                    f.circle_lines(p, (d.radius_m.get() / cam.mpp) as f32, style::TEXT_DIM);
                }
            }
        }
    }
}

fn on_off(b: bool) -> String {
    if b { "ON" } else { "OFF" }.into()
}
