//! Commander-level AI (DESIGN.md §9.1, 0.2 Hz): turns a scenario plan into platoon orders using
//! the side's doctrine-pack templates. Reads only the side's `PerceivedWorld`.
//!
//! Attack template (generic OPFOR, after FM 100-2-1 (1984) ch. 5): platoons advance along the
//! axis in march column; at the pre-battle distance from the objective (or on contact) they
//! deploy abreast in pre-battle formation; at the battle distance (or under fire) they shake out
//! into battle formation and assault through the objective, then consolidate on it. A platoon
//! that has lost the doctrine's break-off fraction stops and fights in place.
//!
//! Attack position (FM 3-90 ch. 3; FM 100-2-1 ch. 5): with an `assault` doctrine block the
//! platoons halt at an assault position and shake out together, instead of arriving one by one.
//!
//! Defend template (ATP 3-20.15 ch. 5): occupy the battle position oriented on the threat; with
//! alternate positions the platoons displace to the next one when a fresh contact closes on the
//! current one or the task has lost too many vehicles. With a `counterattack` objective, a task
//! on its last position goes back when the enemy reaches the objective (FM 3-90: counterattack to
//! retake lost ground), so that giving ground does not give up the objective.
//!
//! Reserve (FM 3-90): hold an assembly position; committed as a counter-attack on the objective
//! when the objective is contested or the side has lost too much.
//!
//! Reconnaissance (FM 3-98: gain and maintain enemy contact): move ahead along an axis, stop at
//! the first contact and observe. Tasks may be held until a contact exists (`release_on_contact`).
//!
//! Sustainment (FM 17-15 (1996), ATP 3-20.15 (2025); FM 71-1 (1998)): in a steady phase, a platoon
//! low on rounds or fuel is resupplied during a lull, one platoon of a task at a time, by the
//! supply trucks where it stands if they are free, else at the nearest stocked supply point,
//! from where it returns to its post; immobilised vehicles clear of the enemy are recovered.
//!
//! Orders are issued only on phase changes, so the radio order delay applies once per change.

use sim_data::{BattlePosition, DoctrinePack, FireSupportDoctrine, Formation, Mission, ObjectiveDef, Technique};
use terrain::ground::Ground;

use crate::coa::{self, AttackCoa, AttackInput, DefendCoa, DefendInput};
use crate::picture::{
    BatteryStatus, Condition, LegSettings, ObstacleReaction, PerceivedWorld, Plan, PlanStep, PlatoonId, PositionKind,
    SquadPosture, StepAction, Vec2,
};
use crate::scheme::{
    self, AP_STEP, CLEAR_STEP, DISMOUNT_STEP, OBJ_STEP, PREBATTLE_SPREAD_M, SBF_STEP, TOWN_STEP, Words,
};

#[derive(Debug, Clone, PartialEq)]
pub enum Order {
    Move {
        platoon: PlatoonId,
        destination: Vec2,
        formation: Formation,
        technique: Technique,
    },
    Occupy {
        platoon: PlatoonId,
        centre: Vec2,
        radius: f64,
        facing: f64,
        /// Turret-down (a hide position) instead of hull-down.
        hide: bool,
    },
    Halt {
        platoon: PlatoonId,
    },
    CallFire {
        battery: u32,
        at: Vec2,
        volleys: u32,
        smoke: bool,
    },
    /// A scatterable-mine mission (TODO D13d).
    CallMines {
        battery: u32,
        at: Vec2,
        volleys: u32,
    },
    /// The carrier platoon's squads dismount where they are.
    Dismount {
        platoon: PlatoonId,
    },
    /// A checkpoint plan (TODO F2: the commander's scheme of manoeuvre, as the player's plans),
    /// started at step id `start` (a re-plan keeps the progress of a platoon at that step).
    Plan {
        platoon: PlatoonId,
        plan: Plan,
        start: u16,
    },
    /// Send code word `word` (index into the doctrine's list) on the side's net (FM 6-0
    /// execution by code word): releases plan waits and branches.
    CodeWord {
        word: u8,
    },
    /// Service-station resupply at supply point `point`.
    Resupply {
        platoon: PlatoonId,
        point: u32,
    },
    /// Tailgate resupply by the supply trucks of platoon `trucks`.
    Tailgate {
        platoon: PlatoonId,
        trucks: PlatoonId,
    },
    /// Recovery of the platoon's immobilised vehicles by recovery platoon `by`.
    Recover {
        platoon: PlatoonId,
        by: PlatoonId,
    },
    /// Reconnaissance report (TODO E7; FM 3-98 (2015) ch. 4, actions on contact): enemy at
    /// `enemy`, a bypass round him via `via`.
    ReportBypass {
        platoon: PlatoonId,
        enemy: Vec2,
        via: Vec2,
    },
    /// Correct the battery's last mission by `shift` (m) and fire `volleys` more.
    Adjust {
        battery: u32,
        shift: Vec2,
        volleys: u32,
    },
    /// Ask air asset `asset` for close air support or an attack by fire (plan AIR-SUPPORT §8).
    /// One vehicle drives to `to` (TODO C6: a firepower kill to the repair team and back).
    MoveUnit {
        unit: crate::picture::EntityId,
        to: Vec2,
    },
    /// Engineer squads of a dismount platoon build an obstacle (TODO D12).
    BuildObstacle {
        platoon: PlatoonId,
        kind: String,
        from: Vec2,
        to: Vec2,
    },
    RequestAir {
        asset: u32,
        request: crate::picture::AirRequest,
    },
}

/// A resupply the commander has ordered and is waiting on.
#[derive(Debug, Clone, PartialEq)]
pub struct Resupplying {
    pub platoon: PlatoonId,
    /// The trucks, for a tailgate; None = at a supply point (the platoon leaves its post).
    pub trucks: Option<PlatoonId>,
    pub since_s: f64,
    /// The platoon's picture has shown the resupply under way.
    pub seen: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    Waiting,
    March {
        waypoint: usize,
    },
    PreBattle,
    Battle,
    Consolidate,
    Defending,
    BrokenOff,
    /// Reserve holding its assembly position.
    Reserve,
    /// Reconnaissance observing from its position.
    Observing,
}

#[derive(Debug, Clone)]
pub struct TaskState {
    pub platoons: Vec<PlatoonId>,
    pub mission: Mission,
    pub start_s: f64,
    pub phase: Phase,
    /// Per platoon: broken off.
    pub broken: Vec<bool>,
    /// Held until the side's picture shows a contact (or `latest_s`).
    pub release_on_contact: bool,
    pub latest_s: Option<f64>,
    pub released: bool,
    /// Defend: index of the current position (0 = primary, then the alternates).
    pub bp_index: usize,
    /// Time the current position was ordered (s).
    pub bp_since_s: f64,
    /// Fraction of the task's vehicles lost at the last displacement (losses re-trigger only when
    /// they grow).
    pub displace_loss_mark: f64,
    /// Attack: assault position per platoon while the task closes up, and when the first
    /// platoon reported in position.
    pub assault_pos: Vec<(PlatoonId, Vec2)>,
    pub sync_since_s: Option<f64>,
    /// Carrier platoons of the task whose squads it has put on the ground: they overwatch
    /// instead of assaulting (plan M8F1-INFANTRY-AI §4).
    pub dismounted: Vec<PlatoonId>,
    /// Plans for dismount platoons, sent once their squads are out: (carrier platoon, plan,
    /// squads seen aboard since the plan was made).
    pub squad_plans: Vec<(PlatoonId, Plan, bool)>,
    /// Last position each platoon was ordered to occupy: (platoon, centre, radius, facing,
    /// ordered at s).
    pub posts: Vec<(PlatoonId, Vec2, f64, f64, f64)>,
    /// Resupply under way (one platoon at a time), and when each platoon was last sent (s).
    pub resupplying: Option<Resupplying>,
    pub resupplied_s: Vec<(PlatoonId, f64)>,
    /// Defend: waiting in the hide position behind the primary battle position (F8).
    pub hiding: bool,
    /// Attack: the course of action being carried out (F1) and its support-by-fire platoon.
    pub attack: Option<AttackCoa>,
    pub sbf: Option<PlatoonId>,
    /// Defend: the course of action taken (F1) and the platoons sent to the depth position.
    pub defend: Option<DefendCoa>,
    pub depth: Vec<PlatoonId>,
    /// When the courses of action were last scored (s), and switches made since.
    pub scored_s: f64,
    pub replans: u32,
    /// Attack: sent to the assault positions early on contact; assault and consolidation words
    /// sent (s); carriers dismounted early on contact; plans re-sent to idle platoons (s).
    pub deployed: bool,
    pub assault_s: Option<f64>,
    pub assault_repeats: u32,
    pub consolidated: bool,
    pub early: Vec<PlatoonId>,
    pub reissued: Vec<(PlatoonId, f64)>,
    /// Built-up objective (TODO B37, F12, I11): the squad platoons clearing it, its sectors, the
    /// tank platoon following each squad platoon, when a contact was last near the objective (s),
    /// and whether they have remounted.
    pub clearing: Vec<PlatoonId>,
    pub sectors: Vec<Sector>,
    pub followers: Vec<(PlatoonId, PlatoonId)>,
    pub contact_near_obj_s: f64,
    pub remounted: bool,
    /// When the task consolidated on its objective (s).
    pub consolidated_s: f64,
    /// Reconnaissance: the contact it is observing (fire goes there first), and the enemy
    /// positions it has reported a bypass for (TODO E7).
    pub recon_target: Option<Vec2>,
    pub bypasses: Vec<Vec2>,
    /// The attack's breach (TODO D10): the obstacle and its lanes, once planned; smoke called.
    pub breach_obstacle: Option<u32>,
    pub breach: Vec<scheme::BreachLane>,
    pub breach_fired: bool,
}

impl TaskState {
    pub fn new(
        platoons: Vec<PlatoonId>,
        mission: Mission,
        start_s: f64,
        release_on_contact: bool,
        latest_s: Option<f64>,
    ) -> Self {
        Self {
            platoons,
            mission,
            start_s,
            phase: Phase::Waiting,
            broken: Vec::new(),
            release_on_contact,
            latest_s,
            released: !release_on_contact,
            bp_index: 0,
            bp_since_s: 0.0,
            displace_loss_mark: 0.0,
            assault_pos: Vec::new(),
            sync_since_s: None,
            dismounted: Vec::new(),
            squad_plans: Vec::new(),
            posts: Vec::new(),
            resupplying: None,
            resupplied_s: Vec::new(),
            hiding: false,
            attack: None,
            sbf: None,
            defend: None,
            depth: Vec::new(),
            scored_s: f64::NEG_INFINITY,
            replans: 0,
            deployed: false,
            assault_s: None,
            assault_repeats: 0,
            consolidated: false,
            early: Vec::new(),
            reissued: Vec::new(),
            clearing: Vec::new(),
            sectors: Vec::new(),
            followers: Vec::new(),
            contact_near_obj_s: 0.0,
            remounted: false,
            consolidated_s: 0.0,
            recon_target: None,
            bypasses: Vec::new(),
            breach_obstacle: None,
            breach: Vec::new(),
            breach_fired: false,
        }
    }
}

/// One sector of a built-up objective (TODO I11; FM 3-06.11 (2002) ch. 4): its lateral offset
/// from the objective's centre line, the squad platoon clearing it, its bound step ids, and
/// whether it is cleared.
#[derive(Debug, Clone, PartialEq)]
pub struct Sector {
    pub lateral_m: f64,
    pub by: Option<PlatoonId>,
    pub first_id: u16,
    pub last_id: u16,
    pub cleared: bool,
}

/// Bound step ids per sector: sector k's bounds start at `CLEAR_STEP + k * SECTOR_IDS`.
const SECTOR_IDS: u16 = 20;

#[derive(Debug, Clone)]
pub struct Commander {
    pub tasks: Vec<TaskState>,
    /// Time of the last call for fire (s).
    pub last_call_s: f64,
    /// Recovery platoons sent, and when (s): not sent again while the order is on its way.
    pub recovery_sent: Vec<(PlatoonId, f64)>,
    /// The last HE mission: battery, aim point, when called (s), adjusted already.
    pub last_mission: Option<(u32, Vec2, f64, bool)>,
    /// Time of the newest radar location already fired on (s; TODO F13).
    pub countered_s: f64,
    /// Time of the last air request (s).
    pub last_air_s: f64,
    /// Defence obstacles ordered (TODO D12): per engineer platoon, when (s).
    pub obstacles_ordered: Vec<(PlatoonId, f64)>,
    /// Scatterable mines called in front of a defence (TODO D13d), once a battle.
    pub mines_called: bool,
    /// Scatterable mines called on an attack's flank (TODO D13), once a battle.
    pub attack_mines_called: bool,
    /// Carrier platoons told to dismount their engineers for an obstacle, and when (s).
    pub engineers_dismounted: Vec<(PlatoonId, f64)>,
    /// Firepower kills sent to the recovery vehicles for repair (TODO C6): the vehicle, its
    /// platoon, and when (s).
    pub repair_sent: Vec<(crate::picture::EntityId, PlatoonId, f64)>,
}

