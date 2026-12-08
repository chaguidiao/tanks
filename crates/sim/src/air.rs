//! Air support and air defence (docs/plans/AIR-SUPPORT.md): manned attack aircraft and attack
//! helicopters as side assets, and the crewed air defence that engages them.
//!
//! - Assets are scenario items of a side, like batteries (`SideDef.air_support`). Their aircraft
//!   are World entities with an `air` component (decision #1): helicopters are over the battle for
//!   their whole sortie, jets only during their attack passes. An aircraft not over the battle is
//!   `mounted` (not seen, not shot at). Each resolves to a plain `VehicleDef` target, so sensors,
//!   gunnery and damage need no second code path.
//! - Flight is kinematic (decision #2): speed, height above ground and turn limits, terrain
//!   following at a data clearance; no aerodynamics.
//! - Requests (decision #3, #4) cross the side's net like any order, then the asset's response
//!   time runs. Close air support follows JP 3-09.3 (immediate request, marks, danger close,
//!   abort) and the low-level attack of FM 90-21 (1983) (ingress low, pop-up, dive, release,
//!   egress low). Attack helicopters attack by fire from a battle position (FM 1-112 (1997),
//!   FM 3-04.126 (2007): holding area, battle and firing positions, unmask, engage, remask, shift).
//! - Air defence (decision #7) engages under its weapons control status (FM 44-100: weapons
//!   free / tight / hold); radar or optical acquisition, reaction time, gun bursts with a hit
//!   chance by slant range, missiles with a time of flight, flares (decision #8 outcomes).
//!
//! Every draw comes from the `air` stream, which nothing else uses, so scenarios without air
//! assets or air defence keep their hashes (plan §10).

use ai::picture::{
    AirAssetView, AirMark, AirRequest, AirStatus, AircraftView, Condition, PlatoonId, SideId, WeaponsStatus,
};
use rand_chacha::ChaCha8Rng;
use sim_data::{AirGuidance, AirModel, AirWeaponDef, AirWeaponKind, AmmoDef, DataSet, DeliveryMode, VehicleDef};
use terrain::ground::Ground;
use terrain::hash::StableHasher;
use terrain::los::sight;

use crate::command::{AirDeny, AirReport, Event, KillKind};
use crate::gunnery::{Effect, Projectile, ShotGeometry, Threat};
use crate::picture::gauss;
use crate::sensors::uniform;
use crate::world::World;
use crate::{DT, Vec2, dist};

/// Air decisions run at 1 Hz; movement every tick.
const DECIDE_EVERY: u64 = crate::PLATOON_AI_EVERY;
/// A jet leaves the map this far from its target after its pass (m).
const EGRESS_M: f64 = 5000.0;
/// Helicopters stay masked at least this long at a firing position (s).
const MASKED_MIN_S: f64 = 8.0;
/// An unmasked helicopter that has seen nothing to shoot for this long remasks (s).
const IDLE_UNMASKED_S: f64 = 20.0;
/// Suppression on a hovering helicopter that makes it remask at once (FM 1-112: break off under
/// effective fire).
const REMASK_SUPPRESSION: f64 = 0.3;
/// Helicopters cruise at transit speed until this far from their battle position (m), then fly
/// nap of the earth.
const NOE_FROM_M: f64 = 4000.0;
/// The approach point behind a firing position (m), and how far behind it the helicopter must be
/// before it turns in (TODO AS11).
const APPROACH_BEHIND_M: f64 = 1000.0;
const APPROACH_IN_M: f64 = 400.0;

/// Sky contrast and cue factors of a target that is an aircraft (detection).
#[derive(Debug, Clone, Copy)]
pub struct AirLook {
    pub sky_contrast: f64,
    pub rotor_cue: f64,
    pub jet_cue: f64,
}

impl AirLook {
    pub fn of(m: &AirModel) -> Self {
        Self { sky_contrast: m.sky_contrast.get(), rotor_cue: m.rotor_cue.get(), jet_cue: m.jet_cue.get() }
    }
}

/// What a helicopter is doing (plan §4.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HeliPhase {
    /// At its base or holding area, off the battle.
    Out,
    /// Flying to firing position `pos`.
    Inbound { pos: usize },
    /// Masked at firing position `pos` since `since` (tick).
    Masked { pos: usize, since: u64 },
    /// Up at firing position `pos` since `since`; shots it had fired when it came up.
    Up { pos: usize, since: u64, shots0: u32, last_target: u64 },
    /// Back down, then shift to firing position `next`.
    Down { pos: usize, next: usize },
    /// Flying home.
    Home,
}

/// A jet's attack pass (plan §3.2): straight run-in on `dir` at `target`, then egress.
#[derive(Debug, Clone, PartialEq)]
pub struct Pass {
    pub target: Vec2,
    /// Unit vector of the run-in.
    pub dir: Vec2,
    /// Store index (into `AirState::stores`) to release.
    pub store: usize,
    pub released: bool,
    /// Egress heading (compass rad) after release.
    pub egress: f64,
    /// Tick of release (or of the abort): the aircraft leaves the map some time after it.
    pub off_at: Option<u64>,
}

/// Flight state of one aircraft (`World::air`).
#[derive(Debug, Clone, PartialEq)]
pub struct AirState {
    /// Index of its asset.
    pub asset: usize,
    pub fixed_wing: bool,
    /// Over the battle: seen and shot at.
    pub active: bool,
    /// Height of its lowest point above the ground (m).
    pub alt: f64,
    pub speed: f64,
    /// Hit and returning (a mission kill): out for the battle.
    pub damaged: bool,
    pub heli: HeliPhase,
    pub pass: Option<Pass>,
    /// Jets: stores carried as (sim ammo index, count), from the load preset.
    pub stores: Vec<(usize, u32)>,
    /// Shots fired by a helicopter this sortie (from its gun stock).
    pub shots: u32,
}

impl AirState {
    pub(crate) fn hash_into(&self, h: &mut StableHasher) {
        h.u8(self.active as u8);
        h.f64(self.alt);
        h.f64(self.speed);
        h.u8(self.damaged as u8);
        h.u8(match self.heli {
            HeliPhase::Out => 0,
            HeliPhase::Inbound { .. } => 1,
            HeliPhase::Masked { .. } => 2,
            HeliPhase::Up { .. } => 3,
            HeliPhase::Down { .. } => 4,
            HeliPhase::Home => 5,
        });
        for &(_, n) in &self.stores {
            h.u32(n);
        }
        h.u8(self.pass.as_ref().is_some_and(|p| p.released) as u8);
    }

    /// Unmasked at a firing position: the crew can see, shoot and guide a missile.
    pub fn up(&self) -> bool {
        matches!(self.heli, HeliPhase::Up { .. })
    }
}

/// One air defence weapon on a vehicle or a team.
#[derive(Debug, Clone)]
pub struct AdWeapon {
    pub def: AirWeaponDef,
    pub rounds: u32,
    pub ready_tick: u64,
}

/// Air defence state of a vehicle or a missile team (`World::air_defence`; plan §5).
#[derive(Debug, Clone)]
pub struct AdState {
    pub weapons: Vec<AdWeapon>,
    /// Search radar: (range, minimum target height above ground).
    pub radar: Option<(f64, f64)>,
    pub reaction_s: f64,
    /// Aircraft engaged and the tick it was acquired.
    pub target: Option<(usize, u64)>,
    /// Missile team: halted since this tick (set-up time runs from it).
    pub halted_since: Option<u64>,
}

impl AdState {
    pub(crate) fn hash_into(&self, h: &mut StableHasher) {
        for w in &self.weapons {
            h.u32(w.rounds);
            h.u64(w.ready_tick);
        }
        h.u64(self.target.map_or(u64::MAX, |t| t.0 as u64));
    }
}

/// An asset's state (plan §2.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AssetState {
    OnCall,
    /// Tasked; over the battle (jets: at the first pass) at `at` (tick).
    EnRoute {
        at: u64,
    },
    /// Over the battle until `until` (tick, end of playtime).
    OnStation {
        until: u64,
    },
    Returning,
    Rearming {
        until: u64,
    },
    Spent,
    Lost,
}

/// An air asset of a side (`SideDef.air_support`).
#[derive(Debug, Clone)]
pub struct Asset {
    pub side: SideId,
    pub callsign: String,
    /// Index into `DataSet::aircraft`.
    pub aircraft: usize,
    pub fixed_wing: bool,
    pub load: String,
    /// World indices of its aircraft.
    pub members: Vec<usize>,
    pub state: AssetState,
    pub sorties_left: u32,
    pub from_tick: u64,
    pub until_tick: Option<u64>,
    pub response_s: f64,
    pub base: Vec2,
    pub task: Option<AirRequest>,
    /// Jets: passes left per aircraft in this sortie; tick of the next pass.
    pub passes_left: u32,
    pub next_pass: Option<u64>,
    /// Helicopter firing positions of the task.
    pub positions: Vec<Vec2>,
    /// Aircraft shot down, and damaged (out for the battle).
    pub lost: u32,
    pub damaged: u32,
    /// Initial stores per aircraft (refilled on rearming).
    pub full: Vec<(usize, u32)>,
    pub gun_full: Vec<u32>,
    /// Check fire already reported for battery `n` in this window.
    pub check_fire_sent: Vec<u32>,
    /// ON STATION reported for the present task.
    pub on_station_sent: bool,
    /// Tick of the pass a smoke marking round was last called for (plan §3.3).
    pub marked_pass: Option<u64>,
}

impl Asset {
    /// A pass that wants a smoke marking round: its target and the tick the pass starts (the
    /// flight's arrival, or its next pass on station).
    pub fn mark_wanted(&self) -> Option<(Vec2, u64)> {
        let Some(AirRequest::Cas { target, mark: AirMark::Smoke, .. }) = self.task else { return None };
        let due = match self.state {
            AssetState::EnRoute { at } if self.fixed_wing => at,
            AssetState::OnStation { .. } if self.fixed_wing && self.passes_left > 0 => self.next_pass?,
            _ => return None,
        };
        (self.marked_pass != Some(due)).then_some((target, due))
    }
}

/// An air defence missile in flight.
#[derive(Debug, Clone, PartialEq)]
pub struct AdMissile {
    pub shooter: usize,
    pub target: usize,
    pub impact_tick: u64,
    pub p: f64,
    pub guidance: AirGuidance,
    pub penetration: f64,
}

