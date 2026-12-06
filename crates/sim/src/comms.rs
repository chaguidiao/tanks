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
    /// Not yet knocked out by fire (E9: a jammer located by direction finding can be silenced
    /// by an artillery mission).
    pub alive: bool,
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
                    alive: true,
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
        for j in self.jammers.iter().filter(|j| j.on && j.alive && j.side != side) {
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

impl Comms {
    /// Some station takes bearings (E9).
    pub fn has_df(&self, model: &CommsModel) -> bool {
        self.jammers.iter().any(|j| model.jammers[j.def].df.is_some())
    }

    /// Fixes on a transmission from `pos` by `emitter_side`'s enemies (E9): per side, the two of
    /// its listening direction finders in range and in radio line of sight whose bearings cross
    /// most squarely each take a bearing with their error, and the fix is where the two lines
    /// meet. One station alone gives only a line, no fix. Draws from `rng` only when a fix is made.
    /// `ready` says whether a side may fix this emitter again yet; each fix comes with the ticks
    /// until the next one (the slower station's `fix_interval_s`).
    pub fn df_fixes(
        &self,
        model: &CommsModel,
        g: &Ground,
        emitter_side: SideId,
        pos: Vec2,
        ready: impl Fn(SideId) -> bool,
        rng: &mut rand_chacha::ChaCha8Rng,
    ) -> Vec<(SideId, Vec2, u64)> {
        let mut out = Vec::new();
        let mut sides: Vec<SideId> = self.jammers.iter().map(|j| j.side).filter(|&s| s != emitter_side).collect();
        sides.sort();
        sides.dedup();
        for side in sides.into_iter().filter(|&s| ready(s)) {
            let hear: Vec<(&Jammer, f64, f64)> = self
                .jammers
                .iter()
                .filter(|j| j.side == side && j.on && j.alive)
                .filter_map(|j| {
                    let d = &model.jammers[j.def];
                    let df = d.df.as_ref()?;
                    let r = dist(j.pos, pos);
                    let heard = r <= df.range_m.get()
                        && r > 1.0
                        && terrain::los::sight(g, j.pos, d.mast_m.get(), pos, &[2.5]).any();
                    heard.then(|| (j, df.bearing_sigma_deg.get().to_radians(), df.fix_interval_s.get()))
                })
                .collect();
            let mut best: Option<(f64, usize, usize)> = None;
            for a in 0..hear.len() {
                for b in a + 1..hear.len() {
                    let ba = ai::drive::bearing(hear[a].0.pos, pos);
                    let bb = ai::drive::bearing(hear[b].0.pos, pos);
                    let cross = libm::sin(ai::drive::wrap(ba - bb)).abs();
                    if best.is_none_or(|(c, ..)| cross > c) {
                        best = Some((cross, a, b));
                    }
                }
            }
            let Some((cross, a, b)) = best else { continue };
            if cross < 0.17 {
                continue; // bearings within 10 deg of each other cross too shallowly to fix
            }
            let (ja, jb) = (hear[a], hear[b]);
            let ba = ai::drive::bearing(ja.0.pos, pos) + crate::picture::gauss(rng) * ja.1;
            let bb = ai::drive::bearing(jb.0.pos, pos) + crate::picture::gauss(rng) * jb.1;
            let (ua, ub) = ([libm::sin(ba), libm::cos(ba)], [libm::sin(bb), libm::cos(bb)]);
            let den = ua[0] * ub[1] - ua[1] * ub[0];
            if den.abs() < 1e-3 {
                continue;
            }
            let (dx, dy) = (jb.0.pos[0] - ja.0.pos[0], jb.0.pos[1] - ja.0.pos[1]);
            let t = (dx * ub[1] - dy * ub[0]) / den;
            if t <= 0.0 {
                continue;
            }
            let interval = (ja.2.max(jb.2) / crate::DT).ceil() as u64;
            out.push((side, [ja.0.pos[0] + ua[0] * t, ja.0.pos[1] + ua[1] * t], interval));
        }
        out
    }
}

/// A deterministic uniform draw from a key (code-word reception: control commands draw no
/// numbers from the streams, so a planning-phase word replays the same).
pub fn keyed_uniform(key: u64) -> f64 {
    (terrain::noise::hash_u64(key) >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
}