/// Defending squads take buildings this far beyond the battle position's radius (m; plan
/// M8F1-INFANTRY-AI §5: within about 300 m of the position).
const SQUAD_BUILDINGS_M: f64 = 150.0;
/// An ordered resupply or recovery that has not shown in the picture by then has failed (s): the
/// radio delay is well under this.
const ORDER_TIMEOUT_S: f64 = 120.0;

fn dist(a: Vec2, b: Vec2) -> f64 {
    libm::sqrt((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2))
}

/// Is `p` within `r` of the polyline `line`?
fn near_line(line: &[Vec2], p: Vec2, r: f64) -> bool {
    line.windows(2).any(|w| {
        let (a, b) = (w[0], w[1]);
        let ab = [b[0] - a[0], b[1] - a[1]];
        let l2 = (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-9);
        let t = (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0);
        dist(p, [a[0] + t * ab[0], a[1] + t * ab[1]]) <= r
    })
}

impl Commander {
    /// The course of action each task is carrying out, for display and the AAR (TODO F1).
    pub fn courses_of_action(&self) -> Vec<Option<&'static str>> {
        self.tasks
            .iter()
            .map(|t| t.attack.as_ref().map(|c| c.method.label()).or(t.defend.as_ref().map(|c| c.method.label())))
            .collect()
    }

    pub fn new(tasks: Vec<TaskState>) -> Self {
        Self {
            tasks,
            last_call_s: f64::NEG_INFINITY,
            recovery_sent: Vec::new(),
            last_mission: None,
            countered_s: f64::NEG_INFINITY,
            last_air_s: f64::NEG_INFINITY,
            obstacles_ordered: Vec::new(),
            mines_called: false,
            attack_mines_called: false,
            engineers_dismounted: Vec::new(),
            repair_sent: Vec::new(),
        }
    }

    fn centroid(pic: &PerceivedWorld, p: PlatoonId) -> Option<(Vec2, usize, usize)> {
        let pv = pic.platoon(p)?;
        let alive: Vec<_> =
            pv.members.iter().filter_map(|m| pic.unit(*m)).filter(|u| u.condition != Condition::Destroyed).collect();
        if alive.is_empty() {
            return None;
        }
        let n = alive.len() as f64;
        let c = [alive.iter().map(|u| u.pos[0]).sum::<f64>() / n, alive.iter().map(|u| u.pos[1]).sum::<f64>() / n];
        Some((c, alive.len(), pv.members.len()))
    }

    /// Fires on the freshest contact that is in range of a ready battery and not danger close
    /// (ATP 3-09.42: fires on targets that threaten the scheme of manoeuvre).
    fn call_fire(&mut self, pic: &PerceivedWorld, d: &DoctrinePack, prefer: &[Vec2]) -> Option<Order> {
        let fs = d.fire_support.as_ref()?;
        if pic.time_s - self.last_call_s < fs.repeat_s.get() {
            return None;
        }
        let mine: Vec<Vec2> = pic.own.iter().filter(|u| u.condition != Condition::Destroyed).map(|u| u.pos).collect();
        if let Some(o) = self.counterfire(pic, fs, &mine) {
            return Some(o);
        }
        let mut best: Option<(u32, Vec2, f64)> = None;
        for b in pic.fire_support.iter().filter(|b| b.status == BatteryStatus::Ready && b.he_rounds > 0) {
            for c in pic.live_contacts().filter(|c| pic.time_s - c.last_report_s <= fs.max_contact_age_s.get()) {
                let r = dist(b.pos, c.pos);
                if r < b.min_range_m || r > b.max_range_m {
                    continue;
                }
                let nearest_own = mine.iter().map(|p| dist(*p, c.pos)).fold(f64::INFINITY, f64::min);
                if nearest_own < fs.danger_close_m.get() {
                    continue;
                }
                // A target the reconnaissance is observing first (FM 3-98: recon calls fire on
                // what it finds), else the one closest to our own forces: it matters most.
                let key = if prefer.iter().any(|p| dist(*p, c.pos) < 150.0) { nearest_own - 1e6 } else { nearest_own };
                if best.is_none_or(|(_, _, n)| key < n) {
                    best = Some((b.id, c.pos, key));
                }
            }
        }
        let (battery, at, _) = best?;
        self.last_call_s = pic.time_s;
        self.last_mission = Some((battery, at, pic.time_s, false));
        Some(Order::CallFire { battery, at, volleys: fs.volleys, smoke: false })
    }

    /// Reactive counterfire on the newest enemy battery the side's radars have located (TODO F13;
    /// ATP 3-09.12 (2021) ch. 1, FM 3-09 (2020) ch. 3: counterfire on located firing batteries is
    /// a standing priority), unless a fresh contact is within `close_threat_m` of own forces:
    /// fires that protect the force in contact come first. Each location is fired on once; the
    /// enemy battery is expected to move after firing, so a stale location is not chased.
    fn counterfire(&mut self, pic: &PerceivedWorld, fs: &FireSupportDoctrine, mine: &[Vec2]) -> Option<Order> {
        let cf = fs.counterfire.as_ref()?;
        let close = pic
            .live_contacts()
            .filter(|c| pic.time_s - c.last_report_s <= fs.max_contact_age_s.get())
            .any(|c| mine.iter().any(|p| dist(*p, c.pos) < cf.close_threat_m.get()));
        if close {
            return None;
        }
        let loc = pic
            .located_batteries
            .iter()
            .filter(|l| l.time_s > self.countered_s)
            .filter(|l| mine.iter().all(|p| dist(*p, l.pos) >= fs.danger_close_m.get()))
            .max_by(|a, b| a.time_s.total_cmp(&b.time_s))?;
        let b = pic.fire_support.iter().find(|b| {
            b.status == BatteryStatus::Ready
                && b.he_rounds > 0
                && (b.min_range_m..=b.max_range_m).contains(&dist(b.pos, loc.pos))
        })?;
        self.countered_s = loc.time_s;
        self.last_call_s = pic.time_s;
        // No adjustment: nobody observes the bursts on a battery in depth.
        self.last_mission = Some((b.id, loc.pos, pic.time_s, true));
        Some(Order::CallFire { battery: b.id, at: loc.pos, volleys: cf.volleys, smoke: false })
    }

    /// Air support (plan AIR-SUPPORT §8; FM 90-21 (1983) JAAT, FM 100-2-1 (1984) aviation in
    /// support of the attack): in the attack, close air support or attack helicopters on the
    /// largest fresh group of contacts on or near an objective; in the defence, on the largest fresh
    /// group closing within the trigger distance of own units. Never danger close (decision #9):
    /// groups with own units within `danger_close_m` of fire support (or 600 m) are skipped.
    fn request_air(&mut self, pic: &PerceivedWorld, d: &DoctrinePack, objectives: &[ObjectiveDef]) -> Option<Order> {
        use crate::picture::{AirRequest, AirStatus};
        let ad = d.air_support.as_ref()?;
        if pic.air.is_empty() || pic.time_s - self.last_air_s < ad.repeat_s.get() {
            return None;
        }
        let asset = pic.air.iter().find(|a| a.status == AirStatus::OnCall && a.task.is_none())?;
        // In the attack, from the march on (TODO AS10; JP 3-09.3 (2019) ch. III: CAS against the
        // defenders on the objective ahead of the assault, not once the assault is on them).
        let attacking = self.tasks.iter().any(|t| {
            matches!(t.mission, Mission::Attack { .. })
                && matches!(t.phase, Phase::March { .. } | Phase::PreBattle | Phase::Battle)
        });
        let defending = self.tasks.iter().any(|t| matches!(t.mission, Mission::Defend { .. }));
        if !attacking && !defending {
            return None;
        }
        let mine: Vec<Vec2> = pic.own.iter().filter(|u| u.condition != Condition::Destroyed).map(|u| u.pos).collect();
        let close = d.fire_support.as_ref().map_or(600.0, |f| f.danger_close_m.get());
        let r = ad.engagement_radius_m.get();
        let fresh: Vec<Vec2> = pic
            .live_contacts()
            .filter(|c| {
                pic.time_s - c.last_report_s <= ad.max_contact_age_s.get() && !c.kind.is_some_and(|k| k.airborne())
            })
            .map(|c| c.pos)
            .collect();
        let near_own = |p: Vec2| mine.iter().map(|m| dist(*m, p)).fold(f64::INFINITY, f64::min);
        let relevant = |p: Vec2| {
            (attacking && objectives.iter().any(|o| dist(o.centre, p) <= o.radius_m + 500.0))
                || (defending && near_own(p) <= ad.defence_trigger_m.get())
        };
        let mut best: Option<(Vec2, usize)> = None;
        for &c in fresh.iter().filter(|&&c| relevant(c) && near_own(c) > close) {
            let n = fresh.iter().filter(|q| dist(**q, c) <= r).count();
            if best.is_none_or(|(_, m)| n > m) {
                best = Some((c, n));
            }
        }
        // Preplanned CAS (TODO AS10; JP 3-09.3 (2019) ch. III, preplanned requests against known or
        // suspected targets): marching on an objective with no contact on it yet, the flight is
        // asked for on the objective itself so it arrives with the assault, and searches there.
        let preplanned = || {
            (!asset.helicopter && best.is_none())
                .then(|| {
                    self.tasks.iter().find_map(|t| match &t.mission {
                        Mission::Attack { objective, .. } if matches!(t.phase, Phase::March { .. }) => {
                            objectives.iter().find(|o| &o.name == objective).map(|o| o.centre)
                        }
                        _ => None,
                    })
                })
                .flatten()
                .filter(|&c| near_own(c) > close)
        };
        let at = match best {
            Some((at, _)) => at,
            None => preplanned()?,
        };
        self.last_air_s = pic.time_s;
        let request = if asset.helicopter {
            // TODO AS9 (FM 1-112 (1997): battle positions overlooking the engagement area at
            // stand-off): on the line from the target through the side's own defended position
            // (or the attack's support by fire) nearest it, the stand-off distance from the
            // target; else the aircrew pick their own.
            let bp = ad.helo_standoff_m.as_ref().and_then(|m| {
                let own = self
                    .tasks
                    .iter()
                    .filter_map(|t| match &t.mission {
                        Mission::Defend { centre, .. } => Some(t.defend.as_ref().map_or(*centre, |c| c.primary.centre)),
                        Mission::Attack { .. } => t.attack.as_ref().and_then(|c| c.sbf).map(|s| s.0),
                        _ => None,
                    })
                    .min_by(|a, b| dist(*a, at).total_cmp(&dist(*b, at)))?;
                let l = dist(own, at).max(1.0);
                let k = m.get() / l;
                Some([at[0] + (own[0] - at[0]) * k, at[1] + (own[1] - at[1]) * k])
            });
            AirRequest::AttackByFire { centre: at, radius_m: r, bp }
        } else {
            // A battery with smoke marks the target for the flight (JP 3-09.3 marks).
            let mark = if pic.fire_support.iter().any(|b| b.smoke_rounds > 0) {
                crate::picture::AirMark::Smoke
            } else {
                crate::picture::AirMark::None
            };
            AirRequest::Cas { target: at, mark, heading_deg: None, danger_close: false }
        };
        Some(Order::RequestAir { asset: asset.id, request })
    }

    /// Scatterable mines across the enemy's approach (TODO D13d; FM 20-32 (1998) ch. 7, FM 90-7
    /// (1994) ch. 2: situational obstacles, fired once the enemy's avenue is known, short of the
    /// engagement area and covered by the position's fire). Once a battle: when an enemy vehicle
    /// is seen inside `trigger_m` of a defended position and still beyond the planned field, a
    /// ready battery with mine rounds lays the field on the line from the position to him.
    fn defence_mines(&mut self, pic: &PerceivedWorld, d: &DoctrinePack) -> Option<Order> {
        let dm = d.defence_mines.as_ref()?;
        if self.mines_called {
            return None;
        }
        let close = d.fire_support.as_ref().map_or(600.0, |f| f.danger_close_m.get());
        let mine: Vec<Vec2> = pic.own.iter().filter(|u| u.condition != Condition::Destroyed).map(|u| u.pos).collect();
        let near_own = |p: Vec2| mine.iter().map(|m| dist(*m, p)).fold(f64::INFINITY, f64::min);
        let max_age = d.fire_support.as_ref().map_or(60.0, |f| f.max_contact_age_s.get());
        for t in &self.tasks {
            let centre = match &t.mission {
                Mission::Defend { centre, .. } if pic.time_s >= t.start_s => {
                    t.defend.as_ref().map_or(*centre, |c| c.primary.centre)
                }
                _ => continue,
            };
            let lo = dm.distance_m.get() + dm.margin_m.get();
            let Some(c) = pic
                .live_contacts()
                .filter(|c| pic.time_s - c.last_report_s <= max_age && c.kind.is_some_and(|k| !k.airborne()))
                .filter(|c| (lo..=dm.trigger_m.get()).contains(&dist(c.pos, centre)))
                .min_by(|a, b| dist(a.pos, centre).total_cmp(&dist(b.pos, centre)).then(a.id.cmp(&b.id)))
            else {
                continue;
            };
            let k = dm.distance_m.get() / dist(c.pos, centre).max(1.0);
            let at = [centre[0] + (c.pos[0] - centre[0]) * k, centre[1] + (c.pos[1] - centre[1]) * k];
            if near_own(at) < close {
                continue;
            }
            let Some(b) = pic.fire_support.iter().find(|b| {
                b.status == BatteryStatus::Ready
                    && b.mine_rounds > 0
                    && (b.min_range_m..=b.max_range_m).contains(&dist(b.pos, at))
            }) else {
                continue;
            };
            self.mines_called = true;
            return Some(Order::CallMines { battery: b.id, at, volleys: dm.volleys });
        }
        None
    }

    /// Scatterable mines on the threatened flank of an attack (TODO D13; FM 20-32 (1998) ch. 7:
    /// in the offence, scatterable minefields protect the flanks and block counterattack routes
    /// during consolidation). Once a battle: once the task has consolidated on the objective, the
    /// flank (left or right of the line of
    /// attack, beside the objective) with the nearest enemy vehicle seen outside the objective
    /// gets a field `flank_m` out from the line, from a ready battery with mine rounds, if no own
    /// unit or route it has left is within `own_clear_m` of it (FM 20-32 ch. 7).
    fn attack_mines(&mut self, pic: &PerceivedWorld, d: &DoctrinePack, objectives: &[ObjectiveDef]) -> Option<Order> {
        let am = d.attack_mines.as_ref()?;
        if self.attack_mines_called {
            return None;
        }
        let close = d.fire_support.as_ref().map_or(600.0, |f| f.danger_close_m.get());
        let max_age = d.fire_support.as_ref().map_or(60.0, |f| f.max_contact_age_s.get());
        // Own units and every point of the routes they have left (the field must not block them).
        let mine: Vec<Vec2> = pic
            .own
            .iter()
            .filter(|u| u.condition != Condition::Destroyed)
            .flat_map(|u| std::iter::once(u.pos).chain(u.route.iter().copied()))
            .collect();
        let near_own = |p: Vec2| mine.iter().map(|m| dist(*m, p)).fold(f64::INFINITY, f64::min);
        let clear = close.max(am.own_clear_m.get());
        for t in &self.tasks {
            let Mission::Attack { objective, .. } = &t.mission else { continue };
            // On the objective, not during the assault: the battery's missions then go to suppressing
            // the defence, and a mine mission would take one of them (and bring its displacement on).
            if !t.consolidated {
                continue;
            }
            let (Some(coa), Some(obj)) = (t.attack.as_ref(), objectives.iter().find(|o| &o.name == objective)) else {
                continue;
            };
            // Right of the line of attack (compass bearing: forward = (sin, cos)).
            let right = [libm::cos(coa.dir), -libm::sin(coa.dir)];
            let f = am.flank_m.get();
            // Each flank's point and its nearest enemy vehicle seen outside the objective.
            let Some((at, _)) = [1.0, -1.0]
                .iter()
                .map(|s| [obj.centre[0] + right[0] * f * s, obj.centre[1] + right[1] * f * s])
                .filter_map(|at| {
                    let near = pic
                        .live_contacts()
                        .filter(|c| pic.time_s - c.last_report_s <= max_age && c.kind.is_some_and(|k| !k.airborne()))
                        .filter(|c| dist(c.pos, obj.centre) > obj.radius_m)
                        .map(|c| dist(c.pos, at))
                        .filter(|r| *r <= am.threat_m.get())
                        .reduce(f64::min)?;
                    Some((at, near))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
            else {
                continue;
            };
            if near_own(at) < clear {
                continue;
            }
            let Some(b) = pic.fire_support.iter().find(|b| {
                b.status == BatteryStatus::Ready
                    && b.mine_rounds > 0
                    && (b.min_range_m..=b.max_range_m).contains(&dist(b.pos, at))
            }) else {
                continue;
            };
            self.attack_mines_called = true;
            return Some(Order::CallMines { battery: b.id, at, volleys: am.volleys });
        }
        None
    }

    /// Obstacles in front of the defence (TODO D12; FM 90-7 (1994) ch. 2, ATP 3-90.8 (2014) ch. 1:
    /// the defence's engineers build obstacles across the enemy's approach, within the direct fire
    /// of the battle position that covers them). Each engineer platoon of a defending task builds
    /// one, while the enemy is not yet close; engineers riding in carriers are dismounted first.
    fn defence_obstacles(&mut self, pic: &PerceivedWorld, d: &DoctrinePack, out: &mut Vec<Order>) {
        let Some(od) = d.defence_obstacle.as_ref() else { return };
        for t in &self.tasks {
            if !matches!(t.mission, Mission::Defend { .. }) || pic.time_s < t.start_s {
                continue;
            }
            let Some((centre, facing)) = (match &t.mission {
                Mission::Defend { centre, facing_deg, .. } => {
                    Some(t.defend.as_ref().map_or((*centre, facing_deg.to_radians()), |c| {
                        (c.primary.centre, c.primary.facing_deg.to_radians())
                    }))
                }
                _ => None,
            }) else {
                continue;
            };
            let close = pic.live_contacts().any(|c| dist(c.pos, centre) < od.quiet_m.get());
            if close {
                continue;
            }
            // The engineer squads of the task: on foot in their own platoon, or riding in the
            // task's carriers.
            let engineers: Vec<&crate::picture::OwnUnit> = pic
                .own
                .iter()
                .filter(|u| u.squad.as_ref().is_some_and(|s| s.engineer && !s.ineffective))
                .filter(|u| u.condition != Condition::Destroyed)
                .collect();
            for u in &engineers {
                let s = u.squad.as_ref().expect("filtered");
                if s.posture == crate::picture::SquadPosture::Mounted {
                    let carrier = s.carrier.and_then(|c| pic.own.iter().find(|v| v.id == c)).and_then(|v| v.platoon);
                    if let Some(cp) = carrier
                        && t.platoons.contains(&cp)
                        && !self.engineers_dismounted.iter().any(|(p, _)| *p == cp)
                    {
                        self.engineers_dismounted.push((cp, pic.time_s));
                        out.push(Order::Dismount { platoon: cp });
                    }
                    continue;
                }
                let Some(ep) = u.platoon else { continue };
                if self.obstacles_ordered.iter().any(|(p, _)| *p == ep) {
                    continue;
                }
                // Belongs to this task: its carriers are the task's, or it was given to it.
                let carried_by_task = s
                    .carrier
                    .and_then(|c| pic.own.iter().find(|v| v.id == c))
                    .and_then(|v| v.platoon)
                    .is_some_and(|cp| t.platoons.contains(&cp));
                if !carried_by_task && !t.platoons.contains(&ep) {
                    continue;
                }
                let k = self.obstacles_ordered.iter().filter(|(p, _)| t.platoons.contains(p)).count() as f64;
                let ahead = od.distance_m.get() + k * 150.0;
                let mid = [centre[0] + libm::sin(facing) * ahead, centre[1] + libm::cos(facing) * ahead];
                let half = od.length_m.get() / 2.0;
                let (ax, ay) = (libm::cos(facing), -libm::sin(facing));
                let from = [mid[0] - ax * half, mid[1] - ay * half];
                let to = [mid[0] + ax * half, mid[1] + ay * half];
                self.obstacles_ordered.push((ep, pic.time_s));
                out.push(Order::BuildObstacle { platoon: ep, kind: od.kind.clone(), from, to });
            }
        }
    }

    /// Adjust the last mission once from the bursts the side has seen (ATP 3-09.42 adjust fire,
    /// TODO F7): when the battery is ready again, the bursts since the call are averaged, and if
    /// they fell more than `adjust_min_m` from the target (the live contact nearest the aim), the
    /// correction goes to the battery with the same number of volleys. Not danger close.
    fn adjust_fire(&mut self, pic: &PerceivedWorld, d: &DoctrinePack) -> Option<Order> {
        let fs = d.fire_support.as_ref()?;
        let min = fs.adjust_min_m.as_ref()?.get();
        let (battery, aim, since, done) = self.last_mission?;
        if done {
            return None;
        }
        let b = pic.fire_support.iter().find(|b| b.id == battery)?;
        if b.status != BatteryStatus::Ready || b.he_rounds == 0 {
            return None;
        }
        let seen: Vec<Vec2> = pic
            .impacts
            .iter()
            .filter(|i| !i.smoke && i.time_s >= since && dist(i.pos, aim) < 600.0)
            .map(|i| i.pos)
            .collect();
        if seen.is_empty() {
            return None;
        }
        let n = seen.len() as f64;
        let mean = [seen.iter().map(|p| p[0]).sum::<f64>() / n, seen.iter().map(|p| p[1]).sum::<f64>() / n];
        let target = pic
            .live_contacts()
            .filter(|c| pic.time_s - c.last_report_s <= fs.max_contact_age_s.get() * 3.0)
            .filter(|c| dist(c.pos, aim) < 400.0)
            .min_by(|a, b| dist(a.pos, aim).total_cmp(&dist(b.pos, aim)))?;
        if let Some(m) = self.last_mission.as_mut() {
            m.3 = true;
        }
        let shift = [target.pos[0] - mean[0], target.pos[1] - mean[1]];
        if libm::hypot(shift[0], shift[1]) < min {
            return None;
        }
        let close = pic
            .own
            .iter()
            .filter(|u| u.condition != Condition::Destroyed)
            .any(|u| dist(u.pos, target.pos) < fs.danger_close_m.get());
        if close {
            return None;
        }
        self.last_call_s = pic.time_s;
        Some(Order::Adjust { battery, shift, volleys: fs.volleys })
    }

    /// Smoke on the nearest fresh contact as the assault deploys, from a ready battery with smoke
    /// in range (blinds the defenders' observation; not on top of own forces).
    fn smoke_mission(last_call_s: &mut f64, pic: &PerceivedWorld, d: &DoctrinePack, lead: Vec2) -> Option<Order> {
        let fs = d.fire_support.as_ref().filter(|f| f.smoke_volleys > 0)?;
        let mine: Vec<Vec2> = pic.own.iter().filter(|u| u.condition != Condition::Destroyed).map(|u| u.pos).collect();
        let target = pic
            .live_contacts()
            .filter(|c| pic.time_s - c.last_report_s <= fs.max_contact_age_s.get())
            .filter(|c| mine.iter().all(|p| dist(*p, c.pos) >= fs.danger_close_m.get()))
            .min_by(|a, b| dist(a.pos, lead).total_cmp(&dist(b.pos, lead)))?;
        let b = pic.fire_support.iter().find(|b| {
            b.status == BatteryStatus::Ready
                && b.smoke_rounds > 0
                && (b.min_range_m..=b.max_range_m).contains(&dist(b.pos, target.pos))
        })?;
        *last_call_s = pic.time_s;
        Some(Order::CallFire { battery: b.id, at: target.pos, volleys: fs.smoke_volleys, smoke: true })
    }

    /// Occupy `pos` with the active platoons side by side across the threat axis.
    fn occupy_all(out: &mut Vec<Order>, active: &[(usize, PlatoonId)], pos: &BattlePosition) {
        for (p, c, f) in Self::bp_slots(active, pos) {
            out.push(Order::Occupy { platoon: p, centre: c, radius: pos.radius_m, facing: f, hide: false });
        }
    }

    fn bp_slots(active: &[(usize, PlatoonId)], pos: &BattlePosition) -> Vec<(PlatoonId, Vec2, f64)> {
        let n = active.len() as f64;
        let f = pos.facing_deg.to_radians();
        active
            .iter()
            .enumerate()
            .map(|(k, (_, p))| {
                let off = (k as f64 - (n - 1.0) / 2.0) * pos.radius_m * 1.6;
                (*p, crate::formation::slot_position(pos.centre, f, (off, 0.0)), f)
            })
            .collect()
    }

    /// The dismount platoon of carrier platoon `p`, and whether any of its squads ride (picture
    /// only: own units).
    fn troops(pic: &PerceivedWorld, p: PlatoonId) -> Option<(PlatoonId, bool)> {
        let pv = pic.platoon(p)?;
        let squads: Vec<_> = pic
            .own
            .iter()
            .filter(|u| u.condition != Condition::Destroyed)
            .filter(|u| u.squad.as_ref().and_then(|s| s.carrier).is_some_and(|c| pv.members.contains(&c)))
            .collect();
        let dp = squads.iter().find_map(|u| u.platoon)?;
        let aboard = squads.iter().any(|u| u.squad.as_ref().is_some_and(|s| s.posture == SquadPosture::Mounted));
        Some((dp, aboard))
    }

    /// Defend with IFVs (plan M8F1-INFANTRY-AI §4; ATP 3-21.71 (2010) ch. 3): the carriers drive
    /// to their slot of the battle position, dismount there and take it; the squads, once out,
    /// move to the house (or ground) at the front of the position. With `mount`, the squads first
    /// walk back and board where the carriers stand (displacement to the next position).
    #[allow(clippy::too_many_arguments)]
    fn defend_with_troops(
        t: &mut TaskState,
        out: &mut Vec<Order>,
        p: PlatoonId,
        c: Vec2,
        pos: &BattlePosition,
        f: f64,
        here: Option<Vec2>,
    ) {
        let mut steps = Vec::new();
        if let Some(h) = here {
            let mut s = PlanStep::new(1, h);
            s.actions = vec![StepAction::Mount];
            steps.push(s);
        }
        let mut s = PlanStep::new(steps.len() as u16 + 1, c);
        s.actions = vec![
            StepAction::Dismount,
            StepAction::OccupyBp { radius_m: pos.radius_m, facing: f, kind: PositionKind::HullDown },
        ];
        steps.push(s);
        out.push(Order::Plan { platoon: p, plan: Plan { steps }, start: 1 });
        let mut sq = PlanStep::new(1, c);
        sq.actions = vec![StepAction::OccupyBuildings { radius_m: pos.radius_m + SQUAD_BUILDINGS_M, facing: f }];
        t.squad_plans.retain(|(q, ..)| *q != p);
        t.squad_plans.push((p, Plan { steps: vec![sq] }, here.is_none()));
        if !t.dismounted.contains(&p) {
            t.dismounted.push(p);
        }
    }

    /// Fraction of the given platoons' vehicles that are no longer fit to fight.
    fn lost_fraction(pic: &PerceivedWorld, platoons: &[PlatoonId]) -> f64 {
        let (mut lost, mut all) = (0usize, 0usize);
        for &p in platoons {
            let Some(pv) = pic.platoon(p) else { continue };
            for m in &pv.members {
                all += 1;
                if pic.unit(*m).is_none_or(|u| matches!(u.condition, Condition::Destroyed | Condition::FirepowerKill)) {
                    lost += 1;
                }
            }
        }
        if all == 0 { 0.0 } else { lost as f64 / all as f64 }
    }

    /// One decision step. Returns new orders.
    pub fn step(
        &mut self,
        pic: &PerceivedWorld,
        d: &DoctrinePack,
        objectives: &[ObjectiveDef],
        g: &Ground,
    ) -> Vec<Order> {
        let mut out = Vec::new();
        let fresh: Vec<Vec2> =
            pic.live_contacts().filter(|c| pic.time_s - c.last_report_s < 30.0).map(|c| c.pos).collect();
        let under_fire = pic.shots.iter().any(|s| !s.own);
        // Side-wide losses, for committing the reserve.
        let side_lost = {
            let all: Vec<_> = pic.own.iter().collect();
            let lost = all.iter().filter(|u| matches!(u.condition, Condition::Destroyed | Condition::FirepowerKill));
            if all.is_empty() { 0.0 } else { lost.count() as f64 / all.len() as f64 }
        };
        let observers = self.tasks.iter().any(|t| matches!(t.mission, Mission::Recon { .. }));
        for t in self.tasks.iter_mut() {
            if pic.time_s < t.start_s {
                continue;
            }
            if !t.released {
                // FM 3-98: the main body moves once reconnaissance has found the enemy.
                if pic.live_contacts().next().is_some() || t.latest_s.is_some_and(|l| pic.time_s >= l) {
                    t.released = true;
                } else {
                    continue;
                }
            }
            if t.broken.len() != t.platoons.len() {
                t.broken = vec![false; t.platoons.len()];
            }
            // Break-off on losses.
            for (i, &p) in t.platoons.iter().enumerate() {
                if t.broken[i] {
                    continue;
                }
                let lost = match Self::centroid(pic, p) {
                    Some((_, alive, total)) => 1.0 - alive as f64 / total as f64,
                    None => 1.0,
                };
                if lost >= d.break_off_losses.get() && matches!(t.mission, Mission::Attack { .. }) {
                    t.broken[i] = true;
                    out.push(Order::Halt { platoon: p });
                }
            }
            let active: Vec<(usize, PlatoonId)> =
                t.platoons.iter().copied().enumerate().filter(|(i, _)| !t.broken[*i]).collect();
            if active.is_empty() {
                t.phase = Phase::BrokenOff;
                continue;
            }
            // Squad plans go out once the squads are on the ground (after the ramp drill).
            let mut keep = Vec::new();
            for (p, plan, seen) in std::mem::take(&mut t.squad_plans) {
                match Self::troops(pic, p) {
                    Some((_, true)) => keep.push((p, plan, true)),
                    Some((dp, false)) if seen => {
                        let start = plan.steps.first().map_or(1, |s| s.id);
                        out.push(Order::Plan { platoon: dp, plan, start })
                    }
                    Some(_) => keep.push((p, plan, false)),
                    None => {}
                }
            }
            t.squad_plans = keep;
            match t.mission.clone() {
                Mission::Defend { centre, radius_m, facing_deg, alternates, counterattack } => {
                    let given = BattlePosition { centre, radius_m, facing_deg };
                    let has_troops = active.iter().any(|(_, p)| Self::troops(pic, *p).is_some());
                    let cx = Ctx { pic, d, g, fresh: &fresh, under_fire };
                    // Course of action (TODO F1), chosen once at the start; not for a task with
                    // squads, whose houses belong to the given position.
                    if t.phase != Phase::Defending && t.defend.is_none() && !has_troops {
                        t.scored_s = pic.time_s;
                        t.defend = defend_options(&cx, &active, &given, &alternates).into_iter().next();
                    }
                    let primary = t.defend.as_ref().map_or(given.clone(), |c| c.primary.clone());
                    let position = |i: usize| -> BattlePosition {
                        if i == 0 { primary.clone() } else { alternates[i - 1].clone() }
                    };
                    // In depth: the rear platoons hold the depth position until the task displaces.
                    let fwd: Vec<(usize, PlatoonId)> =
                        active.iter().copied().filter(|(_, p)| t.bp_index > 0 || !t.depth.contains(p)).collect();
                    let orders_before = out.len();
                    if t.phase != Phase::Defending {
                        t.phase = Phase::Defending;
                        t.bp_index = 0;
                        // The hold time only spaces displacements; the first one may come at once.
                        t.bp_since_s = f64::NEG_INFINITY;
                        let pos = position(0);
                        let mut fwd = active.clone();
                        if let Some(deep) = t.defend.as_ref().and_then(|c| c.depth.clone()) {
                            let rear = fwd.split_off(active.len().div_ceil(2));
                            t.depth = rear.iter().map(|x| x.1).collect();
                            for (p, c, f) in Self::bp_slots(&rear, &deep) {
                                out.push(Order::Occupy {
                                    platoon: p,
                                    centre: c,
                                    radius: deep.radius_m,
                                    facing: f,
                                    hide: false,
                                });
                            }
                        }
                        let active = fwd;
                        // ATP 3-20.15 ch. 5: wait in a hide position behind the battle position and
                        // move up when the enemy closes; not when he is already near, and not with
                        // squads to put into buildings.
                        let hide =
                            d.defence.as_ref().and_then(|df| df.hide_back_m.as_ref().zip(df.hide_until_m.as_ref()));
                        let near = |r: f64| fresh.iter().any(|c| dist(*c, pos.centre) < r);
                        // A hide needs someone else watching (ATP 3-20.15 ch. 5: an observation
                        // post or scouts report the enemy's approach): a reconnaissance task on
                        // the side. Without one the platoons would move up blind.
                        if let Some((back, until)) = hide
                            && observers
                            && !has_troops
                            && !near(until.get())
                        {
                            t.hiding = true;
                            let f = pos.facing_deg.to_radians();
                            let hide_pos = BattlePosition {
                                centre: [
                                    pos.centre[0] - libm::sin(f) * back.get(),
                                    pos.centre[1] - libm::cos(f) * back.get(),
                                ],
                                ..pos.clone()
                            };
                            let slots = Self::bp_slots(&active, &pos);
                            for ((p, c, _), (_, bp, _)) in Self::bp_slots(&active, &hide_pos).into_iter().zip(slots) {
                                let plan = hide_plan(c, bp, &pos, until.get() + back.get(), p);
                                out.push(Order::Plan { platoon: p, plan, start: 1 });
                            }
                        } else {
                            for (p, c, f) in Self::bp_slots(&active, &pos) {
                                match Self::troops(pic, p) {
                                    Some((_, true)) => Self::defend_with_troops(t, &mut out, p, c, &pos, f, None),
                                    _ => out.push(Order::Occupy {
                                        platoon: p,
                                        centre: c,
                                        radius: pos.radius_m,
                                        facing: f,
                                        hide: false,
                                    }),
                                }
                            }
                        }
                    } else if t.hiding {
                        let until = d.defence.as_ref().and_then(|df| df.hide_until_m.as_ref()).map_or(0.0, |u| u.get());
                        let pos = position(0);
                        if fresh.iter().any(|c| dist(*c, pos.centre) < until) || pic.shots.iter().any(|s| !s.own) {
                            t.hiding = false;
                            t.bp_since_s = pic.time_s;
                            // Already inside the displacement trigger: do not move up into a
                            // position about to be overrun, take the next one.
                            let overrun = d.defence.as_ref().is_some_and(|df| {
                                fresh.iter().any(|c| dist(*c, pos.centre) < df.displace_contact_range_m.get())
                            });
                            if overrun && !alternates.is_empty() {
                                t.bp_index = 1;
                            }
                            let pos = position(t.bp_index);
                            let who = if t.bp_index == 0 { &fwd } else { &active };
                            for (p, c, f) in Self::bp_slots(who, &pos) {
                                out.push(Order::Occupy {
                                    platoon: p,
                                    centre: c,
                                    radius: pos.radius_m,
                                    facing: f,
                                    hide: false,
                                });
                            }
                        }
                    } else if let Some(def) = d.defence.as_ref()
                        && let Some(name) = counterattack.as_ref()
                        && t.bp_index > 0
                        && t.bp_index == alternates.len()
                        && pic.time_s - t.bp_since_s >= def.counterattack_hold_s.get()
                        && objectives.iter().any(|o| {
                            o.name == *name
                                && fresh
                                    .iter()
                                    .any(|c| dist(*c, o.centre) < o.radius_m + def.counterattack_range_m.get())
                        })
                    {
                        // FM 3-90: counterattack to retake lost ground. From here on, as with a
                        // committed reserve, the task is an attack onto the objective.
                        t.mission = Mission::Attack { axis: Vec::new(), objective: name.clone() };
                        t.phase = Phase::Waiting;
                    } else if let Some(def) = d.defence.as_ref()
                        && t.bp_index < alternates.len()
                        && pic.time_s - t.bp_since_s >= def.displace_hold_s.get()
                    {
                        // ATP 3-20.15 ch. 5: displace to the next position on the trigger, before the
                        // platoon is fixed or overrun in the primary position.
                        let here = position(t.bp_index);
                        let close = fresh.iter().any(|c| dist(*c, here.centre) < def.displace_contact_range_m.get());
                        let lost = Self::lost_fraction(pic, &t.platoons);
                        if close || (lost >= def.displace_losses.get() && lost > t.displace_loss_mark) {
                            t.bp_index += 1;
                            t.depth.clear();
                            t.bp_since_s = pic.time_s;
                            t.displace_loss_mark = lost;
                            let pos = position(t.bp_index);
                            for (p, c, f) in Self::bp_slots(&active, &pos) {
                                let here = Self::centroid(pic, p).map(|x| x.0);
                                match Self::troops(pic, p) {
                                    Some((_, aboard)) if t.dismounted.contains(&p) || aboard => {
                                        let mount = if aboard { None } else { here };
                                        Self::defend_with_troops(t, &mut out, p, c, &pos, f, mount);
                                    }
                                    _ => out.push(Order::Occupy {
                                        platoon: p,
                                        centre: c,
                                        radius: pos.radius_m,
                                        facing: f,
                                        hide: false,
                                    }),
                                }
                            }
                        }
                    }
                    // Re-plan the defence while the enemy is not yet close (TODO F1): e.g. his
                    // artillery on a forward slope makes the reverse slope worth the move.
                    let quiet = d.defence.as_ref().is_none_or(|df| {
                        !fresh.iter().any(|c| dist(*c, primary.centre) < df.displace_contact_range_m.get() * 1.5)
                    });
                    if out.len() == orders_before
                        && t.phase == Phase::Defending
                        && t.bp_index == 0
                        && !t.hiding
                        && !has_troops
                        && quiet
                        && let (Some(cd), Some(cur)) = (d.coa.as_ref(), t.defend.clone())
                        && t.replans < cd.max_replans
                        && pic.time_s - t.scored_s >= cd.replan_s.get()
                    {
                        t.scored_s = pic.time_s;
                        let opts = defend_options(&cx, &active, &given, &alternates);
                        let now = opts.iter().find(|o| o.method == cur.method).map_or(f64::NEG_INFINITY, |o| o.utility);
                        if let Some(best) = opts.first()
                            && best.method != cur.method
                            && best.utility > now + cd.replan_margin.get()
                        {
                            t.replans += 1;
                            t.bp_since_s = pic.time_s;
                            let best = best.clone();
                            defend_layout(t, &active, &best, &mut out);
                            t.defend = Some(best);
                        }
                    }
                }
                Mission::Reserve { assembly, objective } => {
                    if t.phase != Phase::Reserve {
                        t.phase = Phase::Reserve;
                        Self::occupy_all(&mut out, &active, &assembly);
                    } else if let Some(def) = d.defence.as_ref()
                        && let Some(obj) = objectives.iter().find(|o| o.name == objective)
                    {
                        let contested = fresh
                            .iter()
                            .any(|c| dist(*c, obj.centre) < obj.radius_m + def.reserve_commit_range_m.get());
                        if contested || side_lost >= def.reserve_commit_losses.get() {
                            // Counter-attack: from here on the task is an attack onto the objective.
                            t.mission = Mission::Attack { axis: Vec::new(), objective };
                            t.phase = Phase::Waiting;
                        }
                    }
                }
                Mission::Recon { axis, observe } => {
                    let lead = active.iter().filter_map(|(_, p)| Self::centroid(pic, *p).map(|c| c.0)).next();
                    let Some(lead) = lead else { continue };
                    match t.phase {
                        Phase::Observing => {
                            // FM 3-98 (2015) ch. 4, actions on contact: keep contact, call fire on
                            // the enemy (below), and report a bypass round him for the main body
                            // (TODO E7).
                            let contact = fresh
                                .iter()
                                .copied()
                                .filter(|c| dist(*c, lead) < d.engagement_range_m.get() * 1.2)
                                .min_by(|a, b| dist(*a, lead).total_cmp(&dist(*b, lead)));
                            t.recon_target = contact;
                            if let (Some(c), Some(cd)) = (contact, d.coa.as_ref())
                                && !t.bypasses.iter().any(|b| dist(*b, c) < 500.0)
                            {
                                t.bypasses.push(c);
                                let via = bypass_point(g, lead, c, cd.bypass_clearance_m.get());
                                out.push(Order::ReportBypass { platoon: active[0].1, enemy: c, via });
                            }
                        }
                        Phase::March { .. } => {
                            // Stop at the first contact inside engagement range and observe it (FM 3-98:
                            // gain contact, do not become decisively engaged).
                            let contact = fresh
                                .iter()
                                .copied()
                                .filter(|c| dist(*c, lead) < d.engagement_range_m.get())
                                .min_by(|a, b| dist(*a, lead).total_cmp(&dist(*b, lead)));
                            if let Some(c) = contact {
                                t.phase = Phase::Observing;
                                let here = BattlePosition {
                                    centre: lead,
                                    radius_m: observe.radius_m.min(120.0),
                                    facing_deg: crate::drive::bearing(lead, c).to_degrees(),
                                };
                                Self::occupy_all(&mut out, &active, &here);
                            } else if dist(lead, observe.centre) < 250.0
                                || active.iter().all(|(_, p)| {
                                    pic.platoon(*p).is_none_or(|v| v.plan.is_none() && !v.plan_done.is_empty())
                                })
                            {
                                // The plan has set the platoons in the observation position.
                                t.phase = Phase::Observing;
                            }
                        }
                        _ => {
                            // The move as a plan (TODO F2): the axis, then the observation
                            // position, the platoons side by side.
                            t.phase = Phase::March { waypoint: 0 };
                            let facing = observe.facing_deg.to_radians();
                            let n = active.len() as f64;
                            for ((k, (_, p)), (_, at, _)) in
                                active.iter().enumerate().zip(Self::bp_slots(&active, &observe))
                            {
                                let off = (k as f64 - (n - 1.0) / 2.0) * 300.0;
                                let plan = recon_plan(&axis, at, observe.radius_m, facing, off, d);
                                out.push(Order::Plan { platoon: *p, plan, start: 1 });
                            }
                        }
                    }
                }
                Mission::Attack { axis, objective } => {
                    let Some(obj) = objectives.iter().find(|o| o.name == objective) else { continue };
                    let cx = Ctx { pic, d, g, fresh: &fresh, under_fire };
                    attack_task(t, &cx, &active, &axis, obj, &mut out, &mut self.last_call_s);
                }
            }
        }
        // Fire support: reconnaissance targets first (TODO E7), then the nearest threat.
        let mut prefer: Vec<Vec2> = self.tasks.iter().filter_map(|t| t.recon_target).collect();
        // Then the enemy covering a breach in progress (FM 3-34.2: suppress), and the enemy held
        // at the side's own obstacles (ATP 3-90.8: obstacles integrated with fires) (TODO D10).
        let lanes: Vec<Vec2> =
            self.tasks.iter().filter(|t| !t.consolidated).flat_map(|t| t.breach.iter().map(|l| l.at)).collect();
        let cover = d.breach.as_ref().map_or(0.0, |_| d.battle_distance_m.get());
        let at_own = d.obstacle_fires_m.as_ref().map_or(0.0, |s| s.get());
        for c in pic.live_contacts() {
            let covering = lanes.iter().any(|l| dist(*l, c.pos) < cover);
            let held = at_own > 0.0
                && pic
                    .obstacles
                    .iter()
                    .filter(|o| o.own)
                    .any(|o| near_line(&o.points, c.pos, at_own + o.width_m / 2.0));
            if covering || held {
                prefer.push(c.pos);
            }
        }
        // The situational minefield first (TODO D13d): it is called once, while the enemy is still
        // far out, and would find the battery busy behind an HE mission called the same step.
        if let Some(o) = self.defence_mines(pic, d) {
            out.push(o);
        } else if let Some(o) = self.attack_mines(pic, d, objectives) {
            out.push(o);
        } else if let Some(o) = self.adjust_fire(pic, d) {
            out.push(o);
        } else if let Some(o) = self.call_fire(pic, d, &prefer) {
            out.push(o);
        }
        if let Some(o) = self.request_air(pic, d, objectives) {
            out.push(o);
        }
        self.defence_obstacles(pic, d, &mut out);
        // Where each platoon was posted, for its return from a supply point.
        for o in &out {
            let post = match o {
                Order::Occupy { platoon, centre, radius, facing, .. } => Some((*platoon, *centre, *radius, *facing)),
                // A plan that ends in a battle position posts the platoon there.
                Order::Plan { platoon, plan, .. } => plan.steps.last().and_then(|s| {
                    s.actions.iter().find_map(|a| match a {
                        StepAction::OccupyBp { radius_m, facing, .. } => Some((*platoon, s.at, *radius_m, *facing)),
                        _ => None,
                    })
                }),
                _ => None,
            };
            if let Some((platoon, centre, radius, facing)) = post
                && let Some(t) = self.tasks.iter_mut().find(|t| t.platoons.contains(&platoon))
            {
                t.posts.retain(|(q, ..)| *q != platoon);
                t.posts.push((platoon, centre, radius, facing, pic.time_s));
            }
        }
        self.sustain(pic, d, &mut out);
        out
    }

    /// The platoon an order goes to.
    fn addressed(o: &Order) -> Option<PlatoonId> {
        match *o {
            Order::Move { platoon, .. }
            | Order::Occupy { platoon, .. }
            | Order::Halt { platoon }
            | Order::Dismount { platoon }
            | Order::Plan { platoon, .. }
            | Order::Resupply { platoon, .. }
            | Order::Tailgate { platoon, .. }
            | Order::Recover { platoon, .. }
            | Order::BuildObstacle { platoon, .. } => Some(platoon),
            Order::ReportBypass { platoon, .. } => Some(platoon),
            Order::CallFire { .. }
            | Order::CallMines { .. }
            | Order::Adjust { .. }
            | Order::CodeWord { .. }
            | Order::RequestAir { .. }
            | Order::MoveUnit { .. } => None,
        }
    }

    /// Resupply and recovery (module doc; FM 17-15 (1996), ATP 3-20.15 (2025): resupply in a lull,
    /// one platoon at a time while the others hold; tailgate keeps it in position, the service
    /// station takes it out of the line; FM 71-1 (1998): what cannot move is recovered to the
    /// UMCP).
    fn sustain(&mut self, pic: &PerceivedWorld, d: &DoctrinePack, out: &mut Vec<Order>) {
        let Some(lg) = d.logistics.as_ref() else { return };
        let clear = lg.clear_of_contact_m.get();
        let fresh: Vec<Vec2> =
            pic.live_contacts().filter(|c| pic.time_s - c.last_report_s < 30.0).map(|c| c.pos).collect();
        let quiet = |at: Vec2| !fresh.iter().any(|c| dist(*c, at) < clear);
        let units = |pv: &crate::picture::PlatoonView| -> Vec<&crate::picture::OwnUnit> {
            pv.members.iter().filter_map(|m| pic.unit(*m)).filter(|u| u.condition != Condition::Destroyed).collect()
        };
        // Free truck platoons with something aboard, and free recovery platoons.
        let mut trucks: Vec<PlatoonId> = pic
            .platoons
            .iter()
            .filter(|pv| pv.idle)
            .filter(|pv| {
                units(pv).iter().any(|u| {
                    u.cargo.as_ref().is_some_and(|c| c.fuel_l > 0.0 || c.smoke_salvos > 0 || !c.rounds.is_empty())
                })
            })
            .map(|pv| pv.id)
            .collect();
        trucks.retain(|tp| !self.tasks.iter().any(|t| t.resupplying.as_ref().is_some_and(|r| r.trucks == Some(*tp))));
        self.recovery_sent.retain(|(_, s)| pic.time_s - s < ORDER_TIMEOUT_S);
        let mut wreckers: Vec<PlatoonId> = pic
            .platoons
            .iter()
            .filter(|pv| pv.idle && !self.recovery_sent.iter().any(|(q, _)| *q == pv.id))
            .filter(|pv| units(pv).iter().any(|u| u.recovery_vehicle && u.condition != Condition::MobilityKill))
            .map(|pv| pv.id)
            .collect();
        // Firepower kills to the recovery vehicles, where the maintenance team repairs them, and
        // back to their platoon once repaired (TODO C6; FM 17-15 (1996): the UMCP repairs what can
        // be fixed by replacing parts; a vehicle that can drive goes there itself).
        let repairers: Vec<Vec2> = pic
            .own
            .iter()
            .filter(|u| u.recovery_vehicle && u.condition == Condition::Operational && u.recovery.is_none())
            .map(|u| u.pos)
            .collect();
        let mut back = Vec::new();
        self.repair_sent.retain(|&(id, p, _)| match pic.unit(id) {
            Some(u) if u.condition == Condition::Operational => {
                back.push((id, p));
                false
            }
            Some(u) => u.condition == Condition::FirepowerKill,
            None => false,
        });
        for (id, p) in back {
            let post = self
                .tasks
                .iter()
                .find_map(|t| t.posts.iter().find(|(q, ..)| *q == p).map(|x| x.1))
                .or_else(|| Self::centroid(pic, p).map(|c| c.0));
            if let Some(to) = post {
                out.push(Order::MoveUnit { unit: id, to });
            }
        }
        for u in pic.own.iter().filter(|u| u.condition == Condition::FirepowerKill && u.squad.is_none()) {
            let Some(p) = u.platoon else { continue };
            if self.repair_sent.iter().any(|(id, ..)| *id == u.id) || !quiet(u.pos) {
                continue;
            }
            let Some(&to) = repairers.iter().min_by(|a, b| dist(**a, u.pos).total_cmp(&dist(**b, u.pos))) else {
                continue;
            };
            self.repair_sent.push((u.id, p, pic.time_s));
            out.push(Order::MoveUnit { unit: u.id, to });
        }
        for t in self.tasks.iter_mut() {
            let steady = matches!(t.phase, Phase::Defending | Phase::Reserve | Phase::Consolidate | Phase::Observing);
            // The resupply under way: done once the picture has shown it and no longer does.
            if let Some(r) = t.resupplying.as_mut() {
                let on = pic.platoon(r.platoon).is_some_and(|pv| pv.resupply_at.is_some() || pv.resupply_by.is_some());
                r.seen |= on;
                if !on && (r.seen || pic.time_s - r.since_s > ORDER_TIMEOUT_S) {
                    let back = r.trucks.is_none() && r.seen && steady;
                    let p = r.platoon;
                    t.resupplying = None;
                    if back && let Some(&(_, centre, radius, facing, _)) = t.posts.iter().find(|(q, ..)| *q == p) {
                        out.push(Order::Occupy { platoon: p, centre, radius, facing, hide: false });
                    }
                }
            }
            if !steady {
                continue;
            }
            for (i, &p) in t.platoons.iter().enumerate() {
                if t.broken.get(i).copied().unwrap_or(false) {
                    continue;
                }
                let Some(pv) = pic.platoon(p) else { continue };
                let alive = units(pv);
                let Some((centre, ..)) = Self::centroid(pic, p) else { continue };
                // Recovery: immobilised vehicles not yet taken, clear of the enemy.
                let waiting = alive
                    .iter()
                    .any(|u| u.condition == Condition::MobilityKill && u.recovery.is_none() && quiet(u.pos));
                if waiting && let Some(by) = wreckers.first().copied() {
                    wreckers.remove(0);
                    self.recovery_sent.push((by, pic.time_s));
                    out.push(Order::Recover { platoon: p, by });
                }
                // Only once it has done what it was last told (set in its position).
                let settled = pv.idle
                    && !out.iter().any(|o| Self::addressed(o) == Some(p))
                    && t.posts.iter().find(|(q, ..)| *q == p).is_none_or(|x| pic.time_s - x.4 >= ORDER_TIMEOUT_S);
                if !settled
                    || t.resupplying.is_some()
                    || alive.iter().any(|u| u.squad.is_some())
                    || t.resupplied_s.iter().any(|(q, s)| *q == p && pic.time_s - s < lg.retry_s.get())
                {
                    continue;
                }
                let full: u32 = alive.iter().map(|u| u.full_load).sum();
                let ammo = if full > 0 { alive.iter().map(|u| u.ammo).sum::<u32>() as f64 / full as f64 } else { 1.0 };
                let fuel = alive.iter().map(|u| u.fuel_fraction).fold(1.0, f64::min);
                if (ammo >= lg.ammo_threshold.get() && fuel >= lg.fuel_threshold.get()) || !quiet(centre) {
                    continue;
                }
                // Trucks keep the platoon in its position; a supply point only for a platoon with a
                // post to come back to and no squads out.
                let order = if let Some(tp) = trucks.first().copied() {
                    trucks.remove(0);
                    Some((Order::Tailgate { platoon: p, trucks: tp }, Some(tp)))
                } else if t.posts.iter().any(|(q, ..)| *q == p) && !t.dismounted.contains(&p) {
                    pic.supply_points
                        .iter()
                        .filter(|sp| sp.unlimited || sp.fuel_l > 0.0 || !sp.rounds.is_empty())
                        .min_by(|a, b| dist(a.pos, centre).total_cmp(&dist(b.pos, centre)))
                        .map(|sp| (Order::Resupply { platoon: p, point: sp.id }, None))
                } else {
                    None
                };
                let Some((o, by)) = order else { continue };
                out.push(o);
                t.resupplying = Some(Resupplying { platoon: p, trucks: by, since_s: pic.time_s, seen: false });
                t.resupplied_s.retain(|(q, _)| *q != p);
                t.resupplied_s.push((p, pic.time_s));
            }
        }
    }
}

/// What one commander step reads.
struct Ctx<'a> {
    pic: &'a PerceivedWorld,
    d: &'a DoctrinePack,
    g: &'a Ground<'a>,
    /// Contacts reported in the last 30 s.
    fresh: &'a [Vec2],
    /// The side knows of enemy fire.
    under_fire: bool,
}

