//! After-action review (DESIGN.md §10.3): ground truth is allowed here. Truth snapshots are
//! recorded once per second during play; shots and reports come from events. The AAR shows a
//! timeline scrubber, every unit of every side, shot lines, the control measures each side had
//! drawn, and per-side statistics.
//!
//! The game is deterministic, so a saved replay (scenario + command log) records the same review
//! again by re-simulation (`Recorder::replay`, TODO J6): `--aar-replay <file>` opens it without
//! having played the battle in this session, and checks the final state hash on the way.

use std::collections::BTreeMap;

use sim::view::{Condition, EntityId, SideId};
use sim::{Event, Sim};

use crate::format;
use crate::render::{Frame, Input, Key, P2, Rgba};
use crate::style;
use crate::symbols;
use crate::view::Camera;

#[derive(Debug, Clone)]
pub struct UnitSnap {
    pub id: EntityId,
    pub side: SideId,
    pub pos: [f64; 2],
    pub heading: f64,
    pub condition: Condition,
    /// Squads: (men fit, establishment) and whether it rides in a carrier.
    pub squad: Option<((u8, u8), bool)>,
    /// A supply truck (M8c).
    pub supply: bool,
    /// An aircraft: (helicopter, over the battle) (plan AIR-SUPPORT §9).
    pub air: Option<(bool, bool)>,
}

#[derive(Debug, Clone)]
pub struct Frame1s {
    pub t: f64,
    pub units: Vec<UnitSnap>,
}

#[derive(Debug, Clone)]
pub struct Shot {
    pub t: f64,
    pub side: SideId,
    pub from: [f64; 2],
    pub to: [f64; 2],
    pub hit: bool,
}

/// An own vehicle hit by own fire (M8e2 fratricide): shown on the map, the timeline and the
/// side's statistics.
#[derive(Debug, Clone)]
pub struct FriendlyFire {
    pub t: f64,
    pub from: [f64; 2],
    pub to: [f64; 2],
}

#[derive(Debug, Clone, Default)]
pub struct SideStats {
    /// Own vehicles this side's crews hit by mistake.
    pub friendly_fire: u32,
    pub first_report_s: Option<f64>,
    pub rounds: u32,
    pub hits: u32,
    pub kills: u32,
    pub losses: u32,
    /// Small-arms and coax volleys (not counted as rounds).
    pub volleys: u32,
    /// Enemy men put out of action by this side, and own men lost (squads).
    pub men_hit: u32,
    pub men_lost: u32,
    /// Range band (500 m) → (shots, hits).
    pub by_range: BTreeMap<u32, (u32, u32)>,
}

#[derive(Default)]
pub struct Recorder {
    pub frames: Vec<Frame1s>,
    pub shots: Vec<Shot>,
    pub stats: Vec<SideStats>,
    pub callsigns: BTreeMap<EntityId, String>,
    /// Friendly-fire hits, in order.
    pub friendly_fire: Vec<FriendlyFire>,
    /// Code words sent: (time, side, name).
    pub code_words: Vec<(f64, SideId, String)>,
    /// Each side's control measures (phase lines, objectives, TRPs, battle positions) from their
    /// picture, recorded when they change: (time, side, graphics).
    pub graphics: Vec<(f64, SideId, Vec<sim::view::Graphic>)>,
    /// Side names (labels on the other sides' graphics).
    pub side_names: Vec<String>,
    /// Side of the shooter whose direct-fire round just destroyed a vehicle (`ShotResult`, which
    /// the sim emits immediately before the victim's `Hit`); consumed by that `Hit`.
    direct_killer: Option<usize>,
}

/// Which side gets the kill for a vehicle lost by `victim`. A direct-fire kill names its shooter
/// (none for a friendly kill). Without one (artillery, mines) the kill goes to the opponent, which
/// is only unambiguous in a two-sided scenario.
pub fn kill_credit(shooter: Option<usize>, victim: usize, n_sides: usize) -> Option<usize> {
    match shooter {
        Some(s) => (s != victim).then_some(s),
        None => (n_sides == 2).then(|| 1 - victim),
    }
}