/// A bomb or rocket burst due at `tick` (handled with the artillery bursts).
#[derive(Debug, Clone, PartialEq)]
pub struct AirBurst {
    pub tick: u64,
    pub side: SideId,
    pub pos: Vec2,
    /// Radius scale against the artillery shell's effects (cube root of the charge ratio).
    pub scale: f64,
}

/// An attack from the air on ground units: where it struck, from which bearing, by what.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AttackMark {
    pub pos: Vec2,
    /// Compass rad the attack came from (seen from the target).
    pub from: Vec2,
    pub helicopters: bool,
    pub side: SideId,
}

/// All air assets, air defence missiles in flight and pending bursts.
#[derive(Debug, Clone, Default)]
pub struct Air {
    pub assets: Vec<Asset>,
    pub missiles: Vec<AdMissile>,
    pub bursts: Vec<AirBurst>,
    /// Attacks this tick, for the react-to-air-attack drill.
    pub attacks: Vec<AttackMark>,
    /// Any air defence on the map.
    pub has_ad: bool,
}

/// What the air step needs from the sim.
pub struct Ctx<'a> {
    pub world: &'a mut World,
    pub vehicles: &'a [VehicleDef],
    pub ammo: &'a [AmmoDef],
    pub loadouts: &'a [Vec<usize>],
    pub data: &'a DataSet,
    pub map: &'a terrain::BakedMap,
    pub tick: u64,
    pub rng: &'a mut ChaCha8Rng,
    pub events: &'a mut Vec<Event>,
    pub projectiles: &'a mut Vec<Projectile>,
    /// Per side: own unit positions as the side's picture shows them (danger close).
    pub own: &'a [Vec<Vec2>],
    /// Per side: fresh enemy contacts in the picture as (position, infantry, air defence): the
    /// run-in avoids known air defence, the store suits what is reported at the target.
    pub contacts: &'a [Vec<(Vec2, bool, bool)>],
    /// Smoke clouds (position, side unknown: any cloud near the target marks it).
    pub smoke: &'a [Vec2],
    /// Per side: equipment year.
    pub years: &'a [i32],
    /// Fratricide option: aircrew may take an own vehicle for the target.
    pub fratricide: bool,
}

fn ticks(s: f64) -> u64 {
    (s / DT).ceil() as u64
}

fn bearing(from: Vec2, to: Vec2) -> f64 {
    libm::atan2(to[0] - from[0], to[1] - from[1])
}

fn unit(a: f64) -> Vec2 {
    [libm::sin(a), libm::cos(a)]
}