/// Where a re-sent attack plan starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Begin,
    AssaultPosition,
    Assault,
}

/// A vehicle type of the task (its mobility class, for the going) and its vehicles fit to fight.
fn task_strength(pic: &PerceivedWorld, active: &[(usize, PlatoonId)]) -> (Option<String>, usize) {
    let mut class = None;
    let mut n = 0;
    for (_, p) in active {
        let Some(pv) = pic.platoon(*p) else { continue };
        for u in pv.members.iter().filter_map(|m| pic.unit(*m)) {
            if matches!(u.condition, Condition::Operational | Condition::MobilityKill) && u.squad.is_none() {
                n += 1;
                class.get_or_insert_with(|| u.vehicle_id.clone());
            }
        }
    }
    (class, n)
}

/// Axis waypoints still ahead of the lead.
fn remaining_axis(axis: &[Vec2], lead: Vec2, obj: &ObjectiveDef) -> Vec<Vec2> {
    let here = dist(lead, obj.centre);
    axis.iter().copied().filter(|w| dist(*w, obj.centre) < here - 100.0).collect()
}

/// The attack courses of action from here, best first (F1).
fn attack_options(
    cx: &Ctx,
    active: &[(usize, PlatoonId)],
    axis: &[Vec2],
    obj: &ObjectiveDef,
    lead: Vec2,
) -> Vec<AttackCoa> {
    let remaining = remaining_axis(axis, lead, obj);
    let Some(cd) = cx.d.coa.as_ref() else { return vec![coa::frontal(cx.d, lead, &remaining, obj)] };
    let (class, own) = task_strength(cx.pic, active);
    let inp = AttackInput {
        g: cx.g,
        pic: cx.pic,
        d: cx.d,
        coa: cd,
        lead,
        axis: &remaining,
        obj,
        platoons: active.len(),
        own,
        class: class.as_deref(),
    };
    coa::attack_options(&inp)
}

