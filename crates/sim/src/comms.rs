//! Enemy jamming of the company net (plan M8E-RECON-COMMS §3, TODO E3).
//!
//! FM 24-33 (1990) and FM 6-02.53 (2009): a jammer denies a net where its power at the receiver
//! beats the signal; terrain between the jammer's antenna and the radio masks it, and frequency
//! hopping spreads the signal so a barrage jammer needs to be much closer. Modelled as a failure
//! chance per transmission that falls linearly from `max_fail` at the jammer to zero at its
//! effective radius (the class's radius times the victim radio's `jam_factor`, times the
//! jammer's `vs_hopping` against hopping radios), and zero where the terrain hides the mast. A
//! failed transmission is repeated after `repeat_s` ("SAY AGAIN", FM 6-02.53 net discipline).
//! Draws come from the `comms` stream, and only where the chance is above zero, so a scenario
//! without jammers draws nothing new.

use ai::picture::SideId;
use sim_data::{CommsModel, JammerAssign};
use terrain::ground::Ground;

use crate::{Vec2, dist};

#[derive(Debug, Clone)]
pub struct Jammer {
    pub side: SideId,
    pub callsign: String,
    /// Index into `CommsModel::jammers`.
    pub def: usize,
    pub pos: Vec2,
    pub on: bool,
    pub on_at_s: Option<f64>,
    pub on_contact: bool,
}

/// Per side: the radio's jam factor and whether it hops.
#[derive(Debug, Clone, Copy)]
pub struct Net {
    pub jam_factor: f64,
    pub hopping: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Comms {
    pub jammers: Vec<Jammer>,
    pub nets: Vec<Net>,
}

impl Comms {
    pub fn new(model: &CommsModel, sides: &[(Vec<String>, i32, Vec<JammerAssign>)]) -> Result<Self, String> {
        let mut c = Comms::default();
        for (si, (radios, year, jammers)) in sides.iter().enumerate() {
            let r = model.radio_for(radios, *year);
            c.nets.push(Net {
                jam_factor: r.map_or(1.0, |r| r.jam_factor.get()),
                hopping: r.is_some_and(|r| r.frequency_hopping),
            });
            for j in jammers {
                let def = model
                    .jammers
                    .iter()
                    .position(|d| d.id == j.class)
                    .ok_or_else(|| format!("{}: unknown jammer class '{}'", j.callsign, j.class))?;
                if !model.jammers[def].in_service.contains(*year) {
                    return Err(format!("{}: {} is not in service in {year}", j.callsign, model.jammers[def].name));
                }
                c.jammers.push(Jammer {
                    side: SideId(si as u8),
                    callsign: j.callsign.clone(),
                    def,
                    pos: j.at,
                    on: j.on_at_s.is_none() && !j.on_contact,
                    on_at_s: j.on_at_s,
                    on_contact: j.on_contact,
                });
            }
        }
        Ok(c)
    }

    pub fn any_on(&self) -> bool {
        self.jammers.iter().any(|j| j.on)
    }

    /// Switch jammers on at their time or at the side's first contact.
    pub fn switch(&mut self, time_s: f64, has_contact: impl Fn(SideId) -> bool) -> bool {
        let mut changed = false;
        for j in self.jammers.iter_mut().filter(|j| !j.on) {
            if j.on_at_s.is_some_and(|t| time_s >= t) || (j.on_contact && has_contact(j.side)) {
                j.on = true;
                changed = true;
            }
        }
        changed
    }

    /// Chance a transmission to or from a radio of `side` at `pos` fails, and the position of
    /// the jammer that does most of it.
    pub fn fail_p(&self, model: &CommsModel, g: &Ground, side: SideId, pos: Vec2) -> (f64, Option<Vec2>) {
        let net = self.nets.get(side.0 as usize).copied().unwrap_or(Net { jam_factor: 1.0, hopping: false });
        let mut best = (0.0, None);
        for j in self.jammers.iter().filter(|j| j.on && j.side != side) {
            let d = &model.jammers[j.def];
            let hop = if net.hopping { d.vs_hopping.get() } else { 1.0 };
            let radius = d.radius_m.get() * net.jam_factor * hop;
            let r = dist(j.pos, pos);
            if r >= radius {
                continue;
            }
            // Terrain masks the jamming; vegetation does not.
            if !terrain::los::sight(g, j.pos, d.mast_m.get(), pos, &[2.5]).any() {
                continue;
            }
            let p = model.max_fail.get() * (1.0 - r / radius);
            if p > best.0 {
                best = (p, Some(j.pos));
            }
        }
        best
    }
}

/// A deterministic uniform draw from a key (code-word reception: control commands draw no
/// numbers from the streams, so a planning-phase word replays the same).
pub fn keyed_uniform(key: u64) -> f64 {
    (terrain::noise::hash_u64(key) >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
}