impl Air {
    /// Assets and their aircraft (spawned after every other unit, so scenarios without air keep
    /// their entity ids), and the air defence state of vehicles and teams.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        scenario: &sim_data::ScenarioDef,
        data: &DataSet,
        world: &mut World,
        vehicles: &mut Vec<VehicleDef>,
        loadouts: &mut Vec<Vec<usize>>,
        ammo: &mut Vec<AmmoDef>,
        squads: &[sim_data::SquadDef],
        map: &terrain::BakedMap,
        years: &[i32],
    ) -> Result<Self, String> {
        let mut air = Air::default();
        // Air defence on vehicles and teams, weapons in service at the side's date.
        for k in 0..world.len() {
            let year = years[world.side[k].0 as usize];
            let (weapons, radar, reaction): (Vec<&AirWeaponDef>, Option<(f64, f64)>, f64) =
                match (world.vehicle[k], world.squad[k].as_ref()) {
                    (Some(vi), _) => match vehicles[vi].air_defence.as_ref() {
                        Some(ad) => (
                            ad.weapons.iter().filter(|w| w.in_service.contains(year)).collect(),
                            ad.radar
                                .as_ref()
                                .filter(|r| r.in_service.contains(year))
                                .map(|r| (r.range_m.get(), r.min_alt_m.get())),
                            ad.reaction_s.get(),
                        ),
                        None => continue,
                    },
                    (None, Some(s)) => {
                        let w: Vec<_> = squads[s.def].anti_air.iter().filter(|w| w.in_service.contains(year)).collect();
                        (w, None, 0.0)
                    }
                    _ => continue,
                };
            if weapons.is_empty() {
                continue;
            }
            world.air_defence[k] = Some(AdState {
                weapons: weapons
                    .into_iter()
                    .map(|w| AdWeapon { def: w.clone(), rounds: w.rounds, ready_tick: 0 })
                    .collect(),
                radar,
                reaction_s: reaction,
                target: None,
                halted_since: None,
            });
            air.has_ad = true;
        }
        let g = Ground::new(map, &data.terrain);
        for (si, side) in scenario.sides.iter().enumerate() {
            let year = years[si];
            for a in &side.air_support {
                let ai = data
                    .aircraft
                    .iter()
                    .position(|x| x.id == a.aircraft)
                    .ok_or_else(|| format!("{}: unknown aircraft '{}'", a.callsign, a.aircraft))?;
                let ad = &data.aircraft[ai];
                if !ad.in_service.contains(year) {
                    return Err(format!("{}: {} is not in service in {year}", a.callsign, ad.name));
                }
                let load = ad
                    .load_for(a.load.as_deref(), year)
                    .ok_or_else(|| format!("{}: no load for {} in {year}", a.callsign, ad.name))?;
                let vdef = ad.to_vehicle(load);
                let vi = match vehicles.iter().position(|v| v.id == vdef.id) {
                    Some(i) => i,
                    None => {
                        let mut lo = Vec::new();
                        for l in &vdef.armament.load {
                            let round = data.ammo(&l.ammo).ok_or_else(|| format!("{}: no ammunition", vdef.id))?;
                            lo.push(match ammo.iter().position(|x| x.id == round.id) {
                                Some(i) => i,
                                None => {
                                    ammo.push(round.clone());
                                    ammo.len() - 1
                                }
                            });
                        }
                        loadouts.push(lo);
                        vehicles.push(vdef);
                        vehicles.len() - 1
                    }
                };
                let fixed_wing = ad.kind == sim_data::AirKind::FixedWing;
                let stock: Vec<u32> = vehicles[vi]
                    .armament
                    .load
                    .iter()
                    .map(|l| if data.ammo(&l.ammo).is_some_and(|x| x.in_service.contains(year)) { l.count } else { 0 })
                    .collect();
                let full: Vec<(usize, u32)> =
                    loadouts[vi].iter().zip(&stock).filter(|(_, n)| **n > 0).map(|(&i, &n)| (i, n)).collect();
                let asset = air.assets.len();
                let mut members = Vec::new();
                for n in 0..a.count.max(1) {
                    let cs = format!("{}{}", a.callsign, n + 1);
                    let z = g.height(
                        a.base[0].clamp(0.0, map.manifest.width_m()),
                        a.base[1].clamp(0.0, map.manifest.height_m()),
                    );
                    world.spawn_vehicle(SideId(si as u8), &cs, vi, &vehicles[vi], a.base, z, 0.0, year, stock.clone());
                    let k = world.len() - 1;
                    world.mobility[k] = None;
                    world.ai[k] = None;
                    world.coax[k] = None;
                    world.weapons[k] = WeaponsStatus::Hold;
                    if fixed_wing {
                        world.gun[k] = None;
                    }
                    world.air[k] = Some(AirState {
                        asset,
                        fixed_wing,
                        active: false,
                        alt: 0.0,
                        speed: 0.0,
                        damaged: false,
                        heli: HeliPhase::Out,
                        pass: None,
                        stores: if fixed_wing { full.clone() } else { Vec::new() },
                        shots: 0,
                    });
                    members.push(k);
                }
                air.assets.push(Asset {
                    side: SideId(si as u8),
                    callsign: a.callsign.clone(),
                    aircraft: ai,
                    fixed_wing,
                    load: load.name.clone(),
                    members,
                    state: AssetState::OnCall,
                    sorties_left: a.sorties.max(1),
                    from_tick: ticks(a.from_s),
                    until_tick: a.until_s.map(ticks),
                    response_s: a.response_s.unwrap_or(ad.flight.response_s.get()),
                    base: a.base,
                    task: None,
                    passes_left: 0,
                    next_pass: None,
                    positions: Vec::new(),
                    lost: 0,
                    damaged: 0,
                    full,
                    gun_full: stock,
                    check_fire_sent: Vec::new(),
                    on_station_sent: false,
                    marked_pass: None,
                });
            }
        }
        Ok(air)
    }

    pub fn is_empty(&self) -> bool {
        self.assets.is_empty() && !self.has_ad
    }

    pub fn hash_into(&self, h: &mut StableHasher) {
        for a in &self.assets {
            h.u8(match a.state {
                AssetState::OnCall => 0,
                AssetState::EnRoute { .. } => 1,
                AssetState::OnStation { .. } => 2,
                AssetState::Returning => 3,
                AssetState::Rearming { .. } => 4,
                AssetState::Spent => 5,
                AssetState::Lost => 6,
            });
            h.u32(a.sorties_left);
            h.u32(a.passes_left);
            h.u64(a.next_pass.unwrap_or(u64::MAX));
            h.u32(a.lost);
            h.u32(a.damaged);
            h.u64(a.marked_pass.unwrap_or(u64::MAX));
        }
        for m in &self.missiles {
            h.u64(m.target as u64);
            h.u64(m.impact_tick);
        }
        h.u64(self.bursts.len() as u64);
    }

    fn report(ctx: &mut Ctx, a: &Asset, id: usize, report: AirReport) {
        ctx.events.push(Event::Air { side: a.side, asset: id as u32, report });
    }

    /// Aircraft of the asset still able to fly a mission.
    fn fit(world: &World, a: &Asset) -> Vec<usize> {
        a.members
            .iter()
            .copied()
            .filter(|&k| world.alive(k) && !world.air[k].as_ref().is_some_and(|s| s.damaged))
            .collect()
    }

    /// Largest risk-estimate distance of the stores the asset carries (m).
    fn risk(ctx: &Ctx, a: &Asset) -> f64 {
        a.full.iter().filter_map(|&(i, _)| ctx.ammo[i].delivery.as_ref()).map(|d| d.risk_m.get()).fold(0.0, f64::max)
    }

    /// A request arrives over the net (plan §3.1, §4.1).
    pub fn request(&mut self, ctx: &mut Ctx, side: SideId, id: u32, req: AirRequest) {
        let i = id as usize;
        let Some(a) = self.assets.get(i).filter(|a| a.side == side) else { return };
        let tick = ctx.tick;
        let deny = |ctx: &mut Ctx, a: &Asset, d| Self::report(ctx, a, i, AirReport::Denied(d));
        let wrong = match &req {
            AirRequest::Cas { .. } => !a.fixed_wing,
            AirRequest::AttackByFire { .. } => a.fixed_wing,
        };
        if wrong {
            return deny(ctx, a, AirDeny::WrongTask);
        }
        if tick < a.from_tick || a.until_tick.is_some_and(|u| tick >= u) {
            return deny(ctx, a, AirDeny::NotAvailable);
        }
        match a.state {
            AssetState::Spent | AssetState::Lost => return deny(ctx, a, AirDeny::Spent),
            AssetState::Rearming { .. } | AssetState::Returning => return deny(ctx, a, AirDeny::Rearming),
            _ => {}
        }
        if Self::fit(ctx.world, a).is_empty() {
            return deny(ctx, a, AirDeny::Spent);
        }
        if matches!(req, AirRequest::Cas { mark: AirMark::Laser, .. }) && !laser_in_service(ctx, side) {
            return deny(ctx, a, AirDeny::NoLaser);
        }
        // Danger close (ATP 3-09.32 risk-estimate distance at 0.1 % PI; JP 3-09.3): refused
        // unless the commander accepts it.
        if let AirRequest::Cas { target, danger_close: false, .. } = &req {
            let r = Self::risk(ctx, a);
            if ctx.own[side.0 as usize].iter().any(|p| dist(*p, *target) < r) {
                return deny(ctx, a, AirDeny::DangerClose);
            }
        }
        let brief = ctx.data.air.brief_s.get();
        let a = &mut self.assets[i];
        let eta_s = match a.state {
            AssetState::OnStation { .. } => brief,
            AssetState::EnRoute { at } => (at.saturating_sub(tick)) as f64 * DT,
            _ => a.response_s,
        };
        match a.state {
            AssetState::OnCall => a.state = AssetState::EnRoute { at: tick + ticks(eta_s) },
            AssetState::OnStation { .. } if a.fixed_wing => a.next_pass = Some(tick + ticks(brief)),
            _ => {}
        }
        a.task = Some(req.clone());
        a.check_fire_sent.clear();
        a.on_station_sent = false;
        if let AirRequest::AttackByFire { centre, radius_m, bp } = req {
            a.positions = firing_positions(ctx, a, centre, radius_m, bp);
            // On station already: shift to the new positions.
            for &k in &a.members.clone() {
                if let Some(s) = ctx.world.air[k].as_mut()
                    && s.active
                    && !s.damaged
                {
                    s.heli = HeliPhase::Inbound { pos: 0 };
                }
            }
        }
        let a = &self.assets[i];
        Self::report(ctx, a, i, AirReport::Accepted { eta_s });
    }

    /// ABORT (JP 3-09.3): no release on the pass in progress; the flight stays on station.
    pub fn abort(&mut self, ctx: &mut Ctx, side: SideId, id: u32) {
        let i = id as usize;
        let Some(a) = self.assets.get_mut(i).filter(|a| a.side == side && a.fixed_wing) else { return };
        a.task = None;
        a.next_pass = None;
        for &k in &a.members {
            if let Some(s) = ctx.world.air[k].as_mut()
                && let Some(p) = s.pass.as_mut()
            {
                p.released = true; // nothing more to release on this pass
                p.off_at.get_or_insert(ctx.tick);
            }
        }
        if let AssetState::EnRoute { .. } = a.state {
            a.state = AssetState::OnCall;
        }
        let a = &self.assets[i];
        Self::report(ctx, a, i, AirReport::Aborted);
    }

    /// RETURN: the helicopters leave; a jet flight goes home.
    pub fn return_home(&mut self, ctx: &mut Ctx, side: SideId, id: u32) {
        let i = id as usize;
        let Some(a) = self.assets.get(i).filter(|a| a.side == side) else { return };
        if matches!(a.state, AssetState::OnStation { .. } | AssetState::EnRoute { .. }) {
            self.go_home(ctx, i, AirReport::Returning);
        }
    }

    fn go_home(&mut self, ctx: &mut Ctx, i: usize, why: AirReport) {
        let a = &mut self.assets[i];
        a.task = None;
        a.next_pass = None;
        a.positions.clear();
        a.state = AssetState::Returning;
        for &k in &a.members {
            if let Some(s) = ctx.world.air[k].as_mut() {
                if s.active && !s.fixed_wing {
                    s.heli = HeliPhase::Home;
                }
                ctx.world.weapons[k] = WeaponsStatus::Hold;
            }
        }
        let a = &self.assets[i];
        Self::report(ctx, a, i, why);
    }

    /// One tick of every asset and aircraft.
    pub fn step(&mut self, ctx: &mut Ctx) {
        self.attacks.clear();
        let tick = ctx.tick;
        let decide = tick.is_multiple_of(DECIDE_EVERY);
        for i in 0..self.assets.len() {
            // Losses: shot down or damaged aircraft leave the asset.
            if decide {
                self.account_losses(ctx, i);
            }
            let a = &self.assets[i];
            match a.state {
                AssetState::EnRoute { at } if tick >= at => {
                    let ad = &ctx.data.aircraft[a.aircraft];
                    let until = tick + ticks(ad.flight.playtime_s.get());
                    let a = &mut self.assets[i];
                    a.state = AssetState::OnStation { until };
                    if a.fixed_wing {
                        a.passes_left = ad.flight.passes.max(1);
                        a.next_pass = Some(tick);
                    } else {
                        for &k in &a.members {
                            if let Some(s) = ctx.world.air[k].as_mut()
                                && ctx.world.condition[k] != Condition::Destroyed
                                && !s.damaged
                            {
                                s.active = true;
                                s.alt = ad.flight.clearance_m.get();
                                s.heli = HeliPhase::Inbound { pos: 0 };
                            }
                        }
                    }
                }
                AssetState::OnStation { until } if decide => {
                    let fit = Self::fit(ctx.world, a);
                    let empty = if a.fixed_wing {
                        fit.iter().all(|&k| ctx.world.air[k].as_ref().is_none_or(|s| s.stores.iter().all(|x| x.1 == 0)))
                    } else {
                        fit.iter().all(|&k| ctx.world.gun[k].as_ref().is_none_or(|g| g.rounds() == 0))
                    };
                    let busy = fit.iter().any(|&k| ctx.world.air[k].as_ref().is_some_and(|s| s.active));
                    if fit.is_empty() {
                        // Everything hit: the asset goes home with what is left.
                        let a = &mut self.assets[i];
                        a.state = AssetState::Returning;
                    } else if empty && !(a.fixed_wing && busy) {
                        self.go_home(ctx, i, AirReport::Winchester);
                    } else if tick >= until && !(a.fixed_wing && busy) {
                        self.go_home(ctx, i, AirReport::Bingo);
                    } else if a.fixed_wing && a.passes_left == 0 && !busy {
                        self.go_home(ctx, i, AirReport::Returning);
                    }
                }
                AssetState::Returning if decide => {
                    // Back when every aircraft has left the battle.
                    if a.members.iter().all(|&k| ctx.world.air[k].as_ref().is_none_or(|s| !s.active)) {
                        let ad = &ctx.data.aircraft[a.aircraft];
                        let a = &mut self.assets[i];
                        a.sorties_left = a.sorties_left.saturating_sub(1);
                        let fit = Self::fit(ctx.world, a);
                        if fit.is_empty() {
                            a.state =
                                if a.lost as usize == a.members.len() { AssetState::Lost } else { AssetState::Spent };
                        } else if a.sorties_left == 0 {
                            a.state = AssetState::Spent;
                        } else {
                            let ready = ad.flight.turnaround_s.get();
                            a.state = AssetState::Rearming { until: tick + ticks(ready) };
                            let a = &self.assets[i];
                            Self::report(ctx, a, i, AirReport::Rearming { ready_in_s: ready });
                        }
                    }
                }
                AssetState::Rearming { until } if tick >= until => {
                    let a = &mut self.assets[i];
                    a.state = AssetState::OnCall;
                    for &k in &a.members {
                        if let Some(s) = ctx.world.air[k].as_mut() {
                            s.stores = a.full.clone();
                            s.shots = 0;
                        }
                        if let Some(g) = ctx.world.gun[k].as_mut() {
                            g.stock = a.gun_full.clone();
                        }
                    }
                    let a = &self.assets[i];
                    Self::report(ctx, a, i, AirReport::OnCall);
                }
                _ => {}
            }
            if self.assets[i].fixed_wing {
                self.jet_passes(ctx, i);
            }
            for m in 0..self.assets[i].members.len() {
                let k = self.assets[i].members[m];
                if ctx.world.air[k].as_ref().is_some_and(|s| s.active) && ctx.world.alive(k) {
                    if self.assets[i].fixed_wing {
                        self.fly_jet(ctx, i, k);
                    } else {
                        self.fly_heli(ctx, i, m, k, decide);
                    }
                }
            }
        }
    }

    fn account_losses(&mut self, ctx: &mut Ctx, i: usize) {
        let a = &self.assets[i];
        let lost = a.members.iter().filter(|&&k| !ctx.world.alive(k)).count() as u32;
        let damaged = a
            .members
            .iter()
            .filter(|&&k| ctx.world.alive(k) && ctx.world.air[k].as_ref().is_some_and(|s| s.damaged))
            .count() as u32;
        let a = &mut self.assets[i];
        a.lost = lost;
        a.damaged = damaged;
    }

    /// Start the next attack pass of a jet flight (plan §3.2): each aircraft in trail.
    fn jet_passes(&mut self, ctx: &mut Ctx, i: usize) {
        let tick = ctx.tick;
        let a = &self.assets[i];
        let Some(np) = a.next_pass else { return };
        if tick < np || !matches!(a.state, AssetState::OnStation { .. }) || a.passes_left == 0 {
            return;
        }
        let Some(AirRequest::Cas { target, heading_deg, mark, .. }) = a.task.clone() else { return };
        let lased = mark == AirMark::Laser;
        let ad = &ctx.data.aircraft[a.aircraft];
        let model = &ctx.data.air;
        let fit = Self::fit(ctx.world, a);
        if fit.is_empty() {
            return;
        }
        // Run-in heading: as asked, else parallel to the friendly line (JP 3-09.3: errors long or
        // short then fall off friends), from the side with fewer known air defence positions.
        let side = a.side.0 as usize;
        let heading = match heading_deg {
            Some(h) => h.to_radians(),
            None => {
                let own = &ctx.own[side];
                let near = own
                    .iter()
                    .min_by(|p, q| dist(**p, target).total_cmp(&dist(**q, target)))
                    .copied()
                    .unwrap_or(a.base);
                let to_target = bearing(near, target);
                let options = [to_target + std::f64::consts::FRAC_PI_2, to_target - std::f64::consts::FRAC_PI_2];
                let ip_m = ad.flight.ip_m.as_ref().map_or(9000.0, |x| x.get());
                let threat = |h: f64| {
                    let d = unit(h);
                    let ip = [target[0] - d[0] * ip_m * 0.5, target[1] - d[1] * ip_m * 0.5];
                    ctx.contacts[side].iter().filter(|c| c.2 && dist(c.0, ip) < 4000.0).count()
                };
                if threat(options[1]) < threat(options[0]) { options[1] } else { options[0] }
            }
        };
        let dir = unit(heading);
        let ip_m = ad.flight.ip_m.as_ref().map_or(9000.0, |x| x.get());
        // The crew's weapon for the target: gun or missile against armour, bombs and rockets
        // against infantry and soft groups (plan §3.4). The briefed target's kind is what the
        // side's picture shows near it.
        let near: Vec<_> =
            ctx.contacts[side].iter().filter(|c| dist(c.0, target) <= model.acquire_radius_m.get()).collect();
        let infantry = near.iter().filter(|c| c.1).count() > near.iter().filter(|c| !c.1).count();
        let trail = model.trail_s.get();
        let away = crate::wrap(heading + std::f64::consts::FRAC_PI_2 * 1.2);
        let a = &mut self.assets[i];
        a.passes_left -= 1;
        a.next_pass = (a.passes_left > 0).then(|| tick + ticks(model.reattack_s.get()));
        a.check_fire_sent.clear();
        for (n, &k) in fit.iter().enumerate() {
            let Some(s) = ctx.world.air[k].as_mut() else { continue };
            let Some(store) = pick_store(ctx.ammo, &s.stores, infantry, lased) else { continue };
            s.active = false;
            // Start position: the IP, the leader first and the wingman `trail` seconds behind.
            let back = ip_m + n as f64 * trail * ad.flight.attack_mps.get();
            let start = [target[0] - dir[0] * back, target[1] - dir[1] * back];
            s.pass = Some(Pass { target, dir, store, released: false, egress: away, off_at: None });
            s.alt = ad.flight.clearance_m.get();
            s.speed = ad.flight.attack_mps.get();
            s.active = true;
            ctx.world.transform[k].pos = start;
            ctx.world.transform[k].heading = heading;
            ctx.world.weapons[k] = WeaponsStatus::Free;
            if let Some(sn) = ctx.world.sensors[k].as_mut() {
                sn.tracks.clear();
            }
            let cs = ctx.world.callsign[k].clone();
            ctx.events.push(Event::Air {
                side: a.side,
                asset: i as u32,
                report: AirReport::In { callsign: cs, heading },
            });
        }
    }

    /// Move a jet along its pass and release at the release point (plan §3.2–3.5).
    fn fly_jet(&mut self, ctx: &mut Ctx, i: usize, k: usize) {
        let ad = &ctx.data.aircraft[self.assets[i].aircraft];
        let Some(s) = ctx.world.air[k].clone() else { return };
        let Some(pass) = s.pass.clone() else {
            ctx.world.air[k].as_mut().expect("air").active = false;
            return;
        };
        let t = ctx.world.transform[k];
        let speed = s.speed.max(ad.flight.attack_mps.get());
        let clear = ad.flight.clearance_m.get();
        let store = &ctx.ammo[s.stores[pass.store].0];
        let dl = store.delivery.as_ref().expect("jet stores have a delivery");
        let dive = dl.dive_deg.get().to_radians();
        let rel_h = dl.release_m.get() * libm::cos(dive);
        let rel_alt = dl.release_m.get() * libm::sin(dive);
        let apex = ad.flight.apex_m.as_ref().map_or(700.0, |x| x.get()).max(rel_alt);
        let roll_in = rel_h + (apex - rel_alt) / libm::tan(dive.max(0.05));
        let popup = ad.flight.popup_m.as_ref().map_or(4500.0, |x| x.get()).max(roll_in + 500.0);
        let along = (pass.target[0] - t.pos[0]) * pass.dir[0] + (pass.target[1] - t.pos[1]) * pass.dir[1];
        let mut heading = t.heading;
        let alt;
        if !pass.released {
            alt = if along >= popup {
                clear
            } else if along >= roll_in {
                clear + (apex - clear) * (popup - along) / (popup - roll_in)
            } else {
                rel_alt + (along - rel_h).max(0.0) * libm::tan(dive)
            };
            if along <= rel_h {
                self.release(ctx, i, k);
            }
        } else {
            // Pull off and egress low, turning away (plan §3.2).
            let turn = ad.flight.turn_rate_rad_s.get() * DT;
            heading = crate::wrap(heading + crate::wrap(pass.egress - heading).clamp(-turn, turn));
            alt = (s.alt - ad.flight.climb_mps.get() * DT).max(clear);
        }
        let d = unit(heading);
        let pos = [t.pos[0] + d[0] * speed * DT, t.pos[1] + d[1] * speed * DT];
        ctx.world.transform[k].pos = pos;
        ctx.world.transform[k].heading = heading;
        ctx.world.transform[k].z = ground_z(ctx, pos);
        let st = ctx.world.air[k].as_mut().expect("air");
        st.alt = alt;
        let gone = st
            .pass
            .as_ref()
            .and_then(|p| p.off_at)
            .is_some_and(|t| (ctx.tick.saturating_sub(t)) as f64 * DT * speed > EGRESS_M);
        if gone {
            st.active = false;
            st.pass = None;
            ctx.world.weapons[k] = WeaponsStatus::Hold;
            let left = self.assets[i].passes_left;
            let cs = ctx.world.callsign[k].clone();
            let side = self.assets[i].side;
            ctx.events.push(Event::Air {
                side,
                asset: i as u32,
                report: AirReport::Off { callsign: cs, passes_left: left },
            });
        }
    }

    /// The release point: find the target, check danger close, deliver (plan §3.3–3.5).
    fn release(&mut self, ctx: &mut Ctx, i: usize, k: usize) {
        let a = &self.assets[i];
        let side = a.side;
        let cs = ctx.world.callsign[k].clone();
        let danger_ok = matches!(a.task, Some(AirRequest::Cas { danger_close: true, .. }));
        let s = ctx.world.air[k].as_mut().expect("air");
        let Some(pass) = s.pass.as_mut() else { return };
        pass.released = true;
        pass.off_at = Some(ctx.tick);
        let pass = pass.clone();
        let (ai, n) = s.stores[pass.store];
        let am = &ctx.ammo[ai];
        let dl = am.delivery.clone().expect("delivery");
        let model = &ctx.data.air;
        let pos = ctx.world.transform[k].pos;
        // Acquire: a vehicle or squad the crew tracks near the briefed point (aircrew attack what
        // they see near the target, JP 3-09.3).
        let radius = model.acquire_radius_m.get();
        let fratricide = ctx.fratricide;
        let w = &*ctx.world;
        let tracks: Vec<usize> = w.sensors[k]
            .as_ref()
            .map(|sn| {
                sn.tracks
                    .iter()
                    .filter(|tr| {
                        w.alive(tr.target)
                            && !w.mounted(tr.target)
                            && !w.aircraft(tr.target)
                            && (fratricide || w.side[tr.target] != side)
                            && dist(w.transform[tr.target].pos, pass.target) <= radius
                    })
                    .map(|tr| tr.target)
                    .collect()
            })
            .unwrap_or_default();
        let armour = matches!(dl.mode, DeliveryMode::Gun | DeliveryMode::Missile);
        let mut targets = tracks.clone();
        targets.sort_by(|&x, &y| {
            let pref = |t: usize| (armour != w.vehicle[t].is_some()) as u8;
            pref(x)
                .cmp(&pref(y))
                .then(dist(w.transform[x].pos, pass.target).total_cmp(&dist(w.transform[y].pos, pass.target)))
                .then(x.cmp(&y))
        });
        let Some(&first) = targets.first() else {
            ctx.events.push(Event::Air { side, asset: i as u32, report: AirReport::NoTally { callsign: cs } });
            return;
        };
        ctx.events.push(Event::Air { side, asset: i as u32, report: AirReport::Tally { callsign: cs.clone() } });
        let aim = ctx.world.transform[first].pos;
        // Danger close at release (plan §3.5): an own unit inside the risk-estimate distance of
        // the aim point and no acceptance means no release.
        if !danger_ok && ctx.own[side.0 as usize].iter().any(|p| dist(*p, aim) < dl.risk_m.get()) {
            ctx.events.push(Event::Air { side, asset: i as u32, report: AirReport::AbortFriendlies { callsign: cs } });
            return;
        }
        let per = dl.per_pass.min(n).max(1);
        ctx.world.air[k].as_mut().expect("air").stores[pass.store].1 = n.saturating_sub(per);
        ctx.world.last_fired[k] = Some(ctx.tick);
        let slant = dl.release_m.get();
        let dive = dl.dive_deg.get().to_radians();
        let tof = (slant / am.muzzle_velocity_mps.get().max(50.0)).max(1.0);
        let impact_tick = ctx.tick + ticks(tof);
        self.attacks.push(AttackMark { pos: aim, from: pos, helicopters: false, side });
        let vi = ctx.world.vehicle[k].expect("aircraft target definition");
        let fc = ctx.vehicles[vi].fire_control.clone();
        match dl.mode {
            DeliveryMode::Missile => {
                // One missile per target through the shared resolve, the dive as the plunge.
                for &t in targets.iter().filter(|&&t| ctx.world.vehicle[t].is_some()).take(per as usize) {
                    let tvi = ctx.world.vehicle[t].expect("vehicle");
                    let tt = ctx.world.transform[t];
                    let geo = ShotGeometry {
                        range: slant,
                        visible: 1.0,
                        bearing_to_shooter: bearing(tt.pos, pos),
                        target_heading: tt.heading,
                        crossing_speed: 0.0,
                        shooter_moving: false,
                        plunge: dive,
                    };
                    let o = crate::gunnery::resolve(
                        &fc,
                        &ctx.vehicles[tvi],
                        ctx.world.era[t],
                        am,
                        &ctx.data.penetration,
                        &ctx.data.damage,
                        &geo,
                        (0.0, 0.0),
                        ctx.rng,
                    );
                    ctx.projectiles.push(Projectile {
                        impact_tick,
                        shooter: k,
                        operator: None,
                        guidance_lost: false,
                        from: pos,
                        to: tt.pos,
                        effect: Effect::Shot { target: t, outcome: o },
                        threat: Threat::of(am, false),
                    });
                }
            }
            DeliveryMode::Gun | DeliveryMode::Rockets | DeliveryMode::Bomb => {
                // Rounds scatter about the aim point (a circular normal error from the delivery's
                // dispersion, stretched along the run by the dive); a round with a charge bursts,
                // a round without one strikes what it lands on.
                let rounds = match (dl.burst_s.as_ref(), dl.rate_rps.as_ref()) {
                    (Some(b), Some(r)) => (b.get() * r.get()).round() as u32,
                    _ => per,
                };
                let sigma = am.dispersion_mrad.get() / 1000.0 * slant;
                let stretch = 1.0 / libm::sin(dive.max(0.1));
                let scale = dl.charge_kg.as_ref().map(|c| libm::cbrt(c.get() / model.reference_charge_kg.get()));
                let zero_fc = sim_data::FireControlDef {
                    ballistic_error_mrad: zero(&fc.ballistic_error_mrad),
                    aim_error_mrad: zero(&fc.aim_error_mrad),
                    moving_error_mrad: zero(&fc.moving_error_mrad),
                    ..fc.clone()
                };
                let mut exact = am.clone();
                exact.dispersion_mrad = zero(&am.dispersion_mrad);
                for _ in 0..rounds {
                    let (e_along, e_cross) = (gauss(ctx.rng) * sigma * stretch, gauss(ctx.rng) * sigma);
                    let p = [
                        aim[0] + pass.dir[0] * e_along + pass.dir[1] * e_cross,
                        aim[1] + pass.dir[1] * e_along - pass.dir[0] * e_cross,
                    ];
                    if let Some(scale) = scale {
                        self.bursts.push(AirBurst { tick: impact_tick, side, pos: p, scale });
                        continue;
                    }
                    // Struck vehicle: its footprint widened by its height over the dive.
                    let hit = (0..ctx.world.len()).find(|&t| {
                        let Some(tvi) = ctx.world.vehicle[t] else { return false };
                        if !ctx.world.alive(t) || ctx.world.mounted(t) || ctx.world.aircraft(t) {
                            return false;
                        }
                        let d = &ctx.vehicles[tvi].dimensions;
                        let tt = ctx.world.transform[t];
                        let (dx, dy) = (p[0] - tt.pos[0], p[1] - tt.pos[1]);
                        let (sh, ch) = (libm::sin(tt.heading), libm::cos(tt.heading));
                        let lon = dx * sh + dy * ch;
                        let lat = dx * ch - dy * sh;
                        let widen = d.height_m.get() / libm::tan(dive.max(0.1));
                        lon.abs() <= d.hull_length_m.get() / 2.0 + widen && lat.abs() <= d.width_m.get() / 2.0 + widen
                    });
                    let Some(t) = hit else { continue };
                    let tvi = ctx.world.vehicle[t].expect("vehicle");
                    let tt = ctx.world.transform[t];
                    let geo = ShotGeometry {
                        range: slant,
                        visible: 1.0,
                        bearing_to_shooter: bearing(tt.pos, pos),
                        target_heading: tt.heading,
                        crossing_speed: 0.0,
                        shooter_moving: false,
                        plunge: dive,
                    };
                    let o = crate::gunnery::resolve(
                        &zero_fc,
                        &ctx.vehicles[tvi],
                        ctx.world.era[t],
                        &exact,
                        &ctx.data.penetration,
                        &ctx.data.damage,
                        &geo,
                        (0.0, 0.0),
                        ctx.rng,
                    );
                    ctx.projectiles.push(Projectile {
                        impact_tick,
                        shooter: k,
                        operator: None,
                        guidance_lost: false,
                        from: pos,
                        to: tt.pos,
                        effect: Effect::Shot { target: t, outcome: o },
                        threat: None,
                    });
                }
            }
        }
    }

    /// One helicopter: fly to its firing positions, then mask, unmask, engage, remask and shift
    /// (FM 1-112 / FM 3-04.126 attack by fire; plan §4.3).
    fn fly_heli(&mut self, ctx: &mut Ctx, i: usize, m: usize, k: usize, decide: bool) {
        let a = &self.assets[i];
        let ad = &ctx.data.aircraft[a.aircraft];
        let model = &ctx.data.air;
        let tick = ctx.tick;
        let s = ctx.world.air[k].clone().expect("air");
        let t = ctx.world.transform[k];
        let fl = &ad.flight;
        let masked_h = fl.masked_hover_m.as_ref().map_or(5.0, |x| x.get());
        let unmask_h = fl.unmask_m.as_ref().map_or(25.0, |x| x.get());
        let clear = fl.clearance_m.get();
        let n_pos = a.positions.len().max(1);
        let slot = |p: usize| (p + m) % n_pos;
        let at = |p: usize| a.positions.get(slot(p)).copied().unwrap_or(a.base);
        let guiding = ctx.projectiles.iter().any(|p| p.operator == Some(k) && p.impact_tick > tick);
        let mut phase = s.heli;
        let mut station = false;
        let (goal, alt_goal, speed) = match s.heli {
            HeliPhase::Out => {
                ctx.world.air[k].as_mut().expect("air").active = false;
                return;
            }
            HeliPhase::Inbound { pos } => {
                let g = at(pos);
                // TODO AS11 (FM 1-112 (1997), FM 3-04.126 (2007): the team enters its battle
                // position from the rear, along a masked route): first to a point behind the
                // firing position on the side away from the engagement area, then in.
                let behind = match &a.task {
                    Some(AirRequest::AttackByFire { centre, .. }) if dist(g, *centre) > 1.0 => {
                        let l = dist(g, *centre);
                        let u = [(g[0] - centre[0]) / l, (g[1] - centre[1]) / l];
                        let along = (t.pos[0] - g[0]) * u[0] + (t.pos[1] - g[1]) * u[1];
                        (along < APPROACH_IN_M && dist(t.pos, g) > APPROACH_IN_M + 50.0)
                            .then(|| [g[0] + u[0] * APPROACH_BEHIND_M, g[1] + u[1] * APPROACH_BEHIND_M])
                    }
                    _ => None,
                };
                let fly_to = behind.unwrap_or(g);
                let far = dist(t.pos, fly_to) > NOE_FROM_M;
                if dist(t.pos, g) < 15.0 {
                    phase = HeliPhase::Masked { pos, since: tick };
                    if m == 0 && !a.on_station_sent {
                        station = true;
                        let side = a.side;
                        ctx.events.push(Event::Air { side, asset: i as u32, report: AirReport::OnStation });
                    }
                }
                // The last of the approach as low as the masked hover over the cover.
                let low = dist(t.pos, g) <= APPROACH_BEHIND_M + 200.0;
                (
                    fly_to,
                    if low { masked_h } else { clear },
                    if far { fl.cruise_mps.get() } else { fl.attack_mps.get() },
                )
            }
            HeliPhase::Masked { pos, since } => {
                if decide && (tick - since) as f64 * DT >= MASKED_MIN_S && a.task.is_some() {
                    phase = HeliPhase::Up { pos, since: tick, shots0: s.shots, last_target: tick };
                }
                (at(pos), masked_h, 0.0)
            }
            HeliPhase::Up { pos, since, shots0, last_target } => {
                let up_s = (tick - since) as f64 * DT;
                let has_target = ctx.world.gun[k].as_ref().is_some_and(|g| g.target.is_some());
                let last_target = if has_target { tick } else { last_target };
                let shots = s.shots - shots0;
                let under_fire = ctx.world.suppression[k] > REMASK_SUPPRESSION;
                let done = shots >= model.shots_per_position
                    || up_s > model.unmasked_max_s.get()
                    || (tick - last_target) as f64 * DT > IDLE_UNMASKED_S;
                // Keep the sight on a command or laser missile in flight unless under fire.
                if under_fire || (done && !guiding) {
                    phase = HeliPhase::Down { pos, next: pos + 1 };
                } else {
                    phase = HeliPhase::Up { pos, since, shots0, last_target };
                }
                (at(pos), unmask_h, 0.0)
            }
            HeliPhase::Down { pos, next } => {
                if s.alt <= masked_h + 0.5 {
                    phase = HeliPhase::Inbound { pos: next };
                }
                (at(pos), masked_h, 0.0)
            }
            HeliPhase::Home => {
                if dist(t.pos, a.base) < 30.0 {
                    let st = ctx.world.air[k].as_mut().expect("air");
                    st.active = false;
                    st.heli = HeliPhase::Out;
                    return;
                }
                (a.base, clear, fl.cruise_mps.get())
            }
        };
        if station {
            self.assets[i].on_station_sent = true;
        }
        let a = &self.assets[i];
        // Weapons: free only when up (the crew fires from the firing position).
        ctx.world.weapons[k] =
            if matches!(phase, HeliPhase::Up { .. }) { WeaponsStatus::Free } else { WeaponsStatus::Hold };
        // Horizontal move, turn-rate limited; then climb or descend to the goal height.
        let d = dist(t.pos, goal);
        let mut heading = t.heading;
        let mut pos = t.pos;
        if speed > 0.0 && d > 1.0 {
            let want = bearing(t.pos, goal);
            let turn = fl.turn_rate_rad_s.get() * DT;
            heading = crate::wrap(heading + crate::wrap(want - heading).clamp(-turn, turn));
            let step = (speed * DT).min(d);
            let u = unit(heading);
            pos = [t.pos[0] + u[0] * step, t.pos[1] + u[1] * step];
        } else if let Some(face) = self.face_of(a, ctx.world, k) {
            let turn = fl.turn_rate_rad_s.get() * DT;
            heading = crate::wrap(heading + crate::wrap(face - heading).clamp(-turn, turn));
        }
        // Terrain flight: over trees, and over power lines (AS7) when crossing them.
        let g = Ground::new(ctx.map, &ctx.data.terrain);
        let (canopy, _) =
            g.canopy(pos[0].clamp(0.0, ctx.map.manifest.width_m()), pos[1].clamp(0.0, ctx.map.manifest.height_m()));
        // Look ahead far enough to be over the wires before reaching them.
        let ahead = if speed > 0.0 && d > 1.0 {
            let reach = (d.min(speed * model.wire_lookahead_s.get())).max(1.0);
            let u = unit(bearing(t.pos, goal));
            [t.pos[0] + u[0] * reach, t.pos[1] + u[1] * reach]
        } else {
            pos
        };
        let wire = wire_height(ctx.map, t.pos, ahead).map_or(0.0, |h| h + model.wire_clearance_m.get());
        let alt_goal = if speed > 0.0 { alt_goal + canopy } else { alt_goal }.max(wire);
        let climb = fl.climb_mps.get().max((unmask_h - masked_h) / model.unmask_s.get().max(1.0)) * DT;
        let alt = s.alt + (alt_goal - s.alt).clamp(-climb, climb);
        ctx.world.transform[k].pos = pos;
        ctx.world.transform[k].heading = heading;
        ctx.world.transform[k].z = ground_z(ctx, pos);
        let st = ctx.world.air[k].as_mut().expect("air");
        st.alt = alt;
        st.heli = phase;
        st.speed = if speed > 0.0 && d > 1.0 { speed } else { 0.0 };
        // Count shots from the gun stock.
        if let Some(gs) = ctx.world.gun[k].as_ref() {
            let fired: u32 = self.assets[i].gun_full.iter().sum::<u32>().saturating_sub(gs.rounds());
            ctx.world.air[k].as_mut().expect("air").shots = fired;
        }
    }

    /// Heading a hovering helicopter faces: towards its engagement area.
    fn face_of(&self, a: &Asset, w: &World, k: usize) -> Option<f64> {
        match &a.task {
            Some(AirRequest::AttackByFire { centre, .. }) => Some(bearing(w.transform[k].pos, *centre)),
            _ => None,
        }
    }

    /// Air defence (4 Hz, plan §5): acquire, react, fire bursts and missiles; missiles in flight.
    pub fn air_defence(&mut self, ctx: &mut Ctx, g: &Ground) {
        let tick = ctx.tick;
        let model = &ctx.data.air;
        let n = ctx.world.len();
        let aircraft: Vec<usize> =
            (0..n).filter(|&t| ctx.world.aircraft(t) && ctx.world.alive(t) && !ctx.world.mounted(t)).collect();
        if !self.has_ad || aircraft.is_empty() {
            self.missile_impacts(ctx, g);
            return;
        }
        for k in 0..n {
            if ctx.world.air_defence[k].is_none() || !ctx.world.alive(k) || ctx.world.mounted(k) {
                continue;
            }
            if ctx.world.condition[k] == Condition::FirepowerKill {
                continue;
            }
            let side = ctx.world.side[k];
            let pos = ctx.world.transform[k].pos;
            // A missile team needs to be halted for its set-up time.
            let halted = ctx.world.squad[k].as_ref().is_none_or(|s| s.speed <= 0.3);
            let ads = ctx.world.air_defence[k].as_mut().expect("checked");
            ads.halted_since = if halted { ads.halted_since.or(Some(tick)) } else { None };
            if ctx.world.weapons[k] == WeaponsStatus::Hold {
                ads.target = None;
                continue;
            }
            let eye = match ctx.world.vehicle[k] {
                Some(vi) => ctx.vehicles[vi].dimensions.sight_height_m.get(),
                None => 1.6,
            };
            // Acquisition: the search radar (above its minimum height, in range and line of
            // sight), or the crew's own track of an aircraft it has recognised as enemy.
            let ads = ctx.world.air_defence[k].clone().expect("checked");
            let tight = ctx.world.weapons[k] == WeaponsStatus::Tight;
            let mut best: Option<(usize, f64)> = None;
            for &t in &aircraft {
                if ctx.world.side[t] == side {
                    continue;
                }
                let tp = ctx.world.transform[t].pos;
                let alt = ctx.world.altitude(t);
                let r = dist(pos, tp);
                let slant = libm::sqrt(r * r + alt * alt);
                let reach = ads.weapons.iter().map(|w| w.def.max_range_m.get()).fold(0.0, f64::max);
                if slant > reach {
                    continue;
                }
                let tvi = ctx.world.vehicle[t].expect("aircraft target");
                let h = ctx.vehicles[tvi].dimensions.height_m.get();
                let seen = sight(g, pos, eye, tp, &[alt + h * 0.5, alt + h]).fraction() > 0.0;
                if !seen {
                    continue;
                }
                let radar = ads.radar.is_some_and(|(range, min_alt)| r <= range && alt >= min_alt);
                let level = ctx.world.sensors[k].as_ref().and_then(|s| s.track(t)).map(|tr| tr.level);
                let need =
                    if tight { ai::picture::ContactLevel::Identified } else { ai::picture::ContactLevel::Recognised };
                if !(radar || level.is_some_and(|l| l >= need)) {
                    continue;
                }
                if best.is_none_or(|(_, d)| slant < d) {
                    best = Some((t, slant));
                }
            }
            let alt_best = best.map_or(0.0, |(t, _)| ctx.world.altitude(t));
            let ads = ctx.world.air_defence[k].as_mut().expect("checked");
            let Some((t, slant)) = best else {
                ads.target = None;
                continue;
            };
            if ads.target.is_none_or(|(x, _)| x != t) {
                ads.target = Some((t, tick));
            }
            let (_, since) = ads.target.expect("set");
            let setup = ads.weapons.iter().filter_map(|w| w.def.setup_s.as_ref()).map(|s| s.get()).fold(0.0, f64::max);
            if (tick - since) as f64 * DT < ads.reaction_s
                || ads.halted_since.is_none_or(|h| (tick - h) as f64 * DT < setup)
            {
                continue;
            }
            let alt = alt_best;
            let Some(wi) = ads.weapons.iter().position(|w| {
                w.rounds > 0
                    && w.ready_tick <= tick
                    && slant >= w.def.min_range_m.get()
                    && slant <= w.def.max_range_m.get()
                    && alt <= w.def.max_alt_m.get()
            }) else {
                continue;
            };
            let w = &mut ads.weapons[wi];
            w.rounds -= 1;
            w.ready_tick = tick + ticks(w.def.interval_s.get());
            let def = w.def.clone();
            let tp = ctx.world.transform[t].pos;
            let heli = !ctx.world.jet(t);
            match def.kind {
                AirWeaponKind::Gun => {
                    // A burst: hit chance by slant range, larger against a hovering helicopter.
                    let (lo, hi) = (def.min_range_m.get(), def.max_range_m.get());
                    let f = ((slant - lo) / (hi - lo).max(1.0)).clamp(0.0, 1.0);
                    let far = def.hit_far.as_ref().map_or(def.hit_near.get(), |x| x.get());
                    let mut p = def.hit_near.get() + (far - def.hit_near.get()) * f;
                    if heli {
                        p = (p * model.helicopter_gun_factor.get()).min(0.95);
                    }
                    let hit = uniform(ctx.rng) < p;
                    ctx.world.last_fired[k] = Some(tick);
                    ctx.events.push(Event::Fired { unit: ctx.world.id[k], range_m: slant, from: pos, to: tp, hit });
                    let s = &mut ctx.world.suppression[t];
                    *s = (*s + 0.4).min(1.0);
                    if hit {
                        let kill = aircraft_hit(model, def.penetration_mm.get(), protection(ctx, t), false, ctx.rng);
                        self.apply_hit(ctx, t, kill);
                    }
                }
                AirWeaponKind::Missile => {
                    let speed = def.speed_mps.as_ref().map_or(500.0, |x| x.get());
                    let guidance = def.guidance.unwrap_or(AirGuidance::Infrared);
                    ctx.world.last_fired[k] = Some(tick);
                    if ctx.world.squad[k].is_some() {
                        ctx.world.launch[k] = Some((tick, 2.0));
                    }
                    ctx.events.push(Event::Fired {
                        unit: ctx.world.id[k],
                        range_m: slant,
                        from: pos,
                        to: tp,
                        hit: false,
                    });
                    // A launch seen at it makes a helicopter remask (plan §4.3).
                    let s = &mut ctx.world.suppression[t];
                    *s = (*s + 0.5).min(1.0);
                    self.missiles.push(AdMissile {
                        shooter: k,
                        target: t,
                        impact_tick: tick + ticks(slant / speed),
                        p: def.hit_near.get() * model.combat_degradation.get(),
                        guidance,
                        penetration: def.penetration_mm.get(),
                    });
                }
            }
        }
        self.missile_impacts(ctx, g);
    }

    fn missile_impacts(&mut self, ctx: &mut Ctx, g: &Ground) {
        let tick = ctx.tick;
        let (due, flying): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.missiles).into_iter().partition(|m| m.impact_tick <= tick);
        self.missiles = flying;
        for m in due {
            let t = m.target;
            if !ctx.world.alive(t) || ctx.world.mounted(t) {
                continue;
            }
            let mut p = m.p;
            match m.guidance {
                // The gunner keeps the target in his sight to impact.
                AirGuidance::Command => {
                    let k = m.shooter;
                    let eye = ctx.world.vehicle[k].map_or(1.6, |vi| ctx.vehicles[vi].dimensions.sight_height_m.get());
                    let alt = ctx.world.altitude(t);
                    let seen = ctx.world.alive(k)
                        && sight(g, ctx.world.transform[k].pos, eye, ctx.world.transform[t].pos, &[alt + 1.0])
                            .fraction()
                            > 0.0;
                    if !seen {
                        p = 0.0;
                    }
                }
                // Flares decoy an infrared seeker (plan §2.5).
                AirGuidance::Infrared => {
                    let year = ctx.years[ctx.world.side[t].0 as usize];
                    if let Some(a) = ctx.world.air[t].as_ref()
                        && let Some(f) = ctx.data.aircraft[self.assets[a.asset].aircraft].flares_in(year)
                    {
                        p *= f;
                    }
                }
            }
            if uniform(ctx.rng) < p {
                let model = &ctx.data.air;
                let kill = aircraft_hit(model, m.penetration, protection(ctx, t), true, ctx.rng);
                self.apply_hit(ctx, t, kill);
            }
        }
    }

    /// Damage to an aircraft (decision #8): shot down, or damaged and breaking off.
    pub fn apply_hit(&mut self, ctx: &mut Ctx, t: usize, kill: Option<KillKind>) {
        apply_aircraft_hit(ctx.world, &self.assets, t, kill, ctx.events);
    }

    /// Battery missions held while aircraft are in the airspace (plan §6, JP 3-09.3 informal
    /// airspace coordination area): per side, segments (from, to, half width) of open corridors.
    pub fn corridors(
        &self,
        world: &World,
        model: &AirModel,
        ad: &[sim_data::AircraftDef],
        tick: u64,
    ) -> Vec<(SideId, Vec2, Vec2, f64)> {
        let mut out = Vec::new();
        let hw = model.corridor_half_width_m.get();
        let lead = ticks(model.corridor_lead_s.get());
        for a in &self.assets {
            let pass_soon =
                a.next_pass.is_some_and(|t| t <= tick + lead) && matches!(a.state, AssetState::OnStation { .. });
            let en_route_soon = matches!(a.state, AssetState::EnRoute { at } if at <= tick + lead);
            let flying = a.members.iter().any(|&k| world.air[k].as_ref().is_some_and(|s| s.active));
            if a.fixed_wing {
                if let Some(AirRequest::Cas { target, .. }) = &a.task {
                    let ip = ad[a.aircraft].flight.ip_m.as_ref().map_or(9000.0, |x| x.get());
                    if pass_soon || en_route_soon || flying {
                        // The run-in is not fixed until the pass starts: before that the whole
                        // circle around the target is kept clear.
                        let run = a.members.iter().find_map(|&k| world.air[k].as_ref().and_then(|s| s.pass.as_ref()));
                        match run {
                            Some(p) => out.push((
                                a.side,
                                [target[0] - p.dir[0] * ip, target[1] - p.dir[1] * ip],
                                [target[0] + p.dir[0] * EGRESS_M * 0.5, target[1] + p.dir[1] * EGRESS_M * 0.5],
                                hw,
                            )),
                            None => out.push((a.side, *target, *target, hw * 2.0)),
                        }
                    }
                }
            } else if flying {
                for p in &a.positions {
                    out.push((a.side, *p, *p, model.bp_clear_radius_m.get()));
                }
            }
        }
        out
    }

    /// Jets' briefed aim points for the detection step: (aircraft, point, marked).
    pub fn aims(&self, world: &World, smoke: &[Vec2], mark_radius: f64) -> Vec<(usize, Vec2, bool)> {
        let mut out = Vec::new();
        for a in self.assets.iter().filter(|a| a.fixed_wing) {
            let Some(AirRequest::Cas { target, mark, .. }) = &a.task else { continue };
            // A laser spot is on the target itself (checked at the request); smoke must be near it.
            let marked = *mark == AirMark::Laser
                || (*mark == AirMark::Smoke && smoke.iter().any(|c| dist(*c, *target) <= mark_radius));
            for &k in &a.members {
                if world.air[k].as_ref().is_some_and(|s| s.active) {
                    out.push((k, *target, marked));
                }
            }
        }
        out
    }

    /// The side's view of its own assets (plan §9).
    pub fn views(
        &self,
        world: &World,
        ad: &[sim_data::AircraftDef],
        side: SideId,
        tick: u64,
        model: &AirModel,
    ) -> Vec<AirAssetView> {
        self.assets
            .iter()
            .enumerate()
            .filter(|(_, a)| a.side == side)
            .map(|(id, a)| {
                let s = |t: u64| t.saturating_sub(tick) as f64 * DT;
                let status = match a.state {
                    _ if tick < a.from_tick => AirStatus::NotYet { from_s: a.from_tick as f64 * DT },
                    AssetState::OnCall if a.until_tick.is_some_and(|u| tick >= u) => AirStatus::Spent,
                    AssetState::OnCall => AirStatus::OnCall,
                    AssetState::EnRoute { at } => AirStatus::EnRoute { eta_s: s(at) },
                    AssetState::OnStation { until } => AirStatus::OnStation { left_s: s(until) },
                    AssetState::Returning => AirStatus::Returning,
                    AssetState::Rearming { until } => AirStatus::Rearming { ready_in_s: s(until) },
                    AssetState::Spent => AirStatus::Spent,
                    AssetState::Lost => AirStatus::Lost,
                };
                let def = &ad[a.aircraft];
                let corridor = self
                    .corridors(world, model, ad, tick)
                    .into_iter()
                    .find(|c| a.fixed_wing && c.0 == side && a.task.is_some() && c.1 != c.2)
                    .map(|c| (c.1, c.2, c.3));
                AirAssetView {
                    id: id as u32,
                    callsign: a.callsign.clone(),
                    type_name: def.name.clone(),
                    helicopter: !a.fixed_wing,
                    status,
                    sorties_left: a.sorties_left,
                    aircraft: a
                        .members
                        .iter()
                        .map(|&k| {
                            let st = world.air[k].as_ref().expect("aircraft");
                            AircraftView {
                                id: world.id[k],
                                pos: world.transform[k].pos,
                                heading: world.transform[k].heading,
                                alt: st.alt,
                                active: st.active,
                                condition: world.condition[k],
                                activity: activity(st).into(),
                            }
                        })
                        .collect(),
                    lost: a.lost,
                    load: a.load.clone(),
                    task: a.task.clone(),
                    corridor,
                    positions: a.positions.clone(),
                    base: a.base,
                }
            })
            .collect()
    }
}