/// Send the attack plans for `coa` (F2), all platoons or `only` these, starting at `stage`.
#[allow(clippy::too_many_arguments)]
fn send_attack(
    t: &mut TaskState,
    cx: &Ctx,
    active: &[(usize, PlatoonId)],
    obj: &ObjectiveDef,
    coa: &AttackCoa,
    stage: Stage,
    only: Option<&[PlatoonId]>,
    out: &mut Vec<Order>,
) {
    let (pic, d) = (cx.pic, cx.d);
    let words = Words::of(d);
    // A built-up objective with squads to clear it (TODO B37, F12).
    let squads: Vec<PlatoonId> = active.iter().filter_map(|x| Commander::troops(pic, x.1).map(|t| t.0)).collect();
    let urban = d.urban.as_ref().filter(|u| !squads.is_empty() && scheme::built_up(cx.g.map, obj, u));
    // Support by fire: a platoon without squads, the last such (FM 3-90 ch. 3); in a town only a
    // tank platoon not needed to go in with the squads (FM 3-06.11 ch. 4).
    let tanks = active.iter().filter(|x| Commander::troops(pic, x.1).is_none()).count();
    let spare = urban.is_none() || tanks > squads.len();
    let sbf = coa.sbf.filter(|_| spare).and_then(|_| {
        active.iter().rev().map(|x| x.1).find(|p| Commander::troops(pic, *p).is_none()).filter(|_| active.len() > 1)
    });
    t.sbf = sbf;
    let assault: Vec<PlatoonId> = active.iter().map(|x| x.1).filter(|p| Some(*p) != sbf).collect();
    let n = assault.len() as f64;
    let wanted = |p: &PlatoonId| only.is_none_or(|o| o.contains(p));
    let junctions =
        if urban.is_some() { scheme::intersections(cx.g.map, obj.centre, obj.radius_m + 200.0) } else { Vec::new() };
    if let Some(u) = urban {
        t.clearing = squads.clone();
        // The objective's sectors (TODO I11), laid out again (with what is known of the enemy
        // then) while every squad is still aboard.
        let on_foot = active.iter().any(|x| matches!(Commander::troops(pic, x.1), Some((_, false))));
        if t.sectors.is_empty() || !on_foot {
            t.sectors = scheme::sector_offsets(obj, u)
                .into_iter()
                .enumerate()
                .map(|(k, lateral_m)| Sector {
                    lateral_m,
                    by: None,
                    first_id: CLEAR_STEP + k as u16 * SECTOR_IDS,
                    last_id: CLEAR_STEP + k as u16 * SECTOR_IDS,
                    cleared: false,
                })
                .collect();
        }
        for q in &squads {
            assign_sector(t, cx, obj, coa.dir, u, *q, None);
        }
    }
    let mut tank_k = 0;
    for (k, p) in assault.iter().enumerate() {
        if !wanted(p) {
            continue;
        }
        let lateral = k as f64 - (n - 1.0) / 2.0;
        let carrier = matches!(Commander::troops(pic, *p), Some((_, true)));
        let dm = carrier.then(|| d.infantry.dismount.attack_m.get());
        let mut plan = scheme::assault_plan(coa, d, obj, lateral, words, dm);
        // A platoon already nearer the objective than its assault position stops where it is
        // (FM 100-2-1 ch. 5: deployment from the march where the enemy is met).
        if let Some((c, ..)) = Commander::centroid(pic, *p)
            && dist(c, obj.centre) < coa::assault_distance(d)
            && let Some(i) = plan.index_of(AP_STEP)
        {
            plan.steps[i].at = c;
        }
        if let Some(u) = urban
            && Commander::troops(pic, *p).is_none()
        {
            // Tanks follow the squads through the town (F12), paired in turn, in their sector.
            let sq = squads[tank_k % squads.len()];
            tank_k += 1;
            t.followers.retain(|(tk, _)| tk != p);
            t.followers.push((*p, sq));
            if let Some(sec) = t.sectors.iter().find(|s| s.by == Some(sq)) {
                let bounds = scheme::clearing_bounds(cx.g.map, obj, coa.dir, u.clear_bound_m.get(), sec.lateral_m);
                let lat = Some(sec.lateral_m);
                scheme::town_legs(&mut plan, &bounds, &junctions, sq, sec.first_id, obj, coa.dir, lat, u);
            }
        }
        if carrier {
            let squad_plan = match urban {
                // Clear the objective block by block to its far edge (B37), in the squads' sector
                // (I11).
                Some(u) => {
                    let sq = Commander::troops(pic, *p).map(|x| x.0);
                    let sec = t.sectors.iter().find(|s| sq.is_some() && s.by == sq).or(t.sectors.first());
                    let (lat, first) = sec.map_or((0.0, CLEAR_STEP), |s| (s.lateral_m, s.first_id));
                    let bounds = scheme::clearing_bounds(cx.g.map, obj, coa.dir, u.clear_bound_m.get(), lat);
                    scheme::clearing_plan(&bounds, coa.dir, u, first)
                }
                None => {
                    // The squads take the near edge of the objective once they are out (plan
                    // M8F1-INFANTRY-AI §5).
                    let edge = crate::formation::slot_position(obj.centre, coa.dir, (0.0, -obj.radius_m * 0.5));
                    let mut s = PlanStep::new(1, edge);
                    s.actions = vec![StepAction::OccupyBuildings { radius_m: obj.radius_m, facing: coa.dir }];
                    Plan { steps: vec![s] }
                }
            };
            t.squad_plans.retain(|(q, ..)| q != p);
            t.squad_plans.push((*p, squad_plan, true));
            if !t.dismounted.contains(p) {
                t.dismounted.push(*p);
            }
        }
        // The breach (TODO D10): a platoon with its own lane reduces it, the others overwatch and
        // follow through the nearest lane.
        let mut past_breach = false;
        if let Some(b) = d.breach.as_ref()
            && !t.breach.is_empty()
        {
            let own = t.breach.iter().find(|l| l.breacher == *p);
            let lane = own.or_else(|| {
                let at = scheme::objective_slot(obj, coa.dir, lateral);
                t.breach.iter().min_by(|x, y| dist(x.at, at).total_cmp(&dist(y.at, at)))
            });
            if let Some(lane) = lane {
                scheme::breach_legs(
                    &mut plan,
                    lane,
                    own.is_some(),
                    lateral,
                    b.overwatch_m.get(),
                    b.wait_timeout_s.get(),
                );
                let along =
                    |q: Vec2| libm::sin(lane.dir) * (q[0] - lane.at[0]) + libm::cos(lane.dir) * (q[1] - lane.at[1]);
                if let Some((c, ..)) = Commander::centroid(pic, *p) {
                    // Already through: do not send it back.
                    past_breach = along(c) > lane.depth_m / 2.0;
                    // Already closer than its place short of the obstacle (it met the obstacle on
                    // the move): it breaches or overwatches from where it is.
                    if let Some(i) = plan.index_of(scheme::BREACH_NEAR_STEP)
                        && along(c) > along(plan.steps[i].at)
                    {
                        plan.steps[i].at = c;
                    }
                }
            }
        }
        let has = |id: u16| plan.index_of(id).is_some();
        let after_breach = plan.index_of(scheme::BREACH_FAR_STEP).and_then(|i| plan.steps.get(i + 1)).map(|s| s.id);
        let start = match stage {
            Stage::Assault | Stage::AssaultPosition if past_breach && after_breach.is_some() => {
                after_breach.expect("checked")
            }
            Stage::Assault if has(scheme::BREACH_NEAR_STEP) => scheme::BREACH_NEAR_STEP,
            Stage::Begin => plan.steps[0].id,
            Stage::AssaultPosition if has(AP_STEP) => AP_STEP,
            Stage::Assault if has(DISMOUNT_STEP) => DISMOUNT_STEP,
            Stage::Assault if has(OBJ_STEP) => OBJ_STEP,
            Stage::Assault if has(TOWN_STEP) => TOWN_STEP,
            _ => plan.steps.last().map_or(1, |s| s.id),
        };
        out.push(Order::Plan { platoon: *p, plan, start });
        t.reissued.retain(|(q, _)| q != p);
        t.reissued.push((*p, pic.time_s));
    }
    if let Some(p) = sbf
        && wanted(&p)
        && let Some(plan) = scheme::sbf_plan(coa, d, 150.0)
    {
        let start = if stage == Stage::Begin { plan.steps[0].id } else { SBF_STEP };
        out.push(Order::Plan { platoon: p, plan, start });
        t.reissued.retain(|(q, _)| *q != p);
        t.reissued.push((p, pic.time_s));
    }
}