impl Recorder {
    /// Record a battle again from its replay by re-simulating it on `sim`, a fresh `Sim` of the
    /// replay's scenario (TODO J6). Also says whether the final state hash matches the replay's:
    /// a mismatch means the build or the data no longer reproduce that battle.
    pub fn replay(replay: &sim::Replay, sim: &mut Sim) -> (Self, bool) {
        let mut rec = Self::default();
        replay.play(sim, |s, ev| rec.observe(s, ev));
        let same = sim.tick() == replay.final_tick && sim.state_hash() == replay.final_hash;
        (rec, same)
    }

    /// The graphics side `side` had at time `t`.
    pub fn graphics_at(&self, side: SideId, t: f64) -> &[sim::view::Graphic] {
        self.graphics.iter().rev().find(|g| g.1 == side && g.0 <= t).map_or(&[], |g| g.2.as_slice())
    }

    pub fn observe(&mut self, sim: &Sim, events: &[Event]) {
        let w = sim.truth();
        let n_sides = sim.side_names().len();
        if self.stats.len() != n_sides {
            self.stats = vec![SideStats::default(); n_sides];
        }
        let t = sim.time_s();
        let side_of = |id: EntityId| w.index_of(id).map(|k| w.side[k]);
        for e in events {
            match e {
                Event::Fired { unit, range_m, from, to, hit } => {
                    if let Some(s) = side_of(*unit) {
                        let st = &mut self.stats[s.0 as usize];
                        st.rounds += 1;
                        if *hit {
                            st.hits += 1;
                        }
                        let band = (*range_m / 500.0) as u32;
                        let b = st.by_range.entry(band).or_default();
                        b.0 += 1;
                        if *hit {
                            b.1 += 1;
                        }
                        self.shots.push(Shot { t, side: s, from: *from, to: *to, hit: *hit });
                    }
                }
                Event::ShotResult { unit, kill: Some(sim::KillKind::Catastrophic), .. } => {
                    self.direct_killer = side_of(*unit).map(|s| s.0 as usize);
                }
                Event::Hit { unit, kill: Some(sim::KillKind::Catastrophic), .. } => {
                    let shooter = self.direct_killer.take();
                    if let Some(s) = side_of(*unit) {
                        self.stats[s.0 as usize].losses += 1;
                        if let Some(k) = kill_credit(shooter, s.0 as usize, n_sides) {
                            self.stats[k].kills += 1;
                        }
                    }
                }
                Event::Volley { unit, from, to, casualties } => {
                    if let Some(s) = side_of(*unit) {
                        self.stats[s.0 as usize].volleys += 1;
                        self.shots.push(Shot { t, side: s, from: *from, to: *to, hit: *casualties > 0 });
                    }
                }
                Event::Casualties { unit, by, lost, .. } => {
                    if let Some(s) = side_of(*unit) {
                        self.stats[s.0 as usize].men_lost += *lost as u32;
                        let shooter = by.and_then(side_of).map(|x| x.0 as usize);
                        if let Some(k) = kill_credit(shooter, s.0 as usize, n_sides) {
                            self.stats[k].men_hit += *lost as u32;
                        }
                    }
                }
                Event::Fratricide { side, shooter, victim } => {
                    if let Some(st) = self.stats.get_mut(side.0 as usize) {
                        st.friendly_fire += 1;
                    }
                    let pos = |id: EntityId| w.index_of(id).map(|k| w.transform[k].pos);
                    if let (Some(from), Some(to)) = (pos(*shooter), pos(*victim)) {
                        self.friendly_fire.push(FriendlyFire { t, from, to });
                    }
                }
                Event::FiresFratricide { side, battery, victim, .. } => {
                    // Own artillery on own units (E10): from the battery to the victim.
                    if let Some(st) = self.stats.get_mut(side.0 as usize) {
                        st.friendly_fire += 1;
                    }
                    let from = sim.perceived(*side).fire_support.iter().find(|b| b.id == *battery).map(|b| b.pos);
                    let to = w.index_of(*victim).map(|k| w.transform[k].pos);
                    if let (Some(from), Some(to)) = (from, to) {
                        self.friendly_fire.push(FriendlyFire { t, from, to });
                    }
                }
                Event::SpotReport { side, .. } => {
                    let st = &mut self.stats[side.0 as usize];
                    st.first_report_s.get_or_insert(t);
                }
                Event::CodeWordSent { side, word } => {
                    let name = sim.doctrine(*side).and_then(|d| d.code_words.get(*word as usize).cloned());
                    self.code_words.push((t, *side, name.unwrap_or_else(|| format!("WORD {}", word + 1))));
                }
                _ => {}
            }
        }
        if sim.tick().is_multiple_of(sim::TICK_HZ as u64) {
            if self.callsigns.is_empty() {
                for k in 0..w.len() {
                    self.callsigns.insert(w.id[k], w.callsign[k].clone());
                }
                self.side_names = sim.side_names().to_vec();
            }
            for si in 0..n_sides {
                let side = SideId(si as u8);
                let now = &sim.perceived(side).graphics;
                let last = self.graphics.iter().rev().find(|g| g.1 == side).map(|g| &g.2);
                if last.map_or(!now.is_empty(), |l| l != now) {
                    self.graphics.push((t, side, now.clone()));
                }
            }
            self.frames.push(Frame1s {
                t,
                units: (0..w.len())
                    .map(|k| UnitSnap {
                        id: w.id[k],
                        side: w.side[k],
                        pos: w.transform[k].pos,
                        heading: w.transform[k].heading,
                        condition: w.condition[k],
                        squad: w.squad[k].as_ref().map(|s| ((s.strength, s.men), s.mounted_in.is_some())),
                        supply: w.cargo[k].is_some(),
                        air: w.air[k].as_ref().map(|s| (!s.fixed_wing, s.active)),
                    })
                    .collect(),
            });
        }
    }
}