fn activity(s: &AirState) -> &'static str {
    if s.damaged {
        return "DAMAGED";
    }
    if s.fixed_wing {
        return match (&s.pass, s.active) {
            (Some(p), true) if !p.released => "ATTACKING",
            (_, true) => "EGRESS",
            _ => "OFF MAP",
        };
    }
    match s.heli {
        HeliPhase::Out => "OFF MAP",
        HeliPhase::Inbound { .. } => "MOVING",
        HeliPhase::Masked { .. } => "MASKED",
        HeliPhase::Up { .. } => "UNMASKED",
        HeliPhase::Down { .. } => "REMASKING",
        HeliPhase::Home => "RETURNING",
    }
}

fn zero(s: &sim_data::Stat<f64>) -> sim_data::Stat<f64> {
    sim_data::Stat { value: 0.0, ..s.clone() }
}

fn ground_z(ctx: &Ctx, p: Vec2) -> f64 {
    let m = &ctx.map.manifest;
    ctx.map.elevation.height(p[0].clamp(0.0, m.width_m()), p[1].clamp(0.0, m.height_m()))
}

/// Protection of an aircraft's crew and vital parts (mm RHA).
fn protection(ctx: &Ctx, t: usize) -> f64 {
    ctx.world.vehicle[t].map_or(0.0, |vi| ctx.vehicles[vi].armour.top.get())
}