/// Lateral offset of `q` from the centre line of an attack along `dir` through `centre` (m, right
/// positive).
fn lateral_of(centre: Vec2, dir: f64, q: Vec2) -> f64 {
    (q[0] - centre[0]) * libm::cos(dir) - (q[1] - centre[1]) * libm::sin(dir)
}

/// Give squad platoon `q` a sector of the objective to clear unless it has one still open
/// (TODO I11; FM 3-06.11 (2002) ch. 4: sectors are assigned to platoons and cleared in turn): a
/// sector with enemy reported in it first, then the one nearest the squads (`from`), else the
/// centre sector outwards. The index of its sector, if any.
fn assign_sector(
    t: &mut TaskState,
    cx: &Ctx,
    obj: &ObjectiveDef,
    dir: f64,
    u: &sim_data::UrbanDoctrine,
    q: PlatoonId,
    from: Option<Vec2>,
) -> Option<usize> {
    if let Some(i) = t.sectors.iter().position(|s| s.by == Some(q) && !s.cleared) {
        return Some(i);
    }
    let half = u.sector_width_m.as_ref().map_or(f64::INFINITY, |w| w.get() / 2.0);
    let enemy: Vec<f64> = cx
        .pic
        .live_contacts()
        .filter(|c| !c.airborne() && dist(c.pos, obj.centre) <= obj.radius_m + 200.0)
        .map(|c| lateral_of(obj.centre, dir, c.pos))
        .collect();
    let at = from.map(|p| lateral_of(obj.centre, dir, p));
    let i = (0..t.sectors.len()).filter(|&i| t.sectors[i].by.is_none() && !t.sectors[i].cleared).min_by(|&a, &b| {
        let key = |i: usize| {
            let s = &t.sectors[i];
            let reported = enemy.iter().any(|l| (l - s.lateral_m).abs() <= half);
            (!reported, at.map_or(0.0, |x| (x - s.lateral_m).abs()))
        };
        let (ka, kb) = (key(a), key(b));
        ka.0.cmp(&kb.0).then(ka.1.total_cmp(&kb.1)).then(a.cmp(&b))
    })?;
    let n = scheme::clearing_bounds(cx.g.map, obj, dir, u.clear_bound_m.get(), t.sectors[i].lateral_m).len();
    let s = &mut t.sectors[i];
    s.by = Some(q);
    s.last_id = s.first_id + n.saturating_sub(1) as u16;
    Some(i)
}