pub struct AarView {
    pub index: usize,
    pub playing: bool,
    acc: f32,
    /// Where the review comes from when it is not this session's play: a re-simulated replay
    /// and whether it reproduced the recorded end state.
    pub source: Option<String>,
}

impl AarView {
    pub fn new(rec: &Recorder) -> Self {
        Self { index: rec.frames.len().saturating_sub(1), playing: false, acc: 0.0, source: None }
    }

    fn bar(screen: P2) -> (f32, f32, f32) {
        (40.0, screen[0] - 380.0, screen[1] - 70.0)
    }

    pub fn update(&mut self, inp: &Input, rec: &Recorder) {
        let n = rec.frames.len();
        if n == 0 {
            return;
        }
        if inp.hit(Key::Space) {
            self.playing = !self.playing;
        }
        if inp.hit(Key::Left) {
            self.index = self.index.saturating_sub(10);
        }
        if inp.hit(Key::Right) {
            self.index = (self.index + 10).min(n - 1);
        }
        let (x0, x1, y) = Self::bar(inp.screen);
        if inp.left_down
            && inp.mouse[1] > y - 12.0
            && inp.mouse[1] < y + 12.0
            && inp.mouse[0] >= x0
            && inp.mouse[0] <= x1
        {
            let f = (inp.mouse[0] - x0) / (x1 - x0);
            self.index = ((f * (n - 1) as f32).round() as usize).min(n - 1);
        }
        if self.playing {
            self.acc += inp.frame_time * 10.0; // ×10 playback
            while self.acc >= 1.0 {
                self.acc -= 1.0;
                if self.index + 1 < n {
                    self.index += 1;
                } else {
                    self.playing = false;
                }
            }
        }
    }