/// Outcome of a hit on an aircraft (decision #8): protected, unprotected or missile table.
pub fn aircraft_hit(
    model: &AirModel,
    penetration: f64,
    protection: f64,
    missile: bool,
    rng: &mut ChaCha8Rng,
) -> Option<KillKind> {
    let table = if missile {
        &model.missile_hit
    } else if penetration > protection {
        &model.unprotected_hit
    } else {
        &model.protected_hit
    };
    crate::gunnery::roll(table, 1.0, 1.0, uniform(rng))
}

/// Expected outcome of one engagement (a burst or a missile) by air defence weapon `w` on
/// aircraft `ad` at slant range `slant` in `year`: (shot down, damaged). The `airdef` harness
/// tabulates it against range (plan §5 calibration); the sim draws the same chances.
pub fn engagement_odds(
    model: &AirModel,
    w: &AirWeaponDef,
    ad: &sim_data::AircraftDef,
    year: i32,
    slant: f64,
) -> (f64, f64) {
    if slant < w.min_range_m.get() || slant > w.max_range_m.get() {
        return (0.0, 0.0);
    }
    let heli = ad.kind == sim_data::AirKind::Helicopter;
    let (p, table) = match w.kind {
        AirWeaponKind::Gun => {
            let (lo, hi) = (w.min_range_m.get(), w.max_range_m.get());
            let f = ((slant - lo) / (hi - lo).max(1.0)).clamp(0.0, 1.0);
            let far = w.hit_far.as_ref().map_or(w.hit_near.get(), |x| x.get());
            let mut p = w.hit_near.get() + (far - w.hit_near.get()) * f;
            if heli {
                p = (p * model.helicopter_gun_factor.get()).min(0.95);
            }
            let t = if w.penetration_mm.get() > ad.protection_mm.get() {
                &model.unprotected_hit
            } else {
                &model.protected_hit
            };
            (p, t)
        }
        AirWeaponKind::Missile => {
            let mut p = w.hit_near.get() * model.combat_degradation.get();
            if w.guidance == Some(AirGuidance::Infrared)
                && let Some(f) = ad.flares_in(year)
            {
                p *= f;
            }
            (p, &model.missile_hit)
        }
    };
    let down = p * table.catastrophic.get();
    let damaged = p * (table.firepower.get() + table.mobility.get() + table.crew.get());
    (down, damaged)
}