/// Clearing a built-up objective by sectors (TODO I11; FM 3-06.11 (2002) ch. 4): a sector is
/// cleared when its squads finish its last bound; one whose squads are lost is open again. Squads
/// on foot with their sector cleared take the next open one, from its end nearer them, and the
/// tanks following them go with them.
fn clear_sectors(t: &mut TaskState, cx: &Ctx, active: &[(usize, PlatoonId)], obj: &ObjectiveDef, out: &mut Vec<Order>) {
    let (pic, d) = (cx.pic, cx.d);
    let (Some(u), Some(coa)) = (d.urban.as_ref(), t.attack.clone()) else { return };
    if t.sectors.is_empty() {
        return;
    }
    for s in t.sectors.iter_mut().filter(|s| !s.cleared) {
        let Some(q) = s.by else { continue };
        let last = s.last_id;
        let done = pic.platoon(q).is_some_and(|v| {
            v.plan_done.contains(&last)
                || v.plan.as_ref().is_some_and(|pl| pl.cursor_id == last && pl.waiting.is_some())
        });
        if done {
            s.cleared = true;
        } else if Commander::centroid(pic, q).is_none() {
            s.by = None;
        }
    }
    let junctions = scheme::intersections(cx.g.map, obj.centre, obj.radius_m + 200.0);
    for q in t.clearing.clone() {
        let on_foot = active.iter().any(|(_, p)| Commander::troops(pic, *p) == Some((q, false)));
        let Some((c, ..)) = Commander::centroid(pic, q).filter(|_| on_foot) else { continue };
        if t.sectors.iter().any(|s| s.by == Some(q) && !s.cleared) || !t.sectors.iter().any(|s| s.by == Some(q)) {
            continue; // still clearing its sector, or never given one (more squads than sectors)
        }
        let Some(i) = assign_sector(t, cx, obj, coa.dir, u, q, Some(c)) else { continue };
        let sec = t.sectors[i].clone();
        let mut bounds = scheme::clearing_bounds(cx.g.map, obj, coa.dir, u.clear_bound_m.get(), sec.lateral_m);
        let mut dir = coa.dir;
        if bounds.last().is_some_and(|l| dist(c, *l) < dist(c, bounds[0])) {
            bounds.reverse();
            dir = (dir + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU);
        }
        out.push(Order::Plan {
            platoon: q,
            plan: scheme::clearing_plan(&bounds, dir, u, sec.first_id),
            start: sec.first_id,
        });
        for (tk, _) in t.followers.iter().filter(|f| f.1 == q) {
            if Commander::centroid(pic, *tk).is_none() {
                continue;
            }
            let mut plan = Plan { steps: Vec::new() };
            scheme::town_legs(&mut plan, &bounds, &junctions, q, sec.first_id, obj, dir, None, u);
            out.push(Order::Plan { platoon: *tk, plan, start: TOWN_STEP + 1 });
        }
    }
}