    pub fn draw_world(&self, f: &mut Frame, cam: &Camera, rec: &Recorder) {
        let Some(fr) = rec.frames.get(self.index) else { return };
        // Control measures as each side had them then; the other sides' carry their side's name.
        for (si, name) in rec.side_names.iter().enumerate() {
            for g in rec.graphics_at(SideId(si as u8), fr.t) {
                if si == 0 {
                    symbols::graphic(f, cam, g, false);
                } else {
                    let g = sim::view::Graphic { label: format!("{name} {}", g.label), ..g.clone() };
                    symbols::graphic(f, cam, &g, false);
                }
            }
        }
        for s in rec.shots.iter().filter(|s| s.t <= fr.t && fr.t - s.t < 6.0) {
            let a = (255.0 * (1.0 - (fr.t - s.t) / 6.0)) as u8;
            let c = if s.side.0 == 0 { Rgba(150, 210, 240, a) } else { Rgba(240, 140, 120, a) };
            f.line(cam.to_screen(s.from), cam.to_screen(s.to), 1.2, c);
            if s.hit {
                f.circle(cam.to_screen(s.to), 3.0, Rgba(250, 230, 160, a));
            }
        }
        // Friendly fire stays marked for half a minute: a ring on the victim, a dashed line from the
        // shooter, and the words (colour is not the only cue).
        for ff in rec.friendly_fire.iter().filter(|x| x.t <= fr.t && fr.t - x.t < 30.0) {
            let (a, b) = (cam.to_screen(ff.from), cam.to_screen(ff.to));
            let n = 8;
            for k in 0..n {
                if k % 2 == 0 {
                    let (p0, p1) = (k as f32 / n as f32, (k + 1) as f32 / n as f32);
                    let lerp = |t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                    f.line(lerp(p0), lerp(p1), 2.0, style::AMBER);
                }
            }
            f.circle_lines(b, 12.0, style::AMBER);
            f.text("FRIENDLY FIRE", b[0] + 14.0, b[1] + 8.0, style::FONT, style::AMBER);
        }
        for u in &fr.units {
            let p = cam.to_screen(u.pos);
            match (u.side.0 == 0, u.squad) {
                (_, Some((_, true))) => continue,             // riding in its carrier
                _ if u.air.is_some_and(|a| !a.1) => continue, // off the map
                (friendly, _) if u.air.is_some() => {
                    let heli = u.air.is_some_and(|a| a.0);
                    symbols::aircraft(f, p, if friendly { style::FRIENDLY } else { style::HOSTILE }, friendly, heli)
                }
                (true, Some(_)) => symbols::friendly_infantry(f, p, style::FRIENDLY, symbols::SQUAD_SCALE),
                (false, Some(_)) => symbols::hostile_infantry(f, p, style::HOSTILE, symbols::SQUAD_SCALE),
                (true, None) if u.supply => symbols::friendly_supply(f, p, style::FRIENDLY),
                (false, None) if u.supply => symbols::hostile_supply(f, p, style::HOSTILE),
                (true, None) => symbols::friendly_armour(f, p, style::FRIENDLY),
                (false, None) => symbols::hostile_armour(f, p, style::HOSTILE),
            }
            match u.condition {
                Condition::Destroyed => symbols::destroyed(f, p, Rgba(220, 210, 190, 255)),
                Condition::MobilityKill | Condition::FirepowerKill => symbols::damaged(f, p, style::AMBER),
                Condition::Operational => symbols::heading_staff(f, p, u.heading, 8.0, Rgba(200, 200, 200, 160)),
            }
            if let Some(cs) = rec.callsigns.get(&u.id) {
                let cs = match u.squad {
                    Some(((n, of), _)) => format!("{cs} {n}/{of}"),
                    None => cs.clone(),
                };
                f.text(
                    &cs,
                    p[0] + 16.0,
                    p[1] - 5.0,
                    style::FONT,
                    if u.side.0 == 0 { style::FRIENDLY } else { style::HOSTILE },
                );
            }
        }
    }