/// Shot down (catastrophic) or damaged (any other kill: a mission kill, the aircraft returns).
pub fn apply_aircraft_hit(
    world: &mut World,
    assets: &[Asset],
    t: usize,
    kill: Option<KillKind>,
    events: &mut Vec<Event>,
) {
    let Some(kill) = kill else { return };
    let Some(s) = world.air[t].as_mut() else { return };
    let a = &assets[s.asset];
    let cs = world.callsign[t].clone();
    let id = s.asset as u32;
    if kill == KillKind::Catastrophic {
        s.alt = 0.0;
        s.speed = 0.0;
        world.condition[t] = Condition::Destroyed;
        events.push(Event::Air { side: a.side, asset: id, report: AirReport::ShotDown { callsign: cs } });
    } else if !s.damaged {
        s.damaged = true;
        if s.fixed_wing {
            if let Some(p) = s.pass.as_mut() {
                p.released = true;
                p.off_at.get_or_insert(0);
            }
        } else {
            s.heli = HeliPhase::Home;
        }
        world.weapons[t] = WeaponsStatus::Hold;
        events.push(Event::Air { side: a.side, asset: id, report: AirReport::Hit { callsign: cs } });
    }
}

/// Whether the side's terminal controller has a laser designator in its equipment year.
fn laser_in_service(ctx: &Ctx, side: SideId) -> bool {
    let year = ctx.years.get(side.0 as usize).copied().unwrap_or(0);
    ctx.data.air.laser_designator.as_ref().is_some_and(|l| l.in_service.contains(year))
}