/// Attack template as plans (module doc; TODO F1, F2): choose the course of action, send each
/// platoon its plan, then watch the picture: deploy early on contact, start the assault by code
/// word when the platoons are in position (or under fire), re-plan while marching when a better
/// course of action appears, consolidate on the objective.
fn attack_task(
    t: &mut TaskState,
    cx: &Ctx,
    active: &[(usize, PlatoonId)],
    axis: &[Vec2],
    obj: &ObjectiveDef,
    out: &mut Vec<Order>,
    last_call_s: &mut f64,
) {
    let (pic, d) = (cx.pic, cx.d);
    // The task's squads on foot count as its lead too: the IFVs consolidate on the objective once
    // their squads hold it.
    let squads_out = active
        .iter()
        .filter(|(_, p)| t.dismounted.contains(p))
        .filter_map(|(_, p)| Commander::troops(pic, *p))
        .filter(|(_, aboard)| !aboard)
        .filter_map(|(dp, _)| Commander::centroid(pic, dp).map(|c| c.0));
    let lead = active
        .iter()
        .filter_map(|(_, p)| Commander::centroid(pic, *p).map(|c| c.0))
        .chain(squads_out)
        .min_by(|a, b| dist(*a, obj.centre).total_cmp(&dist(*b, obj.centre)));
    let Some(lead) = lead else { return };
    let Some(coa) = t.attack.clone() else {
        let Some(coa) = attack_options(cx, active, axis, obj, lead).into_iter().next() else { return };
        t.scored_s = pic.time_s;
        send_attack(t, cx, active, obj, &coa, Stage::Begin, None, out);
        t.attack = Some(coa);
        t.phase = Phase::March { waypoint: 0 };
        return;
    };
    let words = Words::of(d);
    let d_obj = dist(lead, obj.centre);
    let contact_near = |r: f64| cx.fresh.iter().any(|c| dist(*c, lead) < r);
    let assault: Vec<PlatoonId> = active.iter().map(|x| x.1).filter(|p| Some(*p) != t.sbf).collect();
    let plan_of = |p: PlatoonId| pic.platoon(p).and_then(|v| v.plan.as_ref());

    // Consolidate on the objective (FM 3-90 ch. 3); a built-up one once the squads have cleared
    // it to the far edge (B37), or have been lost.
    if cx.fresh.iter().any(|c| dist(*c, obj.centre) < obj.radius_m + 1000.0) {
        t.contact_near_obj_s = pic.time_s;
    }
    if !t.consolidated {
        clear_sectors(t, cx, active, obj, out);
    }
    let cleared =
        t.sectors.iter().all(|s| s.cleared) || t.clearing.iter().all(|q| Commander::centroid(pic, *q).is_none());
    let on_obj = if t.clearing.is_empty() { d_obj < obj.radius_m } else { cleared && d_obj < obj.radius_m };
    if on_obj || t.consolidated {
        if !t.consolidated {
            t.consolidated = true;
            t.consolidated_s = pic.time_s;
            t.phase = Phase::Consolidate;
            if let Some(w) = words.consolidate {
                out.push(Order::CodeWord { word: w });
            }
            let n = active.len() as f64;
            for (k, (_, p)) in active.iter().enumerate() {
                if plan_of(*p).is_some_and(|pl| pl.plan.steps.iter().any(|s| s.id == OBJ_STEP || s.id >= TOWN_STEP)) {
                    continue; // on its way to its place on the objective already
                }
                let c = scheme::objective_slot(obj, coa.dir, k as f64 - (n - 1.0) / 2.0);
                out.push(Order::Occupy {
                    platoon: *p,
                    centre: c,
                    radius: obj.radius_m * 0.8,
                    facing: coa.dir,
                    hide: false,
                });
            }
        } else if !t.remounted
            && !t.clearing.is_empty()
            && let Some(u) = d.urban.as_ref()
            && pic.time_s - t.contact_near_obj_s.max(t.consolidated_s) >= u.remount_quiet_s.get()
        {
            // Consolidated and quiet: the squads walk back to their carriers and mount (B37;
            // ATP 3-21.71 ch. 3, reorganise, then mount).
            t.remounted = true;
            for (_, p) in active {
                let (Some((_, false)), Some((c, ..))) = (Commander::troops(pic, *p), Commander::centroid(pic, *p))
                else {
                    continue;
                };
                // Only carriers that have come up onto the objective.
                if dist(c, obj.centre) > obj.radius_m {
                    t.remounted = false;
                    continue;
                }
                let mut s = PlanStep::new(1, c);
                s.actions = vec![StepAction::Mount];
                out.push(Order::Plan { platoon: *p, plan: Plan { steps: vec![s] }, start: 1 });
            }
        }
        return;
    }

    // Carriers that meet the enemy closer than the dismount distance put their squads out where
    // they are (plan M8F1-INFANTRY-AI §4).
    let dm = d.infantry.dismount.attack_m.get();
    for &p in &assault {
        if t.early.contains(&p) {
            continue;
        }
        let (Some((_, true)), Some((c, ..)), Some(pl)) =
            (Commander::troops(pic, p), Commander::centroid(pic, p), plan_of(p))
        else {
            continue;
        };
        let Some(i) = pl.plan.index_of(DISMOUNT_STEP) else { continue };
        let point = pl.plan.steps[i].at;
        if pl.passed.contains(&DISMOUNT_STEP) || (pl.cursor_id == DISMOUNT_STEP && dist(c, point) < 150.0) {
            continue;
        }
        if !cx.fresh.iter().any(|f| dist(*f, c) <= dm) {
            continue;
        }
        let mut plan = pl.plan.clone();
        plan.steps[i].at = c;
        t.early.push(p);
        out.push(Order::Plan { platoon: p, plan, start: DISMOUNT_STEP });
    }

    // A known obstacle across the approach: plan the breach and re-issue the plans (TODO D10).
    if t.breach_obstacle.is_none()
        && let Some((o, lanes)) = plan_breach(cx, &assault, obj, &coa)
    {
        t.breach_obstacle = Some(o);
        t.breach = lanes;
        let stage = if t.assault_s.is_some() {
            Stage::Assault
        } else if t.deployed || t.sync_since_s.is_some() {
            Stage::AssaultPosition
        } else {
            Stage::Begin
        };
        send_attack(t, cx, active, obj, &coa, stage, None, out);
        return;
    }
    // Obscure the breach as the breach force closes on it (FM 3-34.2 SOSRA); suppression of the
    // enemy covering it goes first in the side's call for fire.
    if !t.breach_fired
        && let Some(b) = d.breach.as_ref()
        && let Some(lane) = t
            .breach
            .iter()
            .find(|l| Commander::centroid(pic, l.breacher).is_some_and(|(c, ..)| dist(c, l.at) < b.fires_at_m.get()))
    {
        t.breach_fired = true;
        let screen =
            crate::formation::slot_position(lane.at, lane.dir, (0.0, lane.depth_m / 2.0 + b.screen_beyond_m.get()));
        if let Some(fs) = d.fire_support.as_ref().filter(|f| f.smoke_volleys > 0)
            && let Some(bt) = pic.fire_support.iter().find(|bt| {
                bt.status == BatteryStatus::Ready
                    && bt.smoke_rounds > 0
                    && (bt.min_range_m..=bt.max_range_m).contains(&dist(bt.pos, screen))
            })
        {
            *last_call_s = pic.time_s;
            out.push(Order::CallFire { battery: bt.id, at: screen, volleys: fs.smoke_volleys, smoke: true });
        }
    }

    match t.assault_s {
        None => {
            let ap_m = coa::assault_distance(d);
            let in_pos = d.assault.as_ref().map_or(150.0, |a| a.in_position_m.get());
            let at_ap = |p: PlatoonId| {
                plan_of(p)
                    .is_some_and(|pl| (pl.cursor_id == AP_STEP && pl.waiting.is_some()) || pl.passed.contains(&AP_STEP))
                    || Commander::centroid(pic, p).is_some_and(|(c, ..)| dist(c, obj.centre) <= ap_m + in_pos)
            };
            let arrived = assault.iter().filter(|p| at_ap(**p)).count();
            if arrived > 0 && t.sync_since_s.is_none() {
                t.sync_since_s = Some(pic.time_s);
                t.phase = Phase::PreBattle;
            }
            let timeout = d.assault.as_ref().map_or(0.0, |a| a.sync_timeout_s.get());
            let late = t.sync_since_s.is_some_and(|s0| pic.time_s - s0 >= timeout);
            // FM 3-90 ch. 3: the assault crosses the line of departure together once the platoons
            // are in position; being fired on, or meeting the enemy on the march at battle range,
            // starts it at once.
            let marching = !t.deployed && t.sync_since_s.is_none();
            let go = cx.under_fire
                || (marching && (d_obj < d.battle_distance_m.get() || contact_near(d.battle_distance_m.get() + 500.0)))
                || (arrived > 0 && arrived == assault.len())
                || late;
            if go {
                t.assault_s = Some(pic.time_s);
                t.phase = Phase::Battle;
                if let Some(w) = words.assault {
                    out.push(Order::CodeWord { word: w });
                }
                if let Some(o) = Commander::smoke_mission(last_call_s, pic, d, lead) {
                    out.push(o);
                }
                return;
            }
            // Contact on the march: deploy straight to the assault positions (FM 100-2-1 ch. 5).
            if !t.deployed && contact_near(d.prebattle_distance_m.get()) {
                t.deployed = true;
                t.phase = Phase::PreBattle;
                let marching: Vec<PlatoonId> = active
                    .iter()
                    .map(|x| x.1)
                    .filter(|p| plan_of(*p).is_some_and(|pl| pl.cursor_id < AP_STEP))
                    .collect();
                send_attack(t, cx, active, obj, &coa, Stage::AssaultPosition, Some(&marching), out);
                return;
            }
            // Re-plan while marching when the picture has changed enough (TODO F1).
            if marching
                && let Some(cd) = d.coa.as_ref()
                && t.replans < cd.max_replans
                && pic.time_s - t.scored_s >= cd.replan_s.get()
            {
                t.scored_s = pic.time_s;
                let opts = attack_options(cx, active, axis, obj, lead);
                let cur = opts.iter().find(|o| o.method == coa.method).map_or(f64::NEG_INFINITY, |o| o.utility);
                if let Some(best) = opts.first()
                    && best.method != coa.method
                    && best.utility > cur + cd.replan_margin.get()
                {
                    t.replans += 1;
                    let best = best.clone();
                    send_attack(t, cx, active, obj, &best, Stage::Begin, None, out);
                    t.attack = Some(best);
                    return;
                }
            }
        }
        Some(s0) => {
            // A platoon that did not hear the word (jamming, or reaching its assault position
            // after it was sent) hears it again once; one still short of the assault after that
            // gets its plan again from the assault step.
            let behind: Vec<PlatoonId> =
                assault.iter().copied().filter(|p| plan_of(*p).is_some_and(|pl| pl.cursor_id <= AP_STEP)).collect();
            if let Some(w) = words.assault
                && t.assault_repeats == 0
                && pic.time_s - s0 >= 30.0
                && !behind.is_empty()
            {
                t.assault_repeats += 1;
                out.push(Order::CodeWord { word: w });
            } else if t.assault_repeats > 0 && pic.time_s - s0 >= 60.0 {
                let late: Vec<PlatoonId> = behind
                    .into_iter()
                    .filter(|p| {
                        t.reissued.iter().find(|(q, _)| q == p).is_none_or(|(_, s)| pic.time_s - s >= ORDER_TIMEOUT_S)
                    })
                    .collect();
                if !late.is_empty() {
                    send_attack(t, cx, active, obj, &coa, Stage::Assault, Some(&late), out);
                }
            }
        }
    }

    // A platoon whose plan was dropped (a route that failed) gets it again.
    let stage = if t.assault_s.is_some() {
        Stage::Assault
    } else if t.deployed || t.sync_since_s.is_some() {
        Stage::AssaultPosition
    } else {
        Stage::Begin
    };
    let idle: Vec<PlatoonId> = active
        .iter()
        .map(|x| x.1)
        .filter(|p| {
            pic.platoon(*p).is_some_and(|v| {
                v.plan.is_none()
                    && v.idle
                    && !v.held
                    && ![SBF_STEP, OBJ_STEP, DISMOUNT_STEP].iter().any(|s| v.plan_done.contains(s))
                    && !v.plan_done.iter().any(|s| *s >= TOWN_STEP)
            }) && t.reissued.iter().find(|(q, _)| q == p).is_none_or(|(_, s)| pic.time_s - s >= ORDER_TIMEOUT_S)
        })
        .collect();
    if !idle.is_empty() {
        send_attack(t, cx, active, obj, &coa, stage, Some(&idle), out);
    }
}