    pub fn draw_ui(&self, f: &mut Frame, screen: P2, rec: &Recorder, names: &[String], start_clock: f64) {
        let n = rec.frames.len();
        let (x0, x1, y) = Self::bar(screen);
        f.rect(x0 - 10.0, y - 22.0, x1 - x0 + 20.0, 44.0, style::PANEL);
        f.line([x0, y], [x1, y], 2.0, style::TEXT_DIM);
        if n > 1 {
            let x = x0 + (x1 - x0) * self.index as f32 / (n - 1) as f32;
            f.rect(x - 3.0, y - 9.0, 6.0, 18.0, style::AMBER);
            // Kill ticks on the timeline.
            let tmax = rec.frames[n - 1].t.max(1.0);
            for s in rec.shots.iter().filter(|s| s.hit) {
                let xs = x0 + (x1 - x0) * (s.t / tmax) as f32;
                f.line(
                    [xs, y + 4.0],
                    [xs, y + 10.0],
                    1.0,
                    if s.side.0 == 0 { style::FRIENDLY } else { style::HOSTILE },
                );
            }
            for ff in &rec.friendly_fire {
                let xs = x0 + (x1 - x0) * (ff.t / tmax) as f32;
                f.line([xs, y + 4.0], [xs, y + 14.0], 2.0, style::AMBER);
                f.text("FF", xs + 3.0, y + 12.0, style::FONT, style::AMBER);
            }
            // Code words above the line (FM 6-0 execution by code word).
            for (t, side, name) in &rec.code_words {
                let xs = x0 + (x1 - x0) * (*t / tmax) as f32;
                let c = if side.0 == 0 { style::AMBER } else { style::HOSTILE };
                f.line([xs, y - 4.0], [xs, y - 12.0], 1.5, c);
                // Say what the mark is and whose (playtest 2026-12-09: a bare red COBRA).
                let who = names.get(side.0 as usize).map_or(String::new(), |n| format!(" ({n})"));
                f.text(&format!("CODE WORD {name}{who}"), xs + 3.0, y - 20.0, style::FONT, c);
            }
        }
        let t = rec.frames.get(self.index).map_or(0.0, |f| f.t);
        let head = format!(
            "AFTER-ACTION REVIEW  {}  (H+{:.0}:{:02.0})  {}   SPACE PLAY  LEFT/RIGHT 10 S  DRAG TIMELINE  CTRL+R SAVE REPLAY  F8 EXIT",
            format::clock(start_clock + t),
            (t / 60.0).floor(),
            t % 60.0,
            if self.playing { "PLAYING X10" } else { "" }
        );
        f.text(&head, 10.0, crate::hud::TOP_H + 8.0, style::FONT_L - 6, style::AMBER);
        if let Some(src) = &self.source {
            f.text(src, 10.0, crate::hud::TOP_H + 30.0, style::FONT, style::TEXT);
        }
        // Statistics panel.
        let (px, py, pw) = (screen[0] - 330.0, crate::hud::TOP_H + 36.0, 320.0);
        let mut lines: Vec<(String, Rgba)> = Vec::new();
        for (i, s) in rec.stats.iter().enumerate() {
            let c = if i == 0 { style::FRIENDLY } else { style::HOSTILE };
            lines.push((names.get(i).cloned().unwrap_or_default(), c));
            lines.push((
                format!("  FIRST CONTACT REPORT  {}", s.first_report_s.map_or("-".into(), |t| format!("H+{:.0} S", t))),
                style::TEXT,
            ));
            lines.push((
                format!("  ROUNDS {}  HITS {}  KILLS {}  LOSSES {}", s.rounds, s.hits, s.kills, s.losses),
                style::TEXT,
            ));
            if s.friendly_fire > 0 {
                lines.push((format!("  FRIENDLY FIRE HITS {}", s.friendly_fire), style::AMBER));
            }
            if s.volleys > 0 || s.men_lost > 0 || s.men_hit > 0 {
                lines.push((format!("  MG/SMALL ARMS VOLLEYS {}", s.volleys), style::TEXT));
                lines.push((format!("  MEN HIT {}  MEN LOST {}", s.men_hit, s.men_lost), style::TEXT));
            }
            let bands: Vec<String> = s
                .by_range
                .iter()
                .map(|(b, (sh, h))| format!("{:.1}KM {}/{}", (*b as f64 + 0.5) * 0.5, h, sh))
                .collect();
            if !bands.is_empty() {
                // HITS/SHOTS per band, three to a row: the panel is narrow.
                lines.push(("  HITS BY RANGE".into(), style::TEXT_DIM));
                for row in bands.chunks(3) {
                    lines.push((format!("  {}", row.join("  ")), style::TEXT_DIM));
                }
            }
        }
        let ph = lines.len() as f32 * 18.0 + 16.0;
        f.rect(px, py, pw, ph, style::PANEL);
        f.rect_lines(px, py, pw, ph, style::PANEL_EDGE);
        for (k, (l, c)) in lines.iter().enumerate() {
            f.text(l, px + 8.0, py + 8.0 + k as f32 * 18.0, style::FONT_L - 9, *c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_fire_kills_go_to_the_shooters_side() {
        // Three sides: side 2 kills a side 0 vehicle; the old (victim + 1) rule credited side 1.
        assert_eq!(kill_credit(Some(2), 0, 3), Some(2));
        assert_eq!(kill_credit(Some(1), 0, 2), Some(1));
    }

    #[test]
    fn friendly_fire_credits_nobody() {
        assert_eq!(kill_credit(Some(1), 1, 2), None);
    }

    #[test]
    fn indirect_kills_go_to_the_opponent_only_when_there_is_one() {
        assert_eq!(kill_credit(None, 0, 2), Some(1));
        assert_eq!(kill_credit(None, 1, 2), Some(0));
        assert_eq!(kill_credit(None, 0, 3), None, "ambiguous with three sides");
    }
}