/// The store a jet uses for its pass: against armour gun or missile first, against infantry
/// bombs and rockets first (plan §3.4); on a laser mark a laser-guided bomb before anything else;
/// laser-guided stores are never used without one.
fn pick_store(ammo: &[AmmoDef], stores: &[(usize, u32)], infantry: bool, lased: bool) -> Option<usize> {
    let rank = |m: DeliveryMode, laser: bool| match (m, infantry) {
        _ if laser => 0,
        (DeliveryMode::Missile, false) => 1,
        (DeliveryMode::Gun, false) => 2,
        (DeliveryMode::Rockets, false) => 3,
        (DeliveryMode::Bomb, false) => 4,
        (DeliveryMode::Bomb, true) => 1,
        (DeliveryMode::Rockets, true) => 2,
        (DeliveryMode::Gun, true) => 3,
        (DeliveryMode::Missile, true) => 4,
    };
    stores
        .iter()
        .enumerate()
        .filter(|(_, (i, n))| *n > 0 && ammo[*i].delivery.as_ref().is_some_and(|d| lased || !d.laser))
        .min_by_key(|(si, (i, _))| {
            let d = ammo[*i].delivery.as_ref().expect("filtered");
            (rank(d.mode, d.laser), *si)
        })
        .map(|(si, _)| si)
}