/// The breach of the first known enemy obstacle that closes the approach (TODO D10; FM 3-34.2
/// (2000) ch. 2, ATP 3-90.4 (2016) ch. 3): each assault platoon that can breach it (a plough,
/// roller, line charge, engineers; a bridge layer at a gap it spans, a blade at a ditch or
/// abatis; TODO D13) gets a lane where its own approach crosses the obstacle, at least one lane
/// per attack (FM 90-13 (1998) ch. 4: the bridge layer moves with the force that meets the gap). None without a breach force: the platoons then meet
/// the obstacle with their drill (bypass).
fn plan_breach(
    cx: &Ctx,
    assault: &[PlatoonId],
    obj: &ObjectiveDef,
    coa: &AttackCoa,
) -> Option<(u32, Vec<scheme::BreachLane>)> {
    let (pic, d) = (cx.pic, cx.d);
    d.breach.as_ref()?;
    let n = assault.len() as f64;
    let ap_m = coa::assault_distance(d);
    let lines: Vec<(PlatoonId, Vec2, Vec2)> = assault
        .iter()
        .enumerate()
        .map(|(k, p)| {
            let lateral = k as f64 - (n - 1.0) / 2.0;
            let from = crate::formation::slot_position(obj.centre, coa.dir, (lateral * PREBATTLE_SPREAD_M, -ap_m));
            (*p, from, scheme::objective_slot(obj, coa.dir, lateral))
        })
        .collect();
    // A unit of platoon `p`: one of its vehicles, or a squad riding in one.
    let of_p = |u: &crate::picture::OwnUnit, p: PlatoonId| {
        u.platoon == Some(p)
            || u.squad
                .as_ref()
                .and_then(|s| s.carrier)
                .and_then(|c| pic.own.iter().find(|v| v.id == c))
                .is_some_and(|v| v.platoon == Some(p))
    };
    // A working kit of the platoon that opens a lane in `o` (TODO D13: the kit kind is in the
    // picture, so a bridge layer goes to a gap and a plough to a minefield).
    let kit_for = |p: PlatoonId, o: &crate::picture::ObstacleView| {
        pic.own.iter().any(|u| {
            u.platoon == Some(p)
                && matches!(u.condition, Condition::Operational | Condition::FirepowerKill)
                && u.kit_ability.is_some_and(|k| k.reduces(o))
        })
    };
    // What a platoon carries makes it a breach force (TODO D13e): a kit for the obstacle, or
    // engineer squads in it or riding in its carriers. Its current ON OBSTACLE setting is not
    // enough: a march leg may have set it to bypass.
    let equipped = |p: PlatoonId, o: &crate::picture::ObstacleView| {
        kit_for(p, o)
            || (o.hand_breach
                && pic.own.iter().any(|u| {
                    of_p(u, p)
                        && u.condition != Condition::Destroyed
                        && u.squad.as_ref().is_some_and(|s| s.engineer && !s.ineffective)
                }))
    };
    let placed = |p: &PlatoonId| Commander::centroid(pic, *p).is_some();
    // The obstacle met first on the approach that the force can open: by hand or kit as before,
    // or a gap a bridge layer spans and ground a blade clears (TODO D13).
    let along = |q: Vec2| libm::sin(coa.dir) * (q[0] - obj.centre[0]) + libm::cos(coa.dir) * (q[1] - obj.centre[1]);
    let o = pic
        .obstacles
        .iter()
        .filter(|o| {
            !o.own && o.blocks && (o.breachable || assault.iter().filter(|p| placed(p)).any(|p| kit_for(*p, o)))
        })
        .filter_map(|o| {
            let hit =
                lines.iter().filter_map(|(_, a, b)| scheme::crossing(*a, *b, &o.points)).map(along).reduce(f64::min)?;
            Some((o, hit))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))?
        .0;
    let breachers: Vec<PlatoonId> = assault
        .iter()
        .copied()
        .filter(|p| {
            equipped(*p, o)
                || (o.breachable && pic.platoon(*p).is_some_and(|v| v.obstacle_reaction == ObstacleReaction::Breach))
        })
        .filter(placed)
        .collect();
    if breachers.is_empty() {
        return None;
    }
    // Lanes go to the platoons with a plough, roller, line charge, bridge or blade for it where
    // there are any: manual reduction is the slowest method (FM 3-34.2 (2000) ch. 2, reduction
    // methods). The others overwatch and follow through the nearest lane, their engineers kept
    // for what the vehicles cannot reduce.
    let kitted: Vec<PlatoonId> = breachers.iter().copied().filter(|p| kit_for(*p, o)).collect();
    let breachers = if kitted.is_empty() { breachers } else { kitted };
    let centre =
        scheme::crossing(crate::formation::slot_position(obj.centre, coa.dir, (0.0, -ap_m)), obj.centre, &o.points);
    let lanes: Vec<scheme::BreachLane> = breachers
        .iter()
        .filter_map(|p| {
            let (_, a, b) = lines.iter().find(|l| l.0 == *p)?;
            let at = scheme::crossing(*a, *b, &o.points)
                .or(centre)
                .or_else(|| lines.iter().find_map(|(_, a, b)| scheme::crossing(*a, *b, &o.points)))?;
            Some(scheme::BreachLane { breacher: *p, at, dir: coa.dir, depth_m: o.width_m })
        })
        .collect();
    (!lanes.is_empty()).then_some((o.id, lanes))
}

/// The defence courses of action for the task's position, best first (TODO F1).
fn defend_options(
    cx: &Ctx,
    active: &[(usize, PlatoonId)],
    bp: &BattlePosition,
    alternates: &[BattlePosition],
) -> Vec<DefendCoa> {
    let Some(cd) = cx.d.coa.as_ref() else { return Vec::new() };
    let (_, own) = task_strength(cx.pic, active);
    coa::defend_options(&DefendInput { g: cx.g, pic: cx.pic, coa: cd, bp, alternates, platoons: active.len(), own })
}

/// Split the platoons between the battle position and the depth position (in depth: the rear
/// half, FM 3-90 ch. 6), and order them onto both.
fn defend_layout(t: &mut TaskState, active: &[(usize, PlatoonId)], coa: &DefendCoa, out: &mut Vec<Order>) {
    t.depth.clear();
    let mut fwd = active.to_vec();
    if let Some(deep) = &coa.depth {
        let keep = active.len().div_ceil(2);
        let rear = fwd.split_off(keep);
        t.depth = rear.iter().map(|x| x.1).collect();
        for (p, c, f) in Commander::bp_slots(&rear, deep) {
            out.push(Order::Occupy { platoon: p, centre: c, radius: deep.radius_m, facing: f, hide: false });
        }
    }
    for (p, c, f) in Commander::bp_slots(&fwd, &coa.primary) {
        out.push(Order::Occupy { platoon: p, centre: c, radius: coa.primary.radius_m, facing: f, hide: false });
    }
}

/// Plans for a hide position (F8) and the battle position in front of it: wait turret-down until
/// the enemy is near or fire comes in, then move up and set hull-down (ATP 3-20.15 ch. 5).
fn hide_plan(hide: Vec2, bp: Vec2, pos: &BattlePosition, until_m: f64, p: PlatoonId) -> Plan {
    use crate::picture::{ConditionSet, TriggerCondition};
    let f = pos.facing_deg.to_radians();
    let mut h = PlanStep::new(1, hide);
    h.actions = vec![StepAction::OccupyBp { radius_m: pos.radius_m, facing: f, kind: PositionKind::TurretDown }];
    h.wait = Some(ConditionSet {
        all: false,
        conditions: vec![
            TriggerCondition::ContactWithin { platoon: p, range_m: until_m },
            TriggerCondition::UnderFire { platoon: p },
        ],
    });
    let mut s = PlanStep::new(2, bp);
    s.actions = vec![StepAction::OccupyBp { radius_m: pos.radius_m, facing: f, kind: PositionKind::HullDown }];
    Plan { steps: vec![h, s] }
}

/// Reconnaissance plan (FM 3-98): along the axis in traveling overwatch, the platoon `off` m to
/// the side, then set in the observation position.
fn recon_plan(axis: &[Vec2], observe: Vec2, observe_r: f64, facing: f64, off: f64, d: &DoctrinePack) -> Plan {
    let leg = LegSettings {
        formation: Some(d.march_formation),
        technique: Some(Technique::TravelingOverwatch),
        ..LegSettings::default()
    };
    let mut steps: Vec<PlanStep> = axis
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let mut s = PlanStep::new(i as u16 + 1, [w[0] + off, w[1]]);
            s.leg = leg.clone();
            s
        })
        .collect();
    let mut s = PlanStep::new(steps.len() as u16 + 1, observe);
    s.leg = leg;
    s.actions = vec![StepAction::OccupyBp { radius_m: observe_r, facing, kind: PositionKind::HullDown }];
    steps.push(s);
    Plan { steps }
}

/// A point to pass the enemy at `enemy` by, `clearance` m to the side of the line from `from`,
/// on the side he cannot see (else the left) (FM 3-98 ch. 4: bypass criteria and route).
fn bypass_point(g: &Ground, from: Vec2, enemy: Vec2, clearance: f64) -> Vec2 {
    let b = crate::drive::bearing(from, enemy);
    let m = &g.map.manifest;
    let on_map = |p: Vec2| [p[0].clamp(100.0, m.width_m() - 100.0), p[1].clamp(100.0, m.height_m() - 100.0)];
    let left = on_map(crate::formation::slot_position(enemy, b, (-clearance, 0.0)));
    let right = on_map(crate::formation::slot_position(enemy, b, (clearance, 0.0)));
    let seen = |p: Vec2| {
        let s = terrain::los::sight(g, enemy, 2.4, p, &[2.2]);
        s.any() && s.transmittance > 0.2
    };
    if seen(left) && !seen(right) { right } else { left }
}
