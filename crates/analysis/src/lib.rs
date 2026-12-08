//! Battle runs without rendering, and their statistics (plan QB-QUICK-BATTLE-WORKSHOP §4):
//! `tanks-headless run --summary`, `tanks-headless battle` and the client's RUN BATCH share
//! this code, so the numbers are the same wherever they are produced. Results read ground truth
//! after the battle, which is allowed here as in the AAR (CLAUDE.md rule 3).

pub mod duel;

use std::sync::Arc;

use sim::view::Condition;
use sim::{Event, Sim};
use sim_data::{DataSet, ScenarioDef};
use terrain::bake::BakedMap;

/// Losses and fire of one vehicle type on one side.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TypeStats {
    /// Vehicle id (a configured vehicle keeps its `<base>~<config>` id).
    pub vehicle: String,
    pub name: String,
    pub count: u32,
    pub lost: u32,
    pub shots: u32,
    pub hits: u32,
    pub kills: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SideStats {
    pub name: String,
    /// Every entity of the side (vehicles, squads, trucks), as the summary line counts it.
    pub entities: u32,
    /// Destroyed or without firepower.
    pub lost: u32,
    /// Fighting vehicles (not squads, not support vehicles).
    pub vehicles: u32,
    pub vehicles_lost: u32,
    pub shots: u32,
    pub hits: u32,
    pub kills: u32,
    pub men_lost: u32,
    /// Own units hurt by own fire: direct-fire hits (M8e2 fratricide option) and own artillery
    /// bursts (E10).
    pub fratricide_hits: u32,
    pub types: Vec<TypeStats>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BattleResult {
    pub scenario: String,
    pub seed: u64,
    /// Index of the winning side, None for a draw or no result.
    pub winner: Option<usize>,
    pub end_s: f64,
    /// First word of the end reason (`ForceDestroyed`, `ObjectiveSeized`, `TimeLimit`, `TimeOut`).
    pub reason: String,
    pub sides: Vec<SideStats>,
    pub state_hash: u64,
}

impl BattleResult {
    pub fn winner_name(&self) -> String {
        self.winner.map_or("none".to_owned(), |w| self.sides[w].name.clone())
    }

    /// The CSV line of `tanks-headless run --summary`:
    /// scenario,seed,winner,end_s,reason,losses/entities per side.
    pub fn summary_line(&self) -> String {
        let mut s = format!("{},{},{},{:.0},{}", self.scenario, self.seed, self.winner_name(), self.end_s, self.reason);
        for side in &self.sides {
            s.push_str(&format!(",{}/{}", side.lost, side.entities));
        }
        if self.sides.iter().any(|x| x.fratricide_hits > 0) {
            let f: Vec<String> = self.sides.iter().map(|x| x.fratricide_hits.to_string()).collect();
            s.push_str(&format!(",fratricide {}", f.join("/")));
        }
        s
    }
}

/// Run a scenario to its end (or `seconds`, default the time limit plus a minute, 300 s
/// without one) with both commanders on.
pub fn run(
    sc: &ScenarioDef,
    ds: Arc<DataSet>,
    map: Arc<BakedMap>,
    seconds: Option<f64>,
) -> Result<BattleResult, String> {
    let mut sim = Sim::new(sc, ds, map)?;
    let seconds = seconds.unwrap_or_else(|| sc.victory.as_ref().map_or(300.0, |v| v.time_limit_s + 60.0));
    let ticks = (seconds * sim::TICK_HZ as f64) as u64;
    let n = sim.side_names().len();
    let mut end = None;
    let mut fire: Vec<(u32, u32, u32)> = vec![(0, 0, 0); sim.truth().len()];
    let mut men_lost = vec![0u32; n];
    let mut fratricide = vec![0u32; n];
    for _ in 0..ticks {
        if sim.ended() {
            break;
        }
        for e in sim.step() {
            let idx = |id| sim.truth().index_of(id);
            match &e {
                Event::ScenarioEnd { winner, reason } => {
                    end = Some((winner.map(|w| w.0 as usize), format!("{reason:?}")))
                }
                Event::Fired { unit, hit, .. } => {
                    if let Some(k) = idx(*unit) {
                        fire[k].0 += 1;
                        fire[k].1 += u32::from(*hit);
                    }
                }
                Event::ShotResult { unit, kill: Some(_), .. } => {
                    if let Some(k) = idx(*unit) {
                        fire[k].2 += 1;
                    }
                }
                Event::Fratricide { side, .. } | Event::FiresFratricide { side, .. } => {
                    fratricide[side.0 as usize] += 1
                }
                Event::Casualties { unit, lost, .. } => {
                    if let Some(k) = idx(*unit) {
                        men_lost[sim.truth().side[k].0 as usize] += *lost as u32;
                    }
                }
                _ => {}
            }
        }
    }
    let w = sim.truth();
    let defs = sim.vehicle_defs();
    let mut sides: Vec<SideStats> =
        sim.side_names().iter().map(|s| SideStats { name: s.clone(), ..Default::default() }).collect();
    for k in 0..w.len() {
        let s = &mut sides[w.side[k].0 as usize];
        let lost = matches!(w.condition[k], Condition::Destroyed | Condition::FirepowerKill);
        s.entities += 1;
        s.lost += u32::from(lost);
        let Some(vi) = w.vehicle[k] else { continue };
        if w.squad[k].is_some() || w.support(k) {
            continue;
        }
        let (shots, hits, kills) = fire[k];
        s.vehicles += 1;
        s.vehicles_lost += u32::from(lost);
        s.shots += shots;
        s.hits += hits;
        s.kills += kills;
        let d = &defs[vi];
        let t = match s.types.iter_mut().position(|t| t.vehicle == d.id) {
            Some(i) => &mut s.types[i],
            None => {
                s.types.push(TypeStats { vehicle: d.id.clone(), name: d.name.clone(), ..Default::default() });
                s.types.last_mut().expect("pushed")
            }
        };
        t.count += 1;
        t.lost += u32::from(lost);
        t.shots += shots;
        t.hits += hits;
        t.kills += kills;
    }
    for ((s, m), f) in sides.iter_mut().zip(men_lost).zip(fratricide) {
        s.men_lost = m;
        s.fratricide_hits = f;
    }
    let (winner, reason) = end.unwrap_or((None, "TimeOut".into()));
    Ok(BattleResult {
        scenario: sc.id.clone(),
        seed: sc.seed,
        winner,
        end_s: sim.time_s(),
        reason: reason.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_owned(),
        sides,
        state_hash: sim.state_hash(),
    })
}

/// Totals over a batch of runs of the same battle.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Aggregate {
    pub runs: u32,
    /// Wins per side, then draws.
    pub wins: Vec<u32>,
    pub draws: u32,
    pub mean_end_s: f64,
    /// Mean fighting vehicles lost per side.
    pub mean_lost: Vec<f64>,
    pub vehicles: Vec<u32>,
    /// Losses per vehicle type over all runs: (side, id, name, fielded, lost, kills).
    pub types: Vec<(usize, String, String, u32, u32, u32)>,
    pub hit_rate: Vec<f64>,
}