/// Firing positions for an attack by fire (plan §4.2; FM 1-112 battle position selection): in
/// the battle position area if given, else on the near side of the engagement area inside
/// missile range, where the aircraft is masked from the area at its masked hover height and sees
/// it at its unmask height. Falls back to the nearest candidates if none masks.
fn firing_positions(ctx: &Ctx, a: &Asset, centre: Vec2, radius: f64, bp: Option<Vec2>) -> Vec<Vec2> {
    let ad = &ctx.data.aircraft[a.aircraft];
    let model = &ctx.data.air;
    let g = Ground::new(ctx.map, &ctx.data.terrain);
    let masked_h = ad.flight.masked_hover_m.as_ref().map_or(5.0, |x| x.get());
    let unmask_h = ad.flight.unmask_m.as_ref().map_or(25.0, |x| x.get());
    let sight_h = ad.sight_height_m.get();
    let reach = ad.max_engagement_range_m.get().min(
        ad.loads
            .iter()
            .flat_map(|l| &l.items)
            .filter_map(|l| ctx.data.ammo(&l.ammo))
            .filter_map(|x| x.max_range_m.as_ref().map(|r| r.get()))
            .fold(0.0, f64::max)
            .max(1500.0),
    );
    let spacing = model.position_spacing_m.get();
    let m = &ctx.map.manifest;
    let inside = |p: Vec2| p[0] > 100.0 && p[1] > 100.0 && p[0] < m.width_m() - 100.0 && p[1] < m.height_m() - 100.0;
    // Candidates: around the BP centre, or on arcs between the area and the base.
    let mut cand = Vec::new();
    match bp {
        Some(c) => {
            // Out to 750 m: a wood inside the position hides the area from most of it, and the
            // crew look for a gap or its edge before giving the position up.
            for r in [0.0, 150.0, 300.0, 450.0, 600.0, 750.0] {
                let n = if r == 0.0 { 1 } else { 8 };
                for j in 0..n {
                    let b = j as f64 * std::f64::consts::TAU / n as f64;
                    cand.push([c[0] + libm::sin(b) * r, c[1] + libm::cos(b) * r]);
                }
            }
        }
        None => {
            // TODO AS9: within the sight's identification range, not missile reach: farther out
            // the crew sees the area but cannot tell its targets.
            let far = reach.min(model.firing_range_m.get()).max(radius + 500.0);
            let home = bearing(centre, a.base);
            for r in [0.4, 0.6, 0.8, 1.0].map(|f| radius + f * (far - radius)) {
                for j in -6..=6 {
                    let b = home + j as f64 * 0.12;
                    cand.push([centre[0] + libm::sin(b) * r, centre[1] + libm::cos(b) * r]);
                }
            }
        }
    }
    // The engagement area as the centre and four points half-way to its edge, seen at a
    // vehicle's height.
    let area: Vec<Vec2> = std::iter::once(centre)
        .chain((0..4).map(|j| {
            let b = j as f64 * std::f64::consts::FRAC_PI_2;
            [centre[0] + libm::sin(b) * radius * 0.5, centre[1] + libm::cos(b) * radius * 0.5]
        }))
        .collect();
    // Seen means through the trees as well: a crew hovering in or behind a wood sees the ground
    // only through gaps (transmittance), and the sight cannot find a target there.
    let seen = |p: Vec2, h: f64| {
        area.iter()
            .filter(|&&q| {
                let s = sight(&g, p, h, q, &[1.0, 2.5]);
                s.fraction() > 0.0 && s.transmittance >= 0.5
            })
            .count() as f64
            / area.len() as f64
    };
    let scored: Vec<(Vec2, f64, f64)> = cand
        .into_iter()
        .filter(|&p| inside(p) && wire_distance(ctx.map, p) >= model.wire_standoff_m.get())
        .map(|p| {
            let masked = sight(&g, p, masked_h + sight_h, centre, &[1.0, 2.5]).fraction();
            let up = seen(p, unmask_h + sight_h);
            // Prefer seeing the area when up (most of it), masked low; then, choosing alone,
            // stand-off (FM 1-112: beyond the enemy's air defence where the sight allows), in a
            // given battle position the side of it nearer the area.
            let away = if bp.is_some() { 1.0 } else { -1.0 };
            let score = (1.0 - up) * 4.0 + (masked > 0.0) as u8 as f64 * 2.0 + away * dist(p, centre) / 10_000.0;
            (p, score, up)
        })
        .collect();
    // TODO AS9: a battle position from which no firing position sees any of the area is no use
    // to the crew (FM 1-112: the position must overlook the engagement area); they choose their
    // own.
    if bp.is_some() && scored.iter().all(|s| s.2 <= 0.0) {
        return firing_positions(ctx, a, centre, radius, None);
    }
    let mut sorted = scored;
    sorted.sort_by(|x, y| x.1.total_cmp(&y.1).then(x.0[0].total_cmp(&y.0[0])).then(x.0[1].total_cmp(&y.0[1])));
    let mut out: Vec<Vec2> = Vec::new();
    for (p, _, _) in sorted {
        if out.iter().all(|q| dist(*q, p) >= spacing) {
            out.push(p);
        }
        if out.len() > a.members.len().max(2) {
            break;
        }
    }
    if out.is_empty() {
        out.push(bp.unwrap_or(centre));
    }
    out
}

/// Highest power line wire crossed between two points (m above ground), if any (AS7; plan §7:
/// helicopters cross wires only above them, never under).
pub fn wire_height(map: &terrain::BakedMap, a: Vec2, b: Vec2) -> Option<f64> {
    map.features
        .power_lines
        .iter()
        .filter(|l| l.points.windows(2).any(|s| segment_distance(a, b, s[0], s[1]) < 0.5))
        .map(|l| l.props.wire_height_m as f64)
        .reduce(f64::max)
}

/// Distance from a point to the nearest power line (m); infinite on a map without lines.
fn wire_distance(map: &terrain::BakedMap, p: Vec2) -> f64 {
    map.features
        .power_lines
        .iter()
        .flat_map(|l| l.points.windows(2).map(|s| dist_to_segment(p, s[0], s[1])))
        .fold(f64::INFINITY, f64::min)
}

/// Segments `a`–`b` and `c`–`d` cross.
pub fn segments_cross(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let cross = |o: Vec2, p: Vec2, q: Vec2| (p[0] - o[0]) * (q[1] - o[1]) - (p[1] - o[1]) * (q[0] - o[0]);
    let (d1, d2) = (cross(c, d, a), cross(c, d, b));
    let (d3, d4) = (cross(a, b, c), cross(a, b, d));
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0)) && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

/// Distance from `p` to the segment `a`–`b`.
pub fn dist_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    if l2 < 1e-9 {
        return dist(p, a);
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0);
    dist(p, [a[0] + t * dx, a[1] + t * dy])
}

/// Shortest distance between segments `a`–`b` and `c`–`d` (a battery's line of fire against a
/// corridor).
pub fn segment_distance(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> f64 {
    if segments_cross(a, b, c, d) {
        return 0.0;
    }
    [dist_to_segment(a, c, d), dist_to_segment(b, c, d), dist_to_segment(c, a, b), dist_to_segment(d, a, b)]
        .into_iter()
        .fold(f64::INFINITY, f64::min)
}

/// Platoons attacked from the air this tick (react to air attack, plan §5): attacks within the
/// radius of a member. Returns (platoon, attack origin, helicopters).
pub fn attacked_platoons(world: &World, attacks: &[AttackMark], radius: f64) -> Vec<(PlatoonId, Vec2, bool)> {
    let mut out: Vec<(PlatoonId, Vec2, bool)> = Vec::new();
    for at in attacks {
        for k in 0..world.len() {
            if world.side[k] == at.side || !world.alive(k) || world.mounted(k) {
                continue;
            }
            let Some(p) = world.platoon[k] else { continue };
            if dist(world.transform[k].pos, at.pos) <= radius && !out.iter().any(|o| o.0 == p) {
                out.push((p, at.from, at.helicopters));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_distance_is_zero_when_crossing_and_positive_apart() {
        assert_eq!(segment_distance([0.0, 0.0], [10.0, 0.0], [5.0, -5.0], [5.0, 5.0]), 0.0);
        assert!((segment_distance([0.0, 0.0], [10.0, 0.0], [0.0, 3.0], [10.0, 3.0]) - 3.0).abs() < 1e-9);
        assert!((dist_to_segment([5.0, 5.0], [0.0, 0.0], [10.0, 0.0]) - 5.0).abs() < 1e-9);
    }

    /// The store choice follows the target (plan §3.4): a missile or the gun at armour, bombs
    /// and rockets at infantry.
    #[test]
    fn stores_are_chosen_by_target() {
        let ds = DataSet::load(&std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")).unwrap();
        let ammo: Vec<AmmoDef> = ["api_30_gau8", "agm65b", "bomb_mk82", "bomb_gbu12"]
            .iter()
            .map(|id| ds.ammo(id).unwrap().clone())
            .collect();
        let stores = vec![(0, 1174), (1, 4), (2, 6), (3, 2)];
        assert_eq!(pick_store(&ammo, &stores, false, false), Some(1));
        assert_eq!(pick_store(&ammo, &stores, true, false), Some(2));
        assert_eq!(pick_store(&ammo, &[(0, 1174), (1, 0), (2, 0), (3, 2)], false, false), Some(0));
        // Laser-guided bombs only on a laser mark, then first.
        assert_eq!(pick_store(&ammo, &stores, false, true), Some(3));
        assert_eq!(pick_store(&ammo, &[(3, 2)], false, false), None);
    }
}
