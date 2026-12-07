//! Weather changing during the scenario (TODO J11): the schedule rows on the TIME/WX page
//! (`WeatherDef.changes`). Each change switches the preset, and the wind if set, at its time.

use super::*;
use sim_data::WeatherChangeDef;

/// Change time step and limit (s).
const WX_STEP_S: f64 = 900.0;
const WX_MAX_S: f64 = 12.0 * 3600.0;

impl ScenarioEditor {
    fn wx_change(&self) -> Option<&WeatherChangeDef> {
        self.def.weather.changes.get(self.wx_sel)
    }

    /// Keep the schedule in time order, the selection on the same change.
    fn wx_sort(&mut self) {
        let Some(cur) = self.wx_change().cloned() else { return };
        self.def.weather.changes.sort_by(|a, b| a.at_s.total_cmp(&b.at_s));
        self.wx_sel = self.def.weather.changes.iter().position(|c| *c == cur).unwrap_or(0);
    }

    pub(super) fn step_wx(&mut self, f: Field, dir: i8, ds: &DataSet) -> bool {
        let d = f64::from(dir);
        match f {
            Field::WxSel => {
                let n = self.def.weather.changes.len();
                if n == 0 {
                    self.status = "NO CHANGE: ADD ONE".into();
                    return false;
                }
                self.wx_sel = (self.wx_sel as i64 + i64::from(dir)).rem_euclid(n as i64) as usize;
                return false;
            }
            Field::WxAdd => {
                let last = self.def.weather.changes.last().map_or(0.0, |c| c.at_s);
                let base =
                    self.def.weather.changes.last().map_or(self.def.weather.preset.clone(), |c| c.preset.clone());
                let list: Vec<&str> = ds.weather.presets.iter().map(|p| p.id.as_str()).collect();
                let preset = list.iter().find(|p| **p != base).map_or(base.clone(), |p| (*p).to_owned());
                self.def.weather.changes.push(WeatherChangeDef {
                    at_s: (last + 1800.0).min(WX_MAX_S),
                    preset,
                    wind_from_deg: None,
                    wind_speed_mps: None,
                });
                self.wx_sel = self.def.weather.changes.len() - 1;
                self.status = "WEATHER CHANGE ADDED".into();
                return true;
            }
            Field::WxDel => {
                if self.wx_sel >= self.def.weather.changes.len() {
                    return false;
                }
                self.def.weather.changes.remove(self.wx_sel);
                self.wx_sel = self.wx_sel.saturating_sub(1);
                self.status = "WEATHER CHANGE REMOVED".into();
                return true;
            }
            _ => {}
        }
        let list: Vec<String> = ds.weather.presets.iter().map(|p| p.id.clone()).collect();
        let Some(c) = self.def.weather.changes.get_mut(self.wx_sel) else {
            self.status = "ADD A CHANGE FIRST".into();
            return false;
        };
        match f {
            Field::WxTime => c.at_s = (c.at_s + WX_STEP_S * d).clamp(0.0, WX_MAX_S),
            Field::WxPreset => {
                let l: Vec<&str> = list.iter().map(String::as_str).collect();
                if l.is_empty() {
                    return false;
                }
                c.preset = l[cycle(&l, &c.preset.as_str(), dir)].to_owned();
            }
            // Wind rows: "SAME" (none), then 15° / 1 m/s steps.
            Field::WxWindFrom => {
                c.wind_from_deg = match c.wind_from_deg {
                    None => Some(if dir > 0 { 0.0 } else { 345.0 }),
                    Some(w) if (dir > 0 && w >= 345.0) || (dir < 0 && w <= 0.0) => None,
                    Some(w) => Some(w + 15.0 * d),
                }
            }
            Field::WxWindSpeed => {
                c.wind_speed_mps = match c.wind_speed_mps {
                    None if dir > 0 => Some(0.0),
                    None => Some(WIND_MAX_MPS),
                    Some(w) if dir < 0 && w <= 0.0 => None,
                    Some(w) if dir > 0 && w >= WIND_MAX_MPS => None,
                    Some(w) => Some((w + d).clamp(0.0, WIND_MAX_MPS)),
                }
            }
            _ => return false,
        }
        if f == Field::WxTime {
            self.wx_sort();
        }
        true
    }

    pub(super) fn value_wx(&self, f: Field, ds: &DataSet) -> String {
        match f {
            Field::WxSel => format!(
                "{} OF {}",
                if self.def.weather.changes.is_empty() { 0 } else { self.wx_sel + 1 },
                self.def.weather.changes.len()
            ),
            Field::WxAdd | Field::WxDel => String::new(),
            _ => {
                let Some(c) = self.wx_change() else { return "-".into() };
                match f {
                    Field::WxTime => format::clock(f64::from(self.def.start_time_s) + c.at_s),
                    Field::WxPreset => {
                        ds.weather.preset(&c.preset).map_or(c.preset.to_uppercase(), |p| p.name.to_uppercase())
                    }
                    Field::WxWindFrom => c.wind_from_deg.map_or("SAME".into(), |w| format!("{} {w:03.0}°", compass(w))),
                    Field::WxWindSpeed => c.wind_speed_mps.map_or("SAME".into(), |w| format!("{w:.0} M/S")),
                    _ => String::new(),
                }
            }
        }
    }

    /// The schedule under the rows: up to four changes in time order.
    pub(super) fn lines_wx(&self, ds: &DataSet) -> Vec<(String, Rgba)> {
        let ch = &self.def.weather.changes;
        if ch.is_empty() {
            return vec![("NO WEATHER CHANGES: THE WEATHER HOLDS".into(), style::TEXT_DIM)];
        }
        let mut v = vec![(format!("WEATHER CHANGES {}", ch.len()), style::TEXT_DIM)];
        for (k, c) in ch.iter().enumerate().take(4) {
            let name = ds.weather.preset(&c.preset).map_or(c.preset.to_uppercase(), |p| p.name.to_uppercase());
            let vis = ds
                .weather
                .preset(&c.preset)
                .map_or(String::new(), |p| format!(" VIS {}", format::distance(p.visibility_m.get())));
            let mark = if k == self.wx_sel { ">" } else { " " };
            v.push((
                format!("{mark} {} {name}{vis}", format::clock(f64::from(self.def.start_time_s) + c.at_s)),
                style::TEXT_DIM,
            ));
        }
        v
    }
}