impl Aggregate {
    pub fn of(results: &[BattleResult]) -> Self {
        let n_sides = results.first().map_or(2, |r| r.sides.len());
        let mut a = Aggregate {
            runs: results.len() as u32,
            wins: vec![0; n_sides],
            mean_lost: vec![0.0; n_sides],
            vehicles: vec![0; n_sides],
            hit_rate: vec![0.0; n_sides],
            ..Default::default()
        };
        let (mut shots, mut hits) = (vec![0u32; n_sides], vec![0u32; n_sides]);
        for r in results {
            match r.winner {
                Some(w) if w < n_sides => a.wins[w] += 1,
                _ => a.draws += 1,
            }
            a.mean_end_s += r.end_s;
            for (i, s) in r.sides.iter().enumerate().take(n_sides) {
                a.mean_lost[i] += s.vehicles_lost as f64;
                a.vehicles[i] = a.vehicles[i].max(s.vehicles);
                shots[i] += s.shots;
                hits[i] += s.hits;
                for t in &s.types {
                    match a.types.iter_mut().find(|x| x.0 == i && x.1 == t.vehicle) {
                        Some(x) => {
                            x.3 += t.count;
                            x.4 += t.lost;
                            x.5 += t.kills;
                        }
                        None => a.types.push((i, t.vehicle.clone(), t.name.clone(), t.count, t.lost, t.kills)),
                    }
                }
            }
        }
        let k = results.len().max(1) as f64;
        a.mean_end_s /= k;
        for i in 0..n_sides {
            a.mean_lost[i] /= k;
            a.hit_rate[i] = if shots[i] > 0 { hits[i] as f64 / shots[i] as f64 } else { 0.0 };
        }
        a
    }

    /// Exchange ratio for side `s`: enemy vehicles lost per own vehicle lost (infinite shown
    /// as the enemy's losses when none were lost).
    pub fn exchange(&self, s: usize) -> f64 {
        let other: f64 = (0..self.mean_lost.len()).filter(|&i| i != s).map(|i| self.mean_lost[i]).sum();
        if self.mean_lost[s] > 0.0 { other / self.mean_lost[s] } else { other }
    }
}

/// CSV header and rows of a batch (one row per run and side).
pub const CSV_HEADER: &str = "scenario,seed,winner,end_s,reason,side,vehicles,vehicles_lost,shots,hits,kills,men_lost";

pub fn csv_rows(r: &BattleResult) -> Vec<String> {
    r.sides
        .iter()
        .map(|s| {
            format!(
                "{},{},{},{:.0},{},{},{},{},{},{},{},{}",
                r.scenario,
                r.seed,
                r.winner_name(),
                r.end_s,
                r.reason,
                s.name,
                s.vehicles,
                s.vehicles_lost,
                s.shots,
                s.hits,
                s.kills,
                s.men_lost
            )
        })
        .collect()
}
