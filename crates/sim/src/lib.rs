//! The simulation core: deterministic, fixed 20 Hz tick, no graphics (CLAUDE.md rules 1–2).
//!
//! API boundary (DESIGN.md §4.2):
//! ```text
//! sim.submit(side, cmd)    orders in (radio delay; timestamped and logged for replay)
//! sim.step() -> events     advance one tick
//! sim.perceived(side)      what a side knows (players and AI read only this)
//! sim.truth()              ground truth: AAR, tests, debug-truth only
//! ```
//!
//! Tick pipeline: deliver orders → platoon AI (1 Hz) → vehicle AI (5 Hz) → sensors (4 Hz) →
//! reports → gunnery → impacts → mobility → pictures.

pub mod air;
pub mod antiarmour;
pub mod breach;
pub mod builtup;
pub mod command;
pub mod comms;
pub mod control;
pub mod fires;
pub mod gunnery;
pub mod infantry;
pub mod logistics;
pub mod mobility;
pub mod obstacles;
pub mod picture;
pub mod plan;
pub mod platoon;
pub mod platoon_ai;
pub mod recovery;
pub mod sensors;
pub mod smallarms;
pub mod smoke;
pub mod vehicle;
pub mod victory;
pub mod weather;
pub mod world;

use std::sync::Arc;

use ai::picture::{Condition, PlatoonId, ShotView, SpeedSetting, WeaponsStatus};
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::SeedableRng;
use sim_data::{AmmoDef, DataSet, ScenarioDef, SensorKind, SquadDef, VehicleDef};
use terrain::BakedMap;
use terrain::ground::Ground;
use terrain::hash::StableHasher;
use terrain::path::Pathfinder;

pub use ai::picture::{self as view, PerceivedWorld};
pub use command::{
    Addressee, AirDeny, AirReport, CasualtyCause, Command, DenyReason, EndReason, Event, FireKind, FireReport,
    KillKind, LogpacKind, PlatoonReport, PositionKind, SmokeMode, TimedCommand,
};
pub use world::{EntityId, SideId, World};

pub type Vec2 = [f64; 2];

/// Simulation rate (DESIGN.md §4.1). Time compression runs more ticks, never a larger step.
pub const TICK_HZ: u32 = 20;
pub const DT: f64 = 1.0 / TICK_HZ as f64;
/// Vehicle AI decision rate: every 4th tick = 5 Hz.
pub const VEHICLE_AI_EVERY: u64 = 4;
/// Platoon AI rate: 1 Hz.
pub const PLATOON_AI_EVERY: u64 = 20;
/// Most orders a platoon can have queued.
const MAX_QUEUE: usize = 6;

/// One seeded ChaCha stream per subsystem (CLAUDE.md rule 2).
#[derive(Debug, Clone)]
pub struct Rngs {
    pub mobility: ChaCha8Rng,
    pub sensors: ChaCha8Rng,
    pub gunnery: ChaCha8Rng,
    pub ai: ChaCha8Rng,
    pub comms: ChaCha8Rng,
    pub fires: ChaCha8Rng,
    /// Mine strikes (M8d): its own stream, so scenarios without mines draw nothing from it.
    pub mines: ChaCha8Rng,
    /// Air support and air defence (plan AIR-SUPPORT §10): drawn only with aircraft or air
    /// defence in the scenario.
    pub air: ChaCha8Rng,
}

impl Rngs {
    fn new(seed: u64) -> Self {
        let s =
            |k: u64| ChaCha8Rng::seed_from_u64(terrain::noise::hash_u64(seed ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15)));
        Self {
            mobility: s(1),
            sensors: s(2),
            gunnery: s(3),
            ai: s(4),
            comms: s(5),
            fires: s(6),
            mines: s(7),
            air: s(8),
        }
    }
}

pub(crate) fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    libm::sqrt((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2))
}

pub(crate) fn wrap(a: f64) -> f64 {
    ai::drive::wrap(a)
}

pub struct Sim {
    tick: u64,
    map: Arc<BakedMap>,
    data: Arc<DataSet>,
    vehicles: Vec<VehicleDef>,
    /// Squad types in use, indexed by `SquadState::def`.
    squads: Vec<SquadDef>,
    /// Per vehicle definition: index into `ammo` for each entry of its loadout.
    loadouts: Vec<Vec<usize>>,
    round_labels: Vec<Vec<&'static str>>,
    ammo: Vec<AmmoDef>,
    world: World,
    incoming: Vec<TimedCommand>,
    pending: Vec<(u64, TimedCommand)>,
    log: Vec<TimedCommand>,
    sides: Vec<picture::SideState>,
    side_names: Vec<String>,
    platoons: Vec<platoon::Platoon>,
    pathfinder: Pathfinder,
    /// Speed rasters for routes round built-up ground, per (side, vehicle id).
    avoid: builtup::AvoidLayers,
    /// Obstacles, lanes and fitted kits (M8d).
    obstacles: obstacles::ObstacleField,
    /// Planning rasters with the obstacles each side knows (M8d).
    layers: obstacles::Layers,
    rngs: Rngs,
    start_time_s: u32,
    los_cache: sensors::LosCache,
    /// Building damage (TODO D4): per building (`BakedBuilding::id` - 1) the HE that has burst on
    /// it (kg) and the share of its height still standing; both empty until the first hit.
    building_damage: Vec<f32>,
    standing: Vec<f32>,
    /// HE bursts this tick (point, scale of the artillery shell's radii).
    building_hits: Vec<(Vec2, f64)>,
    projectiles: Vec<gunnery::Projectile>,
    pictures: Vec<PerceivedWorld>,
    pub(crate) scenario: ScenarioDef,
    ended: bool,
    commanders: Vec<Option<ai::commander::Commander>>,
    ai_enabled: Vec<bool>,
    /// `ai_enabled` when the first tick ran: which sides the player started with (replays).
    ai_start: Option<Vec<bool>>,
    victory: victory::VictoryState,
    smoke: smoke::SmokeField,
    weather: weather::Weather,
    batteries: Vec<fires::Battery>,
    /// Supply points of all sides, in scenario order (M8c).
    supply: Vec<logistics::SupplyPoint>,
    /// Scenario re-arm events as (tick, side, generated `Command::Logpac`), in tick order.
    logpacs: Vec<(u64, SideId, Command)>,
    /// Recovered vehicles being repaired at their collection point (M8c recovery).
    repairs: Vec<recovery::Repair>,
    /// Recent shell bursts (pruned after `IMPACT_KEEP_S`).
    impacts: Vec<fires::Impact>,
    /// Nets and jammers (M8e).
    comms: comms::Comms,
    /// Some station takes bearings (E9).
    has_df: bool,
    /// Weapon-locating radars of every side (TODO F13).
    radars: Vec<fires::Radar>,
    /// Radar locations being processed: (locating side, position, tick it reaches the side).
    locating: Vec<(SideId, Vec2, u64)>,
    /// Per side: enemy battery positions located, kept `LOCATION_KEEP_S` (TODO F13).
    located: Vec<Vec<ai::picture::LocatedBatteryView>>,
    /// Per building id: other buildings within the clutter radius (B26).
    clutter: Vec<u16>,
    /// Per (fixing side, emitter key): the first tick it may fix that emitter again (E9).
    df_next: std::collections::BTreeMap<(u8, u64), u64>,
    /// Code-word acknowledgements on their way: (tick, side, platoon, word).
    acks: Vec<(u64, SideId, PlatoonId, u8)>,
    /// Per side: position reporting interval (ticks) and error (m) (M8e2).
    reporting: Vec<(u64, f64)>,
    /// Per side: contacts are shared to every crew (digital network, M9 T7).
    digital: Vec<bool>,
    /// Per side: the equipment year (scenario date or the side's tech year).
    years: Vec<i32>,
    /// Air assets, air defence missiles and bursts (plan AIR-SUPPORT).
    air: air::Air,
}

/// Resolve the scenario's re-arm events (`ScenarioDef.logistics`) to generated commands at their
/// ticks: platoon and battery callsigns become ids; empty platoon lists mean every platoon.
fn logpacs(
    scenario: &ScenarioDef,
    platoons: &[platoon::Platoon],
    batteries: &[fires::Battery],
) -> Result<Vec<(u64, SideId, Command)>, String> {
    use sim_data::LogisticsKind as K;
    let mut out = Vec::new();
    for (i, e) in scenario.logistics.iter().enumerate() {
        let err = |m: String| format!("logistics event {}: {m}", i + 1);
        if e.side >= scenario.sides.len() {
            return Err(err(format!("no side {}", e.side)));
        }
        if !(e.at_s.is_finite() && e.at_s >= 0.0) {
            return Err(err(format!("bad time {}", e.at_s)));
        }
        let side = SideId(e.side as u8);
        let own = || platoons.iter().filter(move |p| p.side == side);
        let ids = if e.platoons.is_empty() {
            own().map(|p| p.id).collect()
        } else {
            e.platoons
                .iter()
                .map(|cs| {
                    own().find(|p| &p.callsign == cs).map(|p| p.id).ok_or_else(|| err(format!("no platoon '{cs}'")))
                })
                .collect::<Result<Vec<_>, _>>()?
        };
        let fraction_ok =
            |f: f64| (f.is_finite() && f >= 0.0).then_some(f).ok_or_else(|| err(format!("bad fraction {f}")));
        let (platoons, kind) = match &e.kind {
            K::Rearm { fraction } => (ids, LogpacKind::Rearm { fraction: fraction_ok(*fraction)? }),
            K::Refuel { fraction } => (ids, LogpacKind::Refuel { fraction: fraction_ok(*fraction)? }),
            K::Battery { callsign, he, smoke } => {
                let b = batteries
                    .iter()
                    .position(|b| b.side == side && &b.callsign == callsign)
                    .ok_or_else(|| err(format!("no battery '{callsign}'")))?;
                (Vec::new(), LogpacKind::Battery { battery: b as u32, he: *he, smoke: *smoke })
            }
        };
        out.push(((e.at_s / DT).round() as u64, side, Command::Logpac { platoons, kind }));
    }
    out.sort_by_key(|(t, ..)| *t);
    Ok(out)
}

/// Spawn a scenario squad, on the ground or mounted in a carrier listed before it. Returns its
/// world index.
#[allow(clippy::too_many_arguments)]
fn spawn_squad(
    world: &mut World,
    squads: &mut Vec<SquadDef>,
    ammo: &mut Vec<AmmoDef>,
    data: &DataSet,
    g: &Ground,
    side: SideId,
    u: &sim_data::UnitDef,
    id: &str,
    year: i32,
) -> Result<usize, String> {
    let def = data.squad(id).ok_or_else(|| format!("{}: unknown squad '{id}'", u.callsign))?;
    if !def.in_service.contains(year) {
        return Err(format!("{}: {} is not in service in {year}", u.callsign, def.name));
    }
    if g.map.mobility(terrain::mobility::FOOT_CLASS).is_none() {
        return Err("map has no foot mobility layer; re-bake".to_owned());
    }
    let si = match squads.iter().position(|s| s.id == def.id) {
        Some(i) => i,
        None => {
            squads.push(def.clone());
            squads.len() - 1
        }
    };
    let carrier = match &u.mounted_in {
        None => None,
        Some(cs) => {
            let c = (0..world.len())
                .find(|&c| world.side[c] == side && &world.callsign[c] == cs)
                .ok_or_else(|| format!("{}: carrier '{cs}' must be listed before the squad", u.callsign))?;
            let cap = world.carrier[c].as_ref().ok_or_else(|| format!("{}: '{cs}' carries no troops", u.callsign))?;
            let aboard: u32 = cap.embarked.iter().filter_map(|&k| world.squad[k].as_ref()).map(|s| s.men as u32).sum();
            if aboard + def.men as u32 > cap.capacity_men as u32 {
                return Err(format!("{}: no room in '{cs}' ({} seats)", u.callsign, cap.capacity_men));
            }
            Some(c)
        }
    };
    let (pos, heading) = match carrier {
        Some(c) => (world.transform[c].pos, world.transform[c].heading),
        None => (u.position, u.heading_deg.to_radians()),
    };
    // Anti-armour rounds join the sim's ammo table; rounds not in service at the date are not
    // carried (as for vehicles).
    let mut anti_armour = Vec::new();
    for (wi, w) in def.anti_armour.iter().enumerate() {
        if !w.in_service.is_none_or(|d| d.contains(year)) {
            continue;
        }
        let mut st =
            world::AntiArmourState { def: wi, count: w.count, ammo: Vec::new(), stock: Vec::new(), cooldown: 0.0 };
        for l in &w.load {
            let round = data.ammo(&l.ammo).ok_or_else(|| format!("{}: unknown ammo '{}'", def.id, l.ammo))?;
            let i = match ammo.iter().position(|a| a.id == round.id) {
                Some(i) => i,
                None => {
                    ammo.push(round.clone());
                    ammo.len() - 1
                }
            };
            st.ammo.push(i);
            st.stock.push(if round.in_service.contains(year) { l.count * w.count as u32 } else { 0 });
        }
        anti_armour.push(st);
    }
    let z = g.height(pos[0], pos[1]);
    world.spawn_squad(side, &u.callsign, si, def, pos, z, heading, year, carrier, anti_armour);
    Ok(world.len() - 1)
}

/// Commander AI decision interval: 0.2 Hz (DESIGN.md §4.1).
pub const COMMANDER_EVERY: u64 = 100;
/// Smoke clouds are in a side's picture when within this distance of one of its vehicles (m).
const SMOKE_VIEW_M: f64 = 3000.0;
/// Shell bursts stay in the pictures and the react-to-indirect-fire drill this long (s).
const IMPACT_KEEP_S: f64 = 30.0;
/// How long a radar location of an enemy battery stays in the picture (s; TODO F13): a battery
/// that fired has usually moved within ten minutes (ATP 3-09.50 ch. 2 survivability moves).
const LOCATION_KEEP_S: f64 = 600.0;
/// Bursts in a side's picture when within this distance of one of its vehicles (m).
pub const IMPACT_VIEW_M: f64 = 1500.0;

impl Sim {
    pub fn new(scenario: &ScenarioDef, data: Arc<DataSet>, map: Arc<BakedMap>) -> Result<Self, String> {
        // Configured vehicles become plain vehicle definitions here (plan QB §3).
        let data = data.with_configs(&scenario.configs)?;
        // Crew quality (TODO Q7): a side's vehicles become variants with the level's multipliers.
        let (data, crew_ids) = crew_variants(scenario, data)?;
        // Season (TODO H5, TERRAIN.md §5.8): the month's water level and ice on the sim's copy
        // of the map, for the classes this scenario fields.
        let w = &scenario.weather;
        let water = terrain::season::WaterState::for_month(
            &data.terrain,
            w.climate.as_deref(),
            scenario.date.1,
            w.ice_cm,
            w.water_level,
        )?;
        let map = if water.is_neutral() {
            map
        } else {
            let used: Vec<&str> = scenario.sides.iter().flat_map(|s| &s.units).map(|u| u.vehicle.as_str()).collect();
            let mut m = (*map).clone();
            terrain::season::apply(&mut m, &data.terrain, water, |id| {
                id == terrain::mobility::FOOT_CLASS
                    || used.iter().any(|u| *u == id || u.split_once('~').is_some_and(|(b, _)| b == id))
            });
            Arc::new(m)
        };
        let mut world = World::default();
        let mut vehicles: Vec<VehicleDef> = Vec::new();
        let mut ammo: Vec<AmmoDef> = Vec::new();
        let mut loadouts: Vec<Vec<usize>> = Vec::new();
        let mut platoons: Vec<platoon::Platoon> = Vec::new();
        let mut squads: Vec<SquadDef> = Vec::new();
        let mut sides = Vec::new();
        // Supply trucks and their scenario cargo, filled once every unit is placed.
        let mut trucks: Vec<(usize, Option<sim_data::CargoAssign>)> = Vec::new();
        let mut kits: Vec<(usize, String)> = Vec::new();
        let g = Ground::new(&map, &data.terrain);
        for (si, side) in scenario.sides.iter().enumerate() {
            let year = side.tech_year.unwrap_or(scenario.date.0);
            let mut doctrine = data
                .doctrine_pack(&side.doctrine)
                .ok_or_else(|| format!("side {}: unknown doctrine pack '{}'", side.name, side.doctrine))?
                .clone();
            // FAST REPORTS assist (quick battles, plan QB-QUICK-BATTLE-WORKSHOP §6): the player's
            // reports and orders take the doctrine's shortest delay. Off in authored scenarios.
            if si == 0 && scenario.assists.fast_reports {
                doctrine.report_delay_max_s = doctrine.report_delay_min_s.clone();
                doctrine.order_delay_max_s = doctrine.order_delay_min_s.clone();
            }
            for u in &side.units {
                let k = if let Some(sq) = &u.squad {
                    spawn_squad(&mut world, &mut squads, &mut ammo, &data, &g, SideId(si as u8), u, sq, year)?
                } else {
                    let pc = platoon_crew(side, u).map(|(p, _)| p.clone());
                    let vid = crew_ids.get(&(si, u.vehicle.clone(), pc)).unwrap_or(&u.vehicle);
                    let def =
                        data.vehicle(vid).ok_or_else(|| format!("{}: unknown vehicle '{}'", u.callsign, u.vehicle))?;
                    if !def.in_service.contains(year) {
                        return Err(format!("{}: {} is not in service in {year}", u.callsign, def.name));
                    }
                    if map.mobility(&def.id).is_none() {
                        return Err(format!("map has no mobility layer for '{}'; re-bake", def.id));
                    }
                    let vi = match vehicles.iter().position(|v| v.id == def.id) {
                        Some(i) => i,
                        None => {
                            vehicles.push(def.clone());
                            let mut lo = Vec::new();
                            for l in &def.armament.load {
                                let round = data.ammo(&l.ammo).ok_or_else(|| format!("{}: no ammunition", def.id))?;
                                lo.push(match ammo.iter().position(|a| a.id == round.id) {
                                    Some(i) => i,
                                    None => {
                                        ammo.push(round.clone());
                                        ammo.len() - 1
                                    }
                                });
                            }
                            loadouts.push(lo);
                            vehicles.len() - 1
                        }
                    };
                    // Rounds not in service at the side's date, and stowage entries for other years,
                    // are not carried (unless none are).
                    let carried = |l: &sim_data::AmmoLoad| {
                        l.stowed_in(year) && data.ammo(&l.ammo).is_some_and(|a| a.in_service.contains(year))
                    };
                    let any = def.armament.load.iter().any(carried);
                    // A unit that has already fought starts short (scenario `ammo_fraction`).
                    let frac = u.ammo_fraction.unwrap_or(1.0);
                    if !(0.0..=1.0).contains(&frac) || !(0.0..=1.0).contains(&u.fuel_fraction.unwrap_or(1.0)) {
                        return Err(format!("{}: ammo and fuel fractions must be 0 to 1", u.callsign));
                    }
                    let stock: Vec<u32> =
                        def.armament.load.iter().map(|l| if !any || carried(l) { l.count } else { 0 }).collect();
                    let z = g.height(u.position[0], u.position[1]);
                    world.spawn_vehicle(
                        SideId(si as u8),
                        &u.callsign,
                        vi,
                        &vehicles[vi],
                        u.position,
                        z,
                        u.heading_deg.to_radians(),
                        year,
                        stock,
                    );
                    let k = world.len() - 1;
                    // Short of the full load, which stays the capacity resupply fills to.
                    if let Some(g) = world.gun[k].as_mut() {
                        for s in g.stock.iter_mut() {
                            *s = (*s as f64 * frac) as u32;
                        }
                    }
                    world.smoke[k].salvos = (world.smoke[k].salvos as f64 * frac) as u32;
                    if let (Some(f), Some(m)) = (u.fuel_fraction, world.mobility[k].as_mut()) {
                        m.fuel_l *= f;
                    }
                    k
                };
                if world.cargo[k].is_some() {
                    trucks.push((k, u.cargo.clone()));
                } else if u.cargo.is_some() {
                    return Err(format!("{}: only a supply truck carries cargo", u.callsign));
                }
                if let Some(kit) = &u.kit {
                    let kd = data.obstacles.kit(kit).ok_or_else(|| format!("{}: unknown kit '{kit}'", u.callsign))?;
                    let vid = world.vehicle[k].map(|vi| vehicles[vi].id.as_str()).unwrap_or("");
                    if !kd.fits.iter().any(|f| f == vid) {
                        return Err(format!("{}: {} does not fit {vid}", u.callsign, kd.name));
                    }
                    if !kd.in_service.contains(year) {
                        return Err(format!("{}: {} is not in service in {year}", u.callsign, kd.name));
                    }
                    kits.push((k, kit.clone()));
                }
                // A mounted squad joins its carrier platoon's dismount platoon unless named.
                let carrier_pc = world.squad[k]
                    .as_ref()
                    .and_then(|s| s.carrier)
                    .and_then(|c| world.platoon[c])
                    .and_then(|pid| platoons.iter().find(|p| p.id == pid))
                    .map(|p| (p.id, format!("{}-D", p.callsign)));
                let pc = u.platoon.clone().or_else(|| carrier_pc.as_ref().map(|c| c.1.clone()));
                if let Some(pc) = &pc {
                    let is_squad = world.squad[k].is_some();
                    let p = match platoons.iter_mut().find(|p| p.side.0 as usize == si && &p.callsign == pc) {
                        Some(p) => p,
                        None => {
                            platoons.push(platoon::Platoon {
                                id: PlatoonId(platoons.len() as u32 + 1),
                                side: SideId(si as u8),
                                callsign: pc.clone(),
                                members: Vec::new(),
                                formation: doctrine.default_formation,
                                technique: sim_data::Technique::Traveling,
                                order: platoon::PlatoonOrder::None,
                                heading: u.heading_deg.to_radians(),
                                replanned: 0,
                                contact_reported: false,
                                slot_targets: Vec::new(),
                                bp: Vec::new(),
                                resume: None,
                                held: None,
                                speed_limit: None,
                                quiet_since: 0,
                                drill_off_until: 0,
                                last_strength: 0,
                                last_indirect: None,
                                withdraw: false,
                                plan: None,
                                finished: Vec::new(),
                                contact_reaction: Default::default(),
                                ambush_reaction: Default::default(),
                                obstacle_reaction: Default::default(),
                                obstacle_tick: None,
                                air_reaction: Default::default(),
                                displace_smoke: Default::default(),
                                air_attack_tick: None,
                                wait_lane: None,
                                built_up: Default::default(),
                                shift_fire: Default::default(),
                                ambush: None,
                                ambush_handled: 0,
                                drive_through_until: 0,
                                queue: Vec::new(),
                                dismount: is_squad,
                                carrier_platoon: carrier_pc.as_ref().map(|c| c.0),
                                jam_p: 0.0,
                                jam_reported: false,
                            });
                            platoons.last_mut().expect("pushed")
                        }
                    };
                    if p.dismount != is_squad {
                        return Err(format!("{}: platoon {pc} mixes squads and vehicles", u.callsign));
                    }
                    p.members.push(k);
                    world.platoon[k] = Some(p.id);
                }
            }
            sides.push(picture::SideState::new(SideId(si as u8), doctrine));
        }
        // A squad placed inside a building at the start occupies it (a prepared position, e.g. an
        // ambush; plan M8B-AT-TEAMS §10.8).
        for k in 0..world.len() {
            if world.squad[k].as_ref().is_some_and(|s| s.mounted_in.is_none()) {
                infantry::occupy_here(&mut world, &map, &data.terrain, k);
            }
        }
        let comms = comms::Comms::new(
            &data.comms,
            &scenario
                .sides
                .iter()
                .zip(&sides)
                .map(|(sd, st)| {
                    (st.doctrine.radios.clone(), sd.tech_year.unwrap_or(scenario.date.0), sd.jammers.clone())
                })
                .collect::<Vec<_>>(),
        )?;
        let has_df = comms.has_df(&data.comms);
        let clutter = building_clutter(&map, data.infantry.clutter_radius_m.get());
        let reporting: Vec<(u64, f64)> = scenario
            .sides
            .iter()
            .zip(&sides)
            .map(|(sd, st)| {
                let year = sd.tech_year.unwrap_or(scenario.date.0);
                data.combat_id
                    .reporting_for(&st.doctrine.position_reporting, year)
                    .map_or((u64::MAX, 0.0), |r| ((r.interval_s.get() / DT) as u64, r.error_m.get()))
            })
            .collect();
        for st in sides.iter_mut() {
            st.show_reported = scenario.realism.position_lag;
        }
        let digital: Vec<bool> = scenario
            .sides
            .iter()
            .zip(&sides)
            .map(|(sd, st)| {
                let year = sd.tech_year.unwrap_or(scenario.date.0);
                data.combat_id.reporting_for(&st.doctrine.position_reporting, year).is_some_and(|r| r.digital)
            })
            .collect();
        let n_sides = scenario.sides.len();
        let commanders: Vec<Option<ai::commander::Commander>> = scenario
            .sides
            .iter()
            .enumerate()
            .map(|(si, side)| {
                side.ai.as_ref().map(|plan| {
                    let tasks = plan
                        .tasks
                        .iter()
                        .map(|t| {
                            let platoons = t
                                .platoons
                                .iter()
                                .filter_map(|cs| {
                                    platoons.iter().find(|p| p.side.0 as usize == si && &p.callsign == cs).map(|p| p.id)
                                })
                                .collect();
                            ai::commander::TaskState::new(
                                platoons,
                                t.mission.clone(),
                                t.start_s,
                                t.release_on_contact,
                                t.latest_s,
                            )
                        })
                        .collect();
                    ai::commander::Commander::new(tasks)
                })
            })
            .collect();
        let ai_enabled = commanders.iter().map(|c| c.is_some()).collect();
        let smoke =
            smoke::SmokeField::new(&data.smoke, scenario.weather.wind_from_deg, scenario.weather.wind_speed_mps);
        let weather = weather::Weather::new(scenario, &data.weather)?;
        let years: Vec<i32> = scenario.sides.iter().map(|s| s.tech_year.unwrap_or(scenario.date.0)).collect();
        let mut batteries = Vec::new();
        for (si, side) in scenario.sides.iter().enumerate() {
            for a in &side.fire_support {
                let di = data
                    .fires
                    .batteries
                    .iter()
                    .position(|b| b.id == a.battery)
                    .ok_or_else(|| format!("{}: unknown battery '{}'", a.callsign, a.battery))?;
                let d = &data.fires.batteries[di];
                if !d.in_service.contains(years[si]) {
                    return Err(format!("{}: {} is not in service in {}", a.callsign, d.name, years[si]));
                }
                let sk = data
                    .smoke
                    .kind(&d.smoke_kind)
                    .ok_or_else(|| format!("{}: unknown smoke kind '{}'", d.id, d.smoke_kind))?;
                let mut b = fires::Battery::new(SideId(si as u8), a.callsign.clone(), di, d, a.position, sk);
                b.set_stock(a.he_rounds.unwrap_or(d.he_rounds), a.smoke_rounds.unwrap_or(d.smoke_rounds));
                // Scatterable mines in service at the side's date (TODO D9).
                if let Some(m) = d.mines.as_ref().filter(|m| m.in_service.contains(years[si])) {
                    if data.obstacles.mine(&m.mine).is_none() {
                        return Err(format!("{}: unknown mine '{}'", d.id, m.mine));
                    }
                    b.set_mines(m.rounds);
                }
                if let Some(n) = a.resupplies {
                    b.loads_left = n;
                }
                batteries.push(b);
            }
        }
        // Supply-point stocks index the sim's ammo table (the rounds the vehicles carry); a round
        // stocked that no vehicle carries is added to it so the stock is still shown.
        for d in scenario.sides.iter().flat_map(|s| &s.supply_points) {
            for (id, _) in &d.rounds {
                let round = data.ammo(id).ok_or_else(|| format!("{}: unknown ammo '{id}'", d.callsign))?;
                if !ammo.iter().any(|a| a.id == round.id) {
                    ammo.push(round.clone());
                }
            }
        }
        let mut radars = Vec::new();
        for (si, side) in scenario.sides.iter().enumerate() {
            for a in &side.radars {
                let di = data
                    .fires
                    .radars
                    .iter()
                    .position(|r| r.id == a.radar)
                    .ok_or_else(|| format!("{}: unknown radar '{}'", a.callsign, a.radar))?;
                let d = &data.fires.radars[di];
                if !d.in_service.contains(years[si]) {
                    return Err(format!("{}: {} is not in service in {}", a.callsign, d.name, years[si]));
                }
                radars.push(fires::Radar {
                    side: SideId(si as u8),
                    def: di,
                    pos: a.position,
                    facing: a.facing_deg.to_radians(),
                });
            }
        }
        let mut supply = Vec::new();
        for (si, side) in scenario.sides.iter().enumerate() {
            for d in &side.supply_points {
                let mut rounds = vec![0; ammo.len()];
                for (id, n) in &d.rounds {
                    rounds[ammo.iter().position(|a| &a.id == id).expect("added above")] += n;
                }
                supply.push(logistics::SupplyPoint {
                    side: SideId(si as u8),
                    callsign: d.callsign.clone(),
                    pos: d.position,
                    stock: logistics::Stock {
                        unlimited: d.unlimited,
                        fuel_l: d.fuel_l,
                        rounds,
                        smoke_salvos: d.smoke_salvos,
                    },
                });
            }
        }
        // Supply trucks: the scenario's cargo, else the type's capacity filled with the rounds
        // the side's vehicles carry (plan M8C-TAILGATE-TRUCKS §3).
        for p in &platoons {
            let trucks = p.members.iter().filter(|&&k| world.cargo[k].is_some()).count();
            let wreckers = p.members.iter().filter(|&&k| world.tow[k].is_some()).count();
            if trucks > 0 && trucks < p.members.len() {
                return Err(format!("{}: supply trucks form a platoon of their own", p.callsign));
            }
            if wreckers > 0 && wreckers < p.members.len() {
                return Err(format!("{}: recovery vehicles form a platoon of their own", p.callsign));
            }
        }
        for (k, assign) in &trucks {
            // A full load of the truck's type, shared over the rounds the side's vehicles carry
            // (plan M8C-TAILGATE-TRUCKS §3): what it starts with unless the scenario says, and
            // what a reload at a supply point brings it back to (TODO C5).
            let full = {
                let side = world.side[*k];
                let mut carried = vec![0u32; ammo.len()];
                for j in (0..world.len()).filter(|&j| world.side[j] == side) {
                    if let (Some(vi), Some(gs)) = (world.vehicle[j], world.gun[j].as_ref()) {
                        for (li, &n) in gs.stock.iter().enumerate() {
                            carried[loadouts[vi][li]] += n;
                        }
                    }
                }
                let cargo = vehicles[world.vehicle[*k].expect("a truck is a vehicle")].cargo.as_ref();
                logistics::default_cargo(cargo.expect("support vehicles have cargo"), &carried, &ammo)
            };
            let stock = match assign {
                Some(a) => {
                    let mut rounds = vec![0; ammo.len()];
                    for (id, n) in &a.rounds {
                        let round =
                            data.ammo(id).ok_or_else(|| format!("{}: unknown ammo '{id}'", world.callsign[*k]))?;
                        let i = match ammo.iter().position(|x| x.id == round.id) {
                            Some(i) => i,
                            None => {
                                ammo.push(round.clone());
                                rounds.push(0);
                                ammo.len() - 1
                            }
                        };
                        rounds[i] += n;
                    }
                    logistics::Stock { unlimited: false, fuel_l: a.fuel_l, rounds, smoke_salvos: a.smoke_salvos }
                }
                None => full.clone(),
            };
            world.cargo[*k] = Some(stock);
            world.cargo_load[*k] = Some(full);
        }
        // Every stock indexes the final ammo table.
        for st in world
            .cargo
            .iter_mut()
            .flatten()
            .chain(world.cargo_load.iter_mut().flatten())
            .chain(supply.iter_mut().map(|s| &mut s.stock))
        {
            st.rounds.resize(ammo.len(), 0);
        }
        let logpacs = logpacs(scenario, &platoons, &batteries)?;
        let avoid = {
            let fielded: Vec<(u8, &sim_data::BuiltUpDoctrine, Vec<String>)> = sides
                .iter()
                .enumerate()
                .map(|(si, s)| {
                    let mut v: Vec<String> = (0..world.len())
                        .filter(|&k| world.side[k].0 as usize == si)
                        .filter_map(|k| world.vehicle[k].map(|vi| vehicles[vi].id.clone()))
                        .collect();
                    v.sort();
                    v.dedup();
                    (si as u8, &s.doctrine.infantry.built_up, v)
                })
                .collect();
            builtup::layers(&map, &data.terrain, &fielded)
        };
        // Air assets and air defence (plan AIR-SUPPORT): aircraft are spawned after every other
        // unit, so scenarios without them keep their entity ids.
        let air =
            air::Air::new(scenario, &data, &mut world, &mut vehicles, &mut loadouts, &mut ammo, &squads, &map, &years)?;
        for st in world
            .cargo
            .iter_mut()
            .flatten()
            .chain(world.cargo_load.iter_mut().flatten())
            .chain(supply.iter_mut().map(|s| &mut s.stock))
        {
            st.rounds.resize(ammo.len(), 0);
        }
        let code_words: Vec<Vec<String>> = sides.iter().map(|s| s.doctrine.code_words.clone()).collect();
        let obstacle_field = obstacles::ObstacleField::new(scenario, &data.obstacles, &map, &kits, &code_words)?;
        // A platoon given a plough or roller, or of engineers, is the breach force: its default
        // reaction to an obstacle is to breach it (ATP 3-90.4 deliberate breach; every other
        // platoon bypasses by default).
        for p in platoons.iter_mut() {
            // Engineers in the platoon, or riding in its carriers (TODO D8).
            let engineers = (0..world.len()).any(|k| {
                world.squad[k].as_ref().is_some_and(|s| {
                    squads.get(s.def).is_some_and(|d| d.engineer)
                        && (p.members.contains(&k) || s.mounted_in.is_some_and(|c| p.members.contains(&c)))
                })
            });
            if engineers || p.members.iter().any(|k| obstacle_field.kits.contains_key(k)) {
                p.obstacle_reaction = ai::picture::ObstacleReaction::Breach;
            }
        }
        let mut sim = Self {
            tick: 0,
            map,
            data,
            vehicles,
            squads,
            round_labels: loadouts.iter().map(|lo| lo.iter().map(|&i| ammo[i].kind.label()).collect()).collect(),
            loadouts,
            ammo,
            world,
            incoming: Vec::new(),
            pending: Vec::new(),
            log: Vec::new(),
            sides,
            side_names: scenario.sides.iter().map(|s| s.name.clone()).collect(),
            platoons,
            pathfinder: Pathfinder::new(),
            avoid,
            obstacles: obstacle_field,
            layers: obstacles::Layers::default(),
            rngs: Rngs::new(scenario.seed),
            start_time_s: scenario.start_time_s,
            los_cache: sensors::LosCache::default(),
            building_damage: Vec::new(),
            standing: Vec::new(),
            building_hits: Vec::new(),
            projectiles: Vec::new(),
            pictures: (0..n_sides).map(|s| PerceivedWorld::empty(SideId(s as u8))).collect(),
            scenario: scenario.clone(),
            ended: false,
            commanders,
            ai_enabled,
            ai_start: None,
            victory: victory::VictoryState::default(),
            smoke,
            weather,
            batteries,
            supply,
            logpacs,
            repairs: Vec::new(),
            impacts: Vec::new(),
            has_df,
            radars,
            locating: Vec::new(),
            located: vec![Vec::new(); n_sides],
            clutter,
            comms,
            df_next: std::collections::BTreeMap::new(),
            acks: Vec::new(),
            reporting,
            digital,
            years,
            air,
        };
        sim.rebuild_layers();
        sim.update_pictures();
        Ok(sim)
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Seconds since scenario start.
    pub fn time_s(&self) -> f64 {
        self.tick as f64 * DT
    }

    /// Local time of day, seconds after midnight.
    pub fn clock_s(&self) -> f64 {
        self.start_time_s as f64 + self.time_s()
    }

    pub fn map(&self) -> &Arc<BakedMap> {
        &self.map
    }

    pub fn data(&self) -> &Arc<DataSet> {
        &self.data
    }

    /// The speed raster a side's vehicle type plans routes on: its own, or with `avoid` the one
    /// round built-up ground (`builtup`), as the platoon AI does. None = no mobility layer.
    pub fn planning_speed(&self, side: SideId, vehicle_id: &str, avoid: bool) -> Option<&terrain::Grid<u8>> {
        self.layers.speed(&self.map, &self.avoid, side.0, vehicle_id, avoid)
    }

    /// Rebuild the planning rasters of every side whose obstacle knowledge or lanes changed.
    fn rebuild_layers(&mut self) {
        if !self.obstacles.dirty.iter().any(|d| *d) {
            return;
        }
        let mut ids: Vec<String> = self.vehicles.iter().map(|v| v.id.clone()).collect();
        ids.push(terrain::mobility::FOOT_CLASS.to_string());
        for s in 0..self.obstacles.dirty.len() {
            if std::mem::take(&mut self.obstacles.dirty[s]) {
                self.layers.rebuild(
                    &self.obstacles,
                    &self.data.obstacles,
                    &self.map,
                    &self.avoid,
                    &self.vehicles,
                    SideId(s as u8),
                    &ids,
                );
            }
        }
    }

    /// The doctrine pack a side uses (its own data; the UI reads speed presets from it).
    pub fn doctrine(&self, side: SideId) -> Option<&sim_data::DoctrinePack> {
        self.sides.get(side.0 as usize).map(|s| &s.doctrine)
    }

    pub fn scenario(&self) -> &ScenarioDef {
        &self.scenario
    }

    pub fn side_names(&self) -> &[String] {
        &self.side_names
    }

    pub fn vehicle_defs(&self) -> &[VehicleDef] {
        &self.vehicles
    }

    pub fn squad_defs(&self) -> &[SquadDef] {
        &self.squads
    }

    pub fn ended(&self) -> bool {
        self.ended
    }

    /// Turn a side's commander AI on or off (the player's side normally runs without it).
    pub fn set_ai_enabled(&mut self, side: SideId, on: bool) {
        if let Some(v) = self.ai_enabled.get_mut(side.0 as usize) {
            *v = on && self.commanders[side.0 as usize].is_some();
        }
    }

    /// The side has a commander AI plan it can be handed to.
    pub fn has_commander(&self, side: SideId) -> bool {
        self.commanders.get(side.0 as usize).is_some_and(|c| c.is_some())
    }

    /// The side's commander AI is running.
    pub fn ai_on(&self, side: SideId) -> bool {
        self.ai_enabled.get(side.0 as usize).copied().unwrap_or(false)
    }

    /// Course of action per task (TODO F1), for display/debugging (AI side only).
    pub fn commander_coas(&self, side: SideId) -> Vec<Option<&'static str>> {
        self.commanders.get(side.0 as usize).and_then(|c| c.as_ref()).map_or(Vec::new(), |c| c.courses_of_action())
    }

    /// Commander phase per task, for display/debugging (AI side only).
    pub fn commander_phases(&self, side: SideId) -> Vec<ai::commander::Phase> {
        self.commanders
            .get(side.0 as usize)
            .and_then(|c| c.as_ref())
            .map(|c| c.tasks.iter().map(|t| t.phase).collect())
            .unwrap_or_default()
    }

    /// Queue an order over the radio net: it takes effect after the side's doctrinal order
    /// delay (DESIGN.md §8.2). Logged for replay.
    pub fn submit(&mut self, side: SideId, cmd: Command) {
        self.incoming.push(TimedCommand { tick: self.tick, side, cmd, immediate: false, generated: false });
    }

    /// Pre-planned order (code word, trigger, planning phase): no radio delay.
    pub fn submit_immediate(&mut self, side: SideId, cmd: Command) {
        self.incoming.push(TimedCommand { tick: self.tick, side, cmd, immediate: true, generated: false });
    }

    /// Take back a side's commands that are queued and not yet applied (an order given during
    /// planning, before H-hour: M15). They never reach the log, so replays are unaffected.
    /// Returns how many were removed.
    pub fn retract(&mut self, side: SideId, which: impl Fn(&Command) -> bool) -> usize {
        let before = self.incoming.len();
        self.incoming.retain(|c| c.side != side || c.generated || !which(&c.cmd));
        before - self.incoming.len()
    }

    pub fn command_log(&self) -> &[TimedCommand] {
        &self.log
    }

    /// Commands given from outside the simulation (player/scripts): the replay input.
    pub fn player_log(&self) -> Vec<TimedCommand> {
        self.log.iter().filter(|c| !c.generated).cloned().collect()
    }

    /// Apply submitted control measures (graphics, triggers) now without advancing time, so
    /// they show during a planning phase. Orders stay queued for the next step. Control
    /// measures draw no random numbers, so a replay that applies them in `step` at the same
    /// tick reaches the same state.
    pub fn settle(&mut self) {
        let (control, rest): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.incoming).into_iter().partition(|c| c.cmd.is_control());
        self.incoming = rest;
        let mut events = Vec::new();
        for c in control {
            self.log.push(c.clone());
            self.apply(&c, &mut events);
        }
        for side in self.sides.iter_mut() {
            side.picture.triggers = control::views(&side.triggers);
        }
        self.update_pictures();
    }

    /// Re-inject a logged command (replays). Call before `step` at the command's tick.
    pub fn inject(&mut self, c: TimedCommand) {
        self.incoming.push(c);
    }

    pub fn perceived(&self, side: SideId) -> &PerceivedWorld {
        &self.pictures[side.0 as usize]
    }

    /// The sim's ammunition table (truth-side: tests and tools index world stocks with it).
    pub fn ammo_table(&self) -> &[AmmoDef] {
        &self.ammo
    }

    /// Ammo-table index of each loadout entry of entity `k`'s vehicle type (empty for squads).
    pub fn loadout(&self, k: usize) -> &[usize] {
        self.world.vehicle[k].map_or(&[], |vi| &self.loadouts[vi])
    }

    /// Scatterable minefields laid this tick become obstacles of the firing side (TODO D9;
    /// FM 20-32 (1998) ch. 7): a band across the line of fire, `front_m` long and `depth_m`
    /// deep, with the mines that landed spread along its front.
    fn lay_minefields(&mut self, fields: &[fires::Minefield]) {
        let model = &self.data.obstacles;
        let Some(kind) = model.kind_index("scatterable") else { return };
        for f in fields {
            let Some(m) = self.data.fires.batteries[f.def].mines.as_ref() else { continue };
            let Some(mi) = model.mine_index(&m.mine) else { continue };
            let front = m.front_m.get();
            let (dx, dy) = (f.at[0] - f.from[0], f.at[1] - f.from[1]);
            let r = (dx * dx + dy * dy).sqrt().max(1.0);
            let across = [-dy / r * front / 2.0, dx / r * front / 2.0];
            let points = vec![[f.at[0] - across[0], f.at[1] - across[1]], [f.at[0] + across[0], f.at[1] + across[1]]];
            let density = f.rounds as f64 * m.mines_per_round.get() / front.max(1.0);
            if density > 0.0 {
                self.obstacles.add(f.side, kind, points, m.depth_m.get() / 2.0, 0.0, vec![(mi, density)]);
            }
        }
    }

    /// Ground truth of the obstacles, lanes and kits (AAR, tests; not for AI or player UI).
    pub fn truth_obstacles(&self) -> &obstacles::ObstacleField {
        &self.obstacles
    }

    /// Ground truth. Only for AAR, tests and the client's `debug-truth` feature.
    pub fn truth(&self) -> &World {
        &self.world
    }

    /// Ground truth, writable: tests only (scenario set-up such as knocking out a vehicle).
    #[doc(hidden)]
    pub fn truth_mut(&mut self) -> &mut World {
        &mut self.world
    }

    pub fn step(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        let tick = self.tick;
        if self.ai_start.is_none() {
            self.ai_start = Some(self.ai_enabled.clone());
        }

        // 1. Orders: draw radio delays in submission order, then deliver due orders.
        for c in std::mem::take(&mut self.incoming) {
            let control = c.cmd.is_control();
            let delay = if c.immediate || control {
                0
            } else {
                let d = &self.sides[c.side.0 as usize].doctrine;
                let (lo, hi) = (d.order_delay_min_s.get(), d.order_delay_max_s.get());
                ((lo + (hi - lo) * sensors::uniform(&mut self.rngs.comms)) / DT) as u64
            };
            self.log.push(c.clone());
            self.pending.push((tick + delay, c));
        }
        let (due, keep): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.pending).into_iter().partition(|(t, _)| *t <= tick);
        self.pending = keep;
        for (_, c) in due {
            // Under jamming a radio order may fail and is repeated until it gets through (never
            // lost silently, plan M8E-RECON-COMMS §3).
            if !c.immediate
                && !c.cmd.is_control()
                && let Some(pid) = self.addressee_platoon(&c.cmd)
                && let Some(pl) = self.platoons.iter().find(|p| p.id == pid)
                && pl.jam_p > 0.0
                && sensors::uniform(&mut self.rngs.comms) < pl.jam_p
            {
                events.push(Event::PlatoonReport { side: c.side, platoon: pid, report: PlatoonReport::SayAgain });
                self.pending.push((tick + (self.data.comms.repeat_s.get() / DT) as u64, c));
                continue;
            }
            self.apply(&c, &mut events);
        }
        // Code-word acknowledgements (M8e E4).
        if !self.acks.is_empty() {
            let (due, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut self.acks).into_iter().partition(|a| a.0 <= tick);
            self.acks = keep;
            for (_, side, platoon, word) in due {
                let pic = &mut self.sides[side.0 as usize].picture;
                if let Some(cw) = pic.code_words.iter_mut().find(|c| c.word == word)
                    && !cw.acked.contains(&platoon)
                {
                    cw.acked.push(platoon);
                }
                events.push(Event::PlatoonReport { side, platoon, report: PlatoonReport::Wilco { word } });
            }
        }
        // Jammers on, and each platoon's net (1 Hz).
        if !self.comms.jammers.is_empty() && tick.is_multiple_of(PLATOON_AI_EVERY) {
            self.update_jamming(&mut events);
        }

        // 1a. Scheduled LOGPACs (scenario re-arm events), as generated commands.
        let due = self.logpacs.iter().filter(|(t, ..)| *t == tick).map(|(_, s, c)| (*s, c.clone())).collect::<Vec<_>>();
        for (side, cmd) in due {
            let c = TimedCommand { tick, side, cmd, immediate: true, generated: true };
            self.log.push(c.clone());
            self.apply(&c, &mut events);
        }

        // 1a'. Scheduled weather changes (TODO J11); none in most scenarios.
        if self.weather.has_changes()
            && let Some(w) = self.weather.advance(tick as f64 * DT)
        {
            self.smoke.set_wind(w.wind.0, w.wind.1);
            events.push(Event::WeatherChanged { label: w.label, visibility_m: w.visibility_m });
        }

        // 1b. Triggers (1 Hz): release contingency orders as code words.
        if tick.is_multiple_of(PLATOON_AI_EVERY) {
            for si in 0..self.sides.len() {
                let pic = &self.pictures[si];
                let mut fire = Vec::new();
                for t in self.sides[si].triggers.iter_mut().filter(|t| !t.fired) {
                    if control::met(pic, t) {
                        t.fired = true;
                        fire.push((t.id, t.then.clone()));
                    }
                }
                for (id, cmd) in fire {
                    let side = SideId(si as u8);
                    events.push(Event::TriggerFired { side, id });
                    self.incoming.push(TimedCommand { tick, side, cmd, immediate: true, generated: true });
                }
                let views = control::views(&self.sides[si].triggers);
                self.sides[si].picture.triggers = views;
            }
        }

        // 2a. Commander AI (orders go over the radio net like the player's).
        if tick.is_multiple_of(COMMANDER_EVERY) {
            for si in 0..self.commanders.len() {
                if !self.ai_enabled[si] {
                    continue;
                }
                let Some(cmdr) = self.commanders[si].as_mut() else { continue };
                let g = Ground::new(&self.map, &self.data.terrain).with_standing_if(&self.standing);
                let orders = cmdr.step(&self.pictures[si], &self.sides[si].doctrine, &self.scenario.objectives, &g);
                let side = SideId(si as u8);
                for o in orders {
                    let cmd = match o {
                        ai::commander::Order::Move { platoon, destination, formation, technique } => {
                            Command::PlatoonMove {
                                platoon,
                                destination,
                                via: Vec::new(),
                                formation: Some(formation),
                                technique,
                                speed_limit_mps: None,
                            }
                        }
                        ai::commander::Order::Occupy { platoon, centre, radius, facing, hide } => {
                            Command::OccupyPosition {
                                platoon,
                                centre,
                                radius_m: radius,
                                facing,
                                kind: if hide { PositionKind::TurretDown } else { PositionKind::HullDown },
                            }
                        }
                        ai::commander::Order::Halt { platoon } => Command::Halt { to: Addressee::Platoon(platoon) },
                        ai::commander::Order::Dismount { platoon } => Command::Dismount { platoon },
                        ai::commander::Order::Plan { platoon, plan, start } => {
                            Command::SetPlan { platoon, plan, start }
                        }
                        ai::commander::Order::CodeWord { word } => Command::CodeWord { word },
                        ai::commander::Order::ReportBypass { platoon, enemy, via } => {
                            events.push(Event::PlatoonReport {
                                side,
                                platoon,
                                report: PlatoonReport::Bypass { enemy, via },
                            });
                            continue;
                        }
                        ai::commander::Order::Resupply { platoon, point } => Command::Resupply { platoon, point },
                        ai::commander::Order::Tailgate { platoon, trucks } => Command::Tailgate { platoon, trucks },
                        ai::commander::Order::Recover { platoon, by } => Command::Recover { platoon, by },
                        ai::commander::Order::Adjust { battery, shift, volleys } => {
                            Command::AdjustFire { battery, shift, volleys }
                        }
                        ai::commander::Order::RequestAir { asset, request } => Command::RequestAir { asset, request },
                        ai::commander::Order::MoveUnit { unit, to } => {
                            Command::Move { unit, destination: to, via: vec![], speed_limit_mps: None }
                        }
                        ai::commander::Order::BuildObstacle { platoon, kind, from, to } => {
                            Command::BuildObstacle { platoon, kind, from, to }
                        }
                        ai::commander::Order::CallMines { battery, at, volleys } => {
                            Command::CallForFire { battery, at, kind: FireKind::Mines, volleys }
                        }
                        ai::commander::Order::CallFire { battery, at, volleys, smoke } => Command::CallForFire {
                            battery,
                            at,
                            kind: if smoke { FireKind::Smoke } else { FireKind::He },
                            volleys,
                        },
                    };
                    self.incoming.push(TimedCommand { tick, side, cmd, immediate: tick == 0, generated: true });
                }
            }
        }

        // 2. Platoon AI, on planning rasters with what each side now knows of obstacles.
        if tick.is_multiple_of(PLATOON_AI_EVERY) {
            self.demolition_step(&mut events);
            self.observe_obstacles(&mut events);
            self.rebuild_layers();
        }
        if tick.is_multiple_of(PLATOON_AI_EVERY) {
            let mut sim_cmds = Vec::new();
            let mut ctx = platoon_ai::Ctx {
                world: &mut self.world,
                vehicles: &self.vehicles,
                map: &self.map,
                td: &self.data.terrain,
                pictures: &self.pictures,
                doctrines: &self.sides.iter().map(|s| s.doctrine.clone()).collect::<Vec<_>>(),
                pathfinder: &mut self.pathfinder,
                tick,
                events: &mut events,
                impacts: &self.impacts,
                fires: &self.data.fires.suppression,
                sim_cmds: &mut sim_cmds,
                supply: &mut self.supply,
                loadouts: &self.loadouts,
                ammo: &self.ammo,
                logistics: &self.data.logistics,
                avoid: &self.avoid,
                layers: &self.layers,
                obstacles: &mut self.obstacles,
                obstacle_model: &self.data.obstacles,
                squads: &self.squads,
                recalled: Vec::new(),
                repairs: &mut self.repairs,
                years: &self.years,
                seed: self.scenario.seed,
            };
            platoon_ai::step(&mut self.platoons, &mut ctx);
            for (side, cmd) in sim_cmds {
                self.apply(&TimedCommand { tick, side, cmd, immediate: true, generated: true }, &mut events);
            }
            // Repairs at the collection point (plan M8C-RECOVERY §3), firepower kills too (C6).
            if let Some(rs) = self.data.logistics.repair_firepower_s.as_ref() {
                let near = 4.0 * self.data.logistics.hitch_m.get().max(10.0);
                recovery::firepower_repairs(&self.world, &mut self.repairs, rs.get(), near, tick);
            }
            for r in recovery::repair_step(&mut self.world, &mut self.repairs, tick) {
                if let Some(pid) = r.platoon {
                    events.push(Event::PlatoonReport {
                        side: self.world.side[r.k],
                        platoon: pid,
                        report: PlatoonReport::Repaired { vehicle: self.world.callsign[r.k].clone() },
                    });
                }
            }
        }

        // 2b. Order queue: the next queued order starts when the platoon has finished its task.
        if tick.is_multiple_of(PLATOON_AI_EVERY) {
            for pi in 0..self.platoons.len() {
                let p = &self.platoons[pi];
                if p.queue.is_empty() || !p.is_idle(&self.world) {
                    continue;
                }
                let side = p.side;
                let cmd = self.platoons[pi].queue.remove(0);
                self.execute(&TimedCommand { tick, side, cmd, immediate: true, generated: true }, &mut events);
            }
        }

        // 3. Vehicle AI, then squads and ramp drills (which hold a dismounting carrier).
        if tick.is_multiple_of(VEHICLE_AI_EVERY) {
            vehicle::step(&mut self.world, &self.vehicles, &mut events);
            let doctrines: Vec<_> = self.sides.iter().map(|s| s.doctrine.clone()).collect();
            let mut ictx = infantry::Ctx {
                world: &mut self.world,
                squads: &self.squads,
                vehicles: &self.vehicles,
                map: &self.map,
                td: &self.data.terrain,
                model: &self.data.infantry,
                doctrines: &doctrines,
                pathfinder: &mut self.pathfinder,
                tick,
                events: &mut events,
                layers: &self.layers,
                obstacle_model: &self.data.obstacles,
            };
            infantry::step(&mut ictx);
            if tick.is_multiple_of(PLATOON_AI_EVERY) {
                infantry::platoon_step(&mut self.platoons, &mut ictx);
            }
        }

        // 3c. Own position reports (M8e2), only with a realism option that needs them.
        if self.scenario.realism.any() {
            let seed = self.scenario.seed;
            for (si, side) in self.sides.iter_mut().enumerate() {
                let (interval, err) = self.reporting[si];
                side.update_reports(&self.world, tick, interval, err, seed ^ si as u64);
            }
        }

        // 4–5. Sensors and reports.
        if tick.is_multiple_of(sensors::SENSOR_EVERY) {
            let g = Ground::new(&self.map, &self.data.terrain).with_standing_if(&self.standing);
            let look = sensors::InfantryLook {
                squads: &self.squads,
                model: &self.data.infantry,
                td: &self.data.terrain,
                month: self.scenario.date.1,
                clutter: &self.clutter,
            };
            let ci = &self.data.combat_id;
            let friends = self.scenario.realism.fratricide.then(|| sensors::FriendLook {
                known: self.sides.iter().map(|s| s.reported.as_slice()).collect(),
                radius: self.reporting.iter().map(|r| ci.friend_radius_m.get() + 2.0 * r.1).collect(),
                drift_mps: ci.drift_mps.get(),
                identify_factor: self
                    .years
                    .iter()
                    .zip(&self.sides)
                    .map(|(&y, sd)| {
                        let aids = &sd.doctrine.combat_id_aids;
                        [SensorKind::Optical, SensorKind::NightChannel, SensorKind::Thermal]
                            .map(|kind| ci.identify_factor(aids, y, kind))
                    })
                    .collect(),
                clear_ticks: (ci.clear_s.get() / DT) as u64,
            });
            let cues = sensors::Cues {
                contacts: self
                    .sides
                    .iter()
                    .map(|sd| {
                        let p = &sd.picture;
                        p.contacts
                            .iter()
                            .filter(|c| {
                                !c.destroyed
                                    && p.time_s - c.last_report_s < 30.0
                                    && c.kind != Some(view::ContactKind::Emitter)
                            })
                            .map(|c| (c.pos, self.world.index_of(c.reported_by).and_then(|k| self.world.platoon[k])))
                            .collect()
                    })
                    .collect(),
                digital: self.digital.clone(),
                aims: if self.air.assets.is_empty() {
                    Vec::new()
                } else {
                    let clouds: Vec<Vec2> = self.smoke.clouds.iter().map(|c| c.pos).collect();
                    self.air.aims(&self.world, &clouds, self.data.air.mark_radius_m.get())
                },
                aim_radius: 2.0 * self.data.air.acquire_radius_m.get(),
                air: (!self.air.assets.is_empty()).then(|| air::AirLook::of(&self.data.air)),
            };
            let sightings = sensors::step(
                &mut self.world,
                &self.vehicles,
                &look,
                &g,
                &self.data.detection,
                &self.weather.at(self.start_time_s as f64 + tick as f64 * DT, &self.data.detection),
                self.data.fires.suppression.sensor_penalty.get(),
                tick,
                &mut self.rngs.sensors,
                &mut self.los_cache,
                &self.smoke,
                friends.as_ref(),
                &cues,
            );
            for s in sightings {
                let side = self.world.side[s.observer].0 as usize;
                self.sides[side].queue(
                    &self.world,
                    &self.vehicles,
                    &self.squads,
                    s.observer,
                    s.target,
                    s.level,
                    tick,
                    &mut self.rngs.sensors,
                );
                if let Some(tr) = self.world.sensors[s.observer]
                    .as_mut()
                    .and_then(|x| x.tracks.iter_mut().find(|t| t.target == s.target))
                {
                    tr.last_report_tick = tick;
                }
            }
            for side in self.sides.iter_mut() {
                side.queue_updates(&mut self.world, &self.vehicles, &self.squads, tick, &mut self.rngs.sensors);
            }
        }
        let jam = self.unit_jam();
        let repeat = (self.data.comms.repeat_s.get() / DT) as u64;
        let repeats = self.data.comms.report_repeats;
        for side in self.sides.iter_mut() {
            events.extend(side.deliver(&mut self.world, tick, &jam, repeat, repeats, &mut self.rngs.comms));
        }

        // 5a. Air support and air defence (plan AIR-SUPPORT), only when the scenario has either.
        if !self.air.is_empty() {
            self.air_step(tick, &mut events);
        }

        // 6. Gunnery.
        let engage: Vec<f64> = self.sides.iter().map(|s| s.doctrine.engagement_range_m.get()).collect();
        let close: Vec<f64> = self.sides.iter().map(|s| s.doctrine.infantry.close_infantry_m.get()).collect();
        let no_effect: Vec<gunnery::NoEffectRule> =
            self.sides.iter().map(|s| gunnery::NoEffectRule::of(&s.doctrine)).collect();
        let inf = gunnery::InfantryGunnery {
            no_effect: &no_effect,
            close_infantry: &close,
            squads: &self.squads,
            map: &self.map,
            td: &self.data.terrain,
        };
        let fired = gunnery::step(
            &mut self.world,
            &self.vehicles,
            &self.loadouts,
            &self.ammo,
            &self.data.penetration,
            &self.data.damage,
            &self.data.smoke,
            &engage,
            &inf,
            self.data.fires.suppression.slow_gain.get(),
            self.data.fires.suppression.guidance_lost_above.get(),
            tick,
            &mut self.rngs.gunnery,
        );
        // 6b. Squad rockets and missiles (plan M8B-AT-TEAMS §2.2), through the same shot path.
        let launched = {
            let ambush: Vec<sim_data::AmbushDoctrine> =
                self.sides.iter().map(|s| s.doctrine.infantry.ambush.clone()).collect();
            let mut actx = antiarmour::Ctx {
                world: &mut self.world,
                squads: &self.squads,
                vehicles: &self.vehicles,
                ammo: &self.ammo,
                pen: &self.data.penetration,
                dmg: &self.data.damage,
                map: &self.map,
                td: &self.data.terrain,
                ambush: &ambush,
                slow_gain: self.data.fires.suppression.slow_gain.get(),
                tick,
                rng: &mut self.rngs.gunnery,
            };
            antiarmour::step(&mut actx)
        };
        for f in fired.into_iter().chain(launched) {
            let p = &f.projectile;
            let r = dist(p.from, p.to);
            let hit = matches!(&p.effect, gunnery::Effect::Shot { outcome, .. } if outcome.hit);
            events.push(Event::Fired { unit: self.world.id[f.shooter], range_m: r, from: p.from, to: p.to, hit });
            let shooter_side = self.world.side[f.shooter];
            if self.world.aircraft(f.shooter) {
                self.air.attacks.push(air::AttackMark {
                    pos: p.to,
                    from: p.from,
                    helicopters: true,
                    side: shooter_side,
                });
            }
            for side in self.sides.iter_mut() {
                let own = side.picture.side == shooter_side;
                // The other side sees the shot if it already has the shooter as a contact.
                let known = own || side.picture.contacts.iter().any(|c| !c.destroyed && dist(c.pos, p.from) < 300.0);
                if known {
                    side.add_shot(ShotView { from: p.from, to: p.to, time_s: tick as f64 * DT, hit, own });
                }
            }
            self.projectiles.push(f.projectile);
        }

        if !self.air.attacks.is_empty() {
            self.air_attack_drill(tick, &mut events);
        }

        // 6a. Small arms and coax (plan M8B-INFANTRY §4).
        {
            let ineffective = self.ineffective_fractions();
            let mut sctx = smallarms::Ctx {
                world: &mut self.world,
                vehicles: &self.vehicles,
                squads: &self.squads,
                map: &self.map,
                td: &self.data.terrain,
                model: &self.data.infantry,
                ineffective: &ineffective,
                slow_gain: self.data.fires.suppression.slow_gain.get(),
                light: self.weather.at(self.start_time_s as f64 + tick as f64 * DT, &self.data.detection).light,
                tick,
                rng: &mut self.rngs.gunnery,
                events: &mut events,
            };
            for v in smallarms::step(&mut sctx) {
                let shooter_side = self.world.side[v.shooter];
                for side in self.sides.iter_mut() {
                    let own = side.picture.side == shooter_side;
                    let known =
                        own || side.picture.contacts.iter().any(|c| !c.destroyed && dist(c.pos, v.from) < 300.0);
                    if known {
                        side.add_shot(ShotView { from: v.from, to: v.to, time_s: tick as f64 * DT, hit: false, own });
                    }
                }
            }
        }

        // 7. Impacts. A command-guided missile misses if its gunner was pinned or lost in flight.
        antiarmour::track_guidance(
            &mut self.projectiles,
            &self.world,
            self.data.infantry.pinned_above.get(),
            self.data.fires.suppression.guidance_lost_above.get(),
        );
        let (hits, flying): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.projectiles).into_iter().partition(|p| p.impact_tick <= tick);
        self.projectiles = flying;
        for p in hits {
            let (target, o) = match &p.effect {
                gunnery::Effect::Smoke { kind, clouds } => {
                    for i in 0..*clouds {
                        let a = i as f64 * 2.4;
                        let off = if *clouds > 1 { 8.0 } else { 0.0 };
                        self.smoke.add(*kind, [p.to[0] + libm::sin(a) * off, p.to[1] + libm::cos(a) * off]);
                    }
                    continue;
                }
                gunnery::Effect::Burst { lethal_radius_m, charge_kg } => {
                    // The round's own charge if the data gives one, else scaled like a shell.
                    let scale = match charge_kg {
                        Some(kg) => libm::cbrt(kg / self.data.air.reference_charge_kg.get()),
                        None => *lethal_radius_m / self.data.fires.effects.personnel_lethal_radius_m.get().max(1e-6),
                    };
                    self.building_hits.push((p.to, scale));
                    let thr = self.ineffective_fractions();
                    smallarms::he_burst(
                        &mut self.world,
                        &self.map,
                        &self.data.terrain,
                        &self.data.infantry,
                        &thr,
                        p.to,
                        *lethal_radius_m,
                        Some(p.shooter),
                        &mut self.rngs.gunnery,
                        &mut events,
                    );
                    continue;
                }
                gunnery::Effect::Shot { target, outcome } => (*target, outcome),
            };
            // Active protection and roof screens (M9 T1/T2): draws only against vehicles that
            // carry them, from the gunnery stream.
            let mut intercepted = None;
            if let Some(th) = p.threat
                && self.world.alive(target)
                && !p.guidance_lost
                && let Some(vi) = self.world.vehicle[target]
            {
                let year = self.years[self.world.side[target].0 as usize];
                let arm = &self.vehicles[vi].armour;
                if let Some(a) = arm.aps.as_ref()
                    && self.world.aps[target] > 0
                {
                    let soft = a.kind == sim_data::ApsKind::SoftKill;
                    let pr = match th {
                        gunnery::Threat::Missile { command_guided, .. } if soft && !command_guided => 0.0,
                        gunnery::Threat::Missile { .. } => a.vs_missile.get(),
                        _ if soft => 0.0,
                        gunnery::Threat::Rocket => a.vs_rocket.get(),
                        gunnery::Threat::HeatRound => a.vs_heat_round.get(),
                    };
                    if pr > 0.0 && sensors::uniform(&mut self.rngs.gunnery) < pr {
                        if !soft {
                            self.world.aps[target] -= 1;
                        }
                        intercepted = Some(false);
                    }
                }
                if intercepted.is_none()
                    && matches!(th, gunnery::Threat::Missile { top_attack: true, .. })
                    && let Some(rs) = arm.roof_screen.as_ref().filter(|r| r.in_service.contains(year))
                    && sensors::uniform(&mut self.rngs.gunnery) < rs.defeat.get()
                {
                    intercepted = Some(true);
                }
            }
            if let Some(screen) = intercepted {
                events.push(Event::ApsIntercept { unit: self.world.id[target], screen });
                continue;
            }
            let lost;
            let o = if p.guidance_lost {
                lost =
                    gunnery::ShotOutcome { hit: false, penetrated: false, kill: None, era_fired: false, ..o.clone() };
                &lost
            } else {
                o
            };
            if o.hit
                && let Some(g) = self.world.gun[p.shooter].as_mut()
            {
                g.note_hit(target, o.penetrated, tick);
            }
            if self.world.alive(target) {
                let sup = &self.data.fires.suppression;
                let add = if !o.hit {
                    sup.near_miss.get()
                } else if !o.penetrated {
                    sup.glancing_hit.get()
                } else {
                    0.0
                };
                let s = &mut self.world.suppression[target];
                *s = (*s + add).min(1.0);
                let bearing = ai::drive::bearing(self.world.transform[target].pos, p.from);
                self.world.smoke[target].last_targeted = Some((tick, bearing));
                // React to ambush (near): a rocket or missile from a squad close by is seen
                // launching (plan M8F1-INFANTRY-AI §2).
                let side = self.world.side[target].0 as usize;
                let close = self.sides[side].doctrine.infantry.react_ambush.close_ambush_m.get();
                if self.world.squad[p.shooter].is_some()
                    && dist(self.world.transform[target].pos, p.from) <= close
                    && let Some(pid) = self.world.platoon[target]
                    && let Some(pl) = self.platoons.iter_mut().find(|x| x.id == pid)
                {
                    pl.ambush = Some((tick, p.from));
                }
            }
            // Aircraft have their own damage table (plan AIR-SUPPORT decision #8).
            if self.world.aircraft(target) {
                let kill = if o.hit && self.world.alive(target) {
                    let pen = if o.penetrated { 1.0 } else { 0.0 };
                    air::aircraft_hit(&self.data.air, pen, 0.5, false, &mut self.rngs.air)
                } else {
                    None
                };
                air::apply_aircraft_hit(&mut self.world, &self.air.assets, target, kill, &mut events);
                events.push(Event::ShotResult { unit: self.world.id[p.shooter], hit: o.hit, kill });
                continue;
            }
            let kill = if o.hit && self.world.alive(target) {
                if o.era_fired {
                    self.world.era[target] = self.world.era[target].saturating_sub(1);
                }
                let kill = gunnery::apply_damage(&mut self.world, target, o.kill, o.sights_damaged);
                let thr = self.ineffective_fractions();
                infantry::carrier_hit(
                    &mut self.world,
                    target,
                    o.penetrated,
                    kill,
                    &self.data.infantry,
                    &thr,
                    Some(p.shooter),
                    &mut self.rngs.gunnery,
                    &mut events,
                );
                kill
            } else {
                None
            };
            events.push(Event::ShotResult { unit: self.world.id[p.shooter], hit: o.hit, kill });
            if o.hit && self.world.side[p.shooter] == self.world.side[target] {
                events.push(Event::Fratricide {
                    side: self.world.side[target],
                    shooter: self.world.id[p.shooter],
                    victim: self.world.id[target],
                });
            }
            if o.hit {
                events.push(Event::Hit { unit: self.world.id[target], penetrated: o.penetrated, kill });
            }
            if kill.is_some() && self.world.condition[target] == Condition::Destroyed {
                let s = self.world.side[p.shooter].0 as usize;
                self.sides[s].mark_destroyed(self.world.transform[target].pos);
            }
        }

        // 7a. Fire support: volleys, rounds in flight, bursts; suppression decays.
        {
            let ineffective = self.ineffective_fractions();
            let (mut volleys, mut he_bursts, mut minefields) = (Vec::new(), Vec::new(), Vec::new());
            let corridors = if self.air.assets.is_empty() {
                Vec::new()
            } else {
                self.air.corridors(&self.world, &self.data.air, &self.data.aircraft, tick)
            };
            let mut fctx = fires::Ctx {
                model: &self.data.fires,
                world: &mut self.world,
                vehicles: &self.vehicles,
                smoke: &mut self.smoke,
                tick,
                rng: &mut self.rngs.fires,
                events: &mut events,
                impacts: &mut self.impacts,
                infantry: &self.data.infantry,
                ineffective: &ineffective,
                map: &self.map,
                td: &self.data.terrain,
                volleys: &mut volleys,
                he_bursts: &mut he_bursts,
                corridors: &corridors,
                minefields: &mut minefields,
                building_hits: &mut self.building_hits,
                reference_charge_kg: self.data.air.reference_charge_kg.get(),
            };
            for (side, pos) in fires::step(&mut self.batteries, &mut fctx) {
                self.sides[side.0 as usize].mark_destroyed(pos);
            }
            // Bombs and rockets from attack passes (plan AIR-SUPPORT §3.4).
            let (due, keep): (Vec<_>, Vec<_>) =
                std::mem::take(&mut self.air.bursts).into_iter().partition(|b| b.tick <= tick);
            self.air.bursts = keep;
            for b in due {
                for (side, pos) in fires::air_burst(&mut fctx, b.side, b.pos, b.scale) {
                    self.sides[side.0 as usize].mark_destroyed(pos);
                }
            }
            self.counter_battery(tick, &volleys, &he_bursts, &mut events);
            self.damage_buildings(&mut events);
            self.lay_minefields(&minefields);
            let decay = self.data.fires.suppression.decay_per_s.get() * DT;
            for s in self.world.suppression.iter_mut() {
                *s = (*s - decay).max(0.0);
            }
            self.impacts.retain(|i| (tick - i.tick) as f64 * DT <= IMPACT_KEEP_S);
            self.observe_bursts();
            if !self.comms.jammers.is_empty() {
                self.silence_jammers(tick, &mut events);
            }
        }

        // 7b. Smoke: self-screening, engine smoke, then the clouds themselves.
        let doctrines: Vec<&sim_data::DoctrinePack> = self.sides.iter().map(|s| &s.doctrine).collect();
        let mut no_displace_smoke = vec![false; self.world.len()];
        for p in self.platoons.iter().filter(|p| p.displace_smoke == ai::picture::DisplaceSmoke::Off) {
            for &k in &p.members {
                no_displace_smoke[k] = true;
            }
        }
        smoke::units(
            &mut self.smoke,
            &mut self.world,
            &self.vehicles,
            &doctrines,
            &self.years,
            &no_displace_smoke,
            tick,
            &mut events,
        );
        self.smoke.step(DT);

        // 8. Mobility.
        let mut strikes = Vec::new();
        let obs = (!self.obstacles.list.is_empty()).then(|| mobility::ObstacleCtx {
            field: &mut self.obstacles,
            model: &self.data.obstacles,
            rng: &mut self.rngs.mines,
            strikes: &mut strikes,
        });
        mobility::step(
            &mut self.world,
            &self.vehicles,
            &self.map,
            &self.data.terrain,
            self.weather.going(),
            &mut events,
            obs,
        );
        self.apply_strikes(strikes, &mut events);
        self.push_through_buildings(&mut events);

        let obs = (!self.obstacles.list.is_empty()).then_some((&mut self.obstacles, &self.data.obstacles));
        infantry::move_squads(&mut self.world, &self.map, &self.data.terrain, &self.data.infantry, &mut events, obs);
        infantry::follow_carriers(&mut self.world);
        if self.world.tow.iter().flatten().any(|t| t.towing.is_some()) {
            let g = Ground::new(&self.map, &self.data.terrain).with_standing_if(&self.standing);
            recovery::tow_step(&mut self.world, &g, self.data.logistics.hitch_m.get());
        }

        // 8a. Direction finding on this tick's transmissions (E9), only with stations that
        // take bearings.
        if self.has_df {
            self.direction_finding(tick, &events);
        }
        for side in self.sides.iter_mut() {
            side.sent.clear();
        }

        // 9. Victory conditions (1 Hz).
        if tick.is_multiple_of(PLATOON_AI_EVERY)
            && !self.ended
            && let Some(v) = self.scenario.victory.clone()
            && let Some((winner, reason)) = self.victory.check(&self.world, &self.scenario, &v, tick as f64 * DT)
        {
            self.ended = true;
            events.push(Event::ScenarioEnd { winner, reason });
        }

        self.tick += 1;
        self.update_pictures();
        events
    }

    /// Reserved demolitions (M8d, 1 Hz; FM 90-7 (1994) reserved targets): a prepared bridge is
    /// blown at its time, on its code word, or when an enemy the side has seen comes within its
    /// distance. Whatever is on the deck is lost.
    fn demolition_step(&mut self, events: &mut Vec<Event>) {
        let now = self.time_s();
        for d in 0..self.obstacles.demolitions.len() {
            let dm = self.obstacles.demolitions[d].clone();
            if dm.blown {
                continue;
            }
            let b = &self.map.bridges[dm.bridge];
            let centre = [b.centre[0] as f64, b.centre[1] as f64];
            let pic = &self.pictures[dm.side.0 as usize];
            let timed = dm.at_s.is_some_and(|t| now >= t);
            let word = dm.code.is_some_and(|w| pic.code_words.iter().any(|c| c.word == w));
            let close = dm.enemy_within_m.is_some_and(|r| {
                pic.live_contacts().any(|c| pic.time_s - c.last_report_s < 30.0 && dist(c.pos, centre) <= r)
            });
            if !(timed || word || close) {
                continue;
            }
            let deck = self.obstacles.blow(&self.data.obstacles, &self.map, d);
            let cell = self.map.manifest.cell_size_m;
            for k in 0..self.world.len() {
                let p = self.world.transform[k].pos;
                let (i, j) = ((p[0] / cell).floor() as u32, (p[1] / cell).floor() as u32);
                if self.world.alive(k)
                    && !self.world.mounted(k)
                    && deck.contains(&(i, j))
                    && gunnery::apply_damage(&mut self.world, k, Some(KillKind::Catastrophic), false).is_some()
                {
                    events.push(Event::Hit {
                        unit: self.world.id[k],
                        penetrated: true,
                        kill: Some(KillKind::Catastrophic),
                    });
                }
            }
            events.push(Event::BridgeBlown { side: dm.side, at: centre });
        }
    }

    /// The platoon an order is addressed to, if it goes over a platoon's net.
    fn addressee_platoon(&self, cmd: &Command) -> Option<PlatoonId> {
        let unit = |id: &EntityId| self.world.index_of(*id).and_then(|k| self.world.platoon[k]);
        let to = |a: &Addressee| match a {
            Addressee::Unit(id) => unit(id),
            Addressee::Platoon(p) => Some(*p),
        };
        match cmd {
            Command::Move { unit: u, .. } | Command::Engage { unit: u, .. } => unit(u),
            Command::Halt { to: a }
            | Command::Resume { to: a }
            | Command::SetSpeed { to: a, .. }
            | Command::WeaponsControl { to: a, .. }
            | Command::Smoke { to: a, .. }
            | Command::SelectAmmo { to: a, .. }
            | Command::FireSmoke { to: a, .. } => to(a),
            Command::PlatoonMove { platoon, .. }
            | Command::SetFormation { platoon, .. }
            | Command::SetTechnique { platoon, .. }
            | Command::Resupply { platoon, .. }
            | Command::Recover { platoon, .. }
            | Command::OccupyPosition { platoon, .. }
            | Command::BreakContact { platoon }
            | Command::Tailgate { platoon, .. } => Some(*platoon),
            _ => None,
        }
    }

    /// Per world index, the chance its transmissions fail now (empty without active jammers).
    fn unit_jam(&self) -> Vec<f64> {
        if !self.comms.any_on() {
            return Vec::new();
        }
        let mut jam = vec![0.0; self.world.len()];
        for p in &self.platoons {
            for &k in &p.members {
                jam[k] = p.jam_p;
            }
        }
        jam
    }

    /// Direction finding (E9): every transmission this tick (platoon reports, crews' spot
    /// reports, a jammer on the air) may be fixed by the enemy's direction finders, at most once
    /// per emitter per the class's fix interval; a fix is an `Emitter` contact in the enemy
    /// picture (FM 34-1 (1994): direction finding locates command posts for targeting; Lawrence,
    /// Air Force Magazine (1982): mobile Soviet stations within about 3.5 deg).
    fn direction_finding(&mut self, tick: u64, events: &[Event]) {
        let mut emissions: Vec<(u64, SideId, Vec2, &'static str)> = Vec::new();
        for e in events {
            if let Event::PlatoonReport { side, platoon, .. } = e
                && let Some(p) = self.platoons.iter().find(|p| p.id == *platoon)
                && let Some(&k) = p.members.iter().find(|&&k| self.world.alive(k) && !self.world.mounted(k))
            {
                emissions.push(((1 << 32) | platoon.0 as u64, *side, self.world.transform[k].pos, "RADIO (DF)"));
            }
        }
        for sd in &self.sides {
            for &k in &sd.sent {
                if let Some(pid) = self.world.platoon[k] {
                    emissions.push((
                        (1 << 32) | pid.0 as u64,
                        self.world.side[k],
                        self.world.transform[k].pos,
                        "RADIO (DF)",
                    ));
                }
            }
        }
        if tick.is_multiple_of(PLATOON_AI_EVERY) {
            for (i, j) in self.comms.jammers.iter().enumerate() {
                if j.on && j.alive && self.data.comms.jammers[j.def].emits() {
                    emissions.push(((2 << 32) | i as u64, j.side, j.pos, "JAMMER (DF)"));
                }
            }
        }
        if emissions.is_empty() {
            return;
        }
        let g = Ground::new(&self.map, &self.data.terrain).with_standing_if(&self.standing);
        let now = tick as f64 * DT;
        for (key, side, pos, name) in emissions {
            let next = &self.df_next;
            let ready = |by: SideId| next.get(&(by.0, key)).is_none_or(|&t| tick >= t);
            let fixes = self.comms.df_fixes(&self.data.comms, &g, side, pos, ready, &mut self.rngs.comms);
            for (by, fix, interval) in fixes {
                self.df_next.insert((by.0, key), tick + interval);
                self.sides[by.0 as usize].add_df_fix(key, fix, now, name);
            }
        }
    }

    /// Bursts that landed this tick near a jammer (E9): it is a truck, so the support class's HE
    /// effects decide whether it is knocked out; a knocked-out jammer goes off the air for good.
    /// Weapon-locating radars and counter-battery damage (TODO F13): each volley fired inside an
    /// enemy radar's coverage may be located; the location reaches the radar's side after its
    /// processing time (FM 3-09.12 (2002) ch. 5). HE bursts on a battery position destroy guns.
    fn counter_battery(
        &mut self,
        tick: u64,
        volleys: &[(SideId, Vec2)],
        bursts: &[(SideId, Vec2)],
        events: &mut Vec<Event>,
    ) {
        if !self.radars.is_empty() {
            for &(side, from) in volleys {
                let found =
                    fires::locate(&self.radars, &self.data.fires, &self.years, side, from, tick, &mut self.rngs.fires);
                self.locating.extend(found);
            }
            let mut i = 0;
            while i < self.locating.len() {
                let (side, at, ready) = self.locating[i];
                if ready <= tick {
                    self.locating.remove(i);
                    self.located[side.0 as usize]
                        .push(ai::picture::LocatedBatteryView { pos: at, time_s: tick as f64 * DT });
                    events.push(Event::BatteryLocated { side, at });
                } else {
                    i += 1;
                }
            }
            for l in self.located.iter_mut() {
                l.retain(|v| tick as f64 * DT - v.time_s <= LOCATION_KEEP_S);
            }
        }
        if !bursts.is_empty() {
            let lost = fires::battery_damage(&mut self.batteries, bursts, &self.data.fires, &mut self.rngs.fires);
            for (side, i, left) in lost {
                let at = self.batteries[i as usize].pos;
                events.push(Event::FireSupport { side, battery: i, at, report: FireReport::GunLost { left } });
            }
        }
    }

    fn silence_jammers(&mut self, tick: u64, events: &mut Vec<Event>) {
        let Some(ce) = self.data.fires.class_effect(sim_data::VehicleClass::Support) else { return };
        let eff = &self.data.fires.effects;
        for imp in self.impacts.iter().filter(|i| i.tick == tick && !i.smoke) {
            let (direct_r, near_r) = (eff.direct_radius_m.get() * imp.scale, eff.near_radius_m.get() * imp.scale);
            for j in self.comms.jammers.iter_mut().filter(|j| j.alive) {
                let d = dist(j.pos, imp.pos);
                if d > near_r {
                    continue;
                }
                let table = if d <= direct_r { &ce.direct } else { &ce.near };
                let kill = gunnery::roll(table, 1.0, 1.0, sensors::uniform(&mut self.rngs.fires));
                if kill.is_some_and(|k| k != KillKind::Crew) {
                    j.alive = false;
                    j.on = false;
                    events.push(Event::JammerSilenced { side: j.side, callsign: j.callsign.clone() });
                }
            }
        }
    }

    /// Switch jammers on and work out each platoon's jamming; a platoon reports it once, with a
    /// rough bearing to the jammer (FM 6-02.53 MIJI report).
    fn update_jamming(&mut self, events: &mut Vec<Event>) {
        let pics = &self.pictures;
        self.comms
            .switch(self.time_s(), |s| pics.get(s.0 as usize).is_some_and(|p| p.live_contacts().next().is_some()));
        let g = Ground::new(&self.map, &self.data.terrain).with_standing_if(&self.standing);
        let model = &self.data.comms;
        let above = model.jammed_above.get();
        for p in self.platoons.iter_mut() {
            let Some(&lead) = p.members.iter().find(|&&k| self.world.alive(k) && !self.world.mounted(k)) else {
                p.jam_p = 0.0;
                continue;
            };
            let pos = self.world.transform[lead].pos;
            let (jp, from) = self.comms.fail_p(model, &g, p.side, pos);
            p.jam_p = jp;
            if jp >= above && !p.jam_reported {
                p.jam_reported = true;
                let at = from.unwrap_or(pos);
                let err = picture::gauss(&mut self.rngs.comms) * 0.1;
                let bearing = wrap(ai::drive::bearing(pos, at) + err);
                events.push(Event::PlatoonReport {
                    side: p.side,
                    platoon: p.id,
                    report: PlatoonReport::Jamming { bearing },
                });
            } else if jp < above * 0.5 {
                p.jam_reported = false;
            }
        }
    }

    /// Who sees the bursts that just landed (TODO E2, plan M8E-RECON-COMMS §2): a side sees a
    /// burst within `IMPACT_VIEW_M` of one of its units (seen and heard nearby), or with a line of
    /// sight from a unit to the burst's column within the observation range,
    /// cut to the visibility and in poor light.
    fn observe_bursts(&mut self) {
        if self.impacts.iter().all(|i| i.seen.is_some()) {
            return;
        }
        let atm = self.weather.at(self.clock_s(), &self.data.detection);
        let vis = 3.912 / atm.beta_visible.max(1e-9);
        let range = self.data.fires.burst_seen_m.get().min(vis) * atm.light.clamp(0.3, 1.0);
        let g = Ground::new(&self.map, &self.data.terrain).with_standing_if(&self.standing);
        let n_sides = self.sides.len();
        for i in self.impacts.iter_mut().filter(|i| i.seen.is_none()) {
            let seen = (0..n_sides)
                .map(|s| {
                    (0..self.world.len()).any(|k| {
                        let w = &self.world;
                        if w.side[k].0 as usize != s || !w.alive(k) {
                            return false;
                        }
                        if w.mounted(k) {
                            return false;
                        }
                        let pos = w.transform[k].pos;
                        let d = dist(pos, i.pos);
                        if d < IMPACT_VIEW_M {
                            return true;
                        }
                        if d > range {
                            return false;
                        }
                        let eye = w.vehicle[k].map_or(1.5, |vi| self.vehicles[vi].dimensions.sight_height_m.get());
                        // The flash, dust and smoke column: a few metres above the ground.
                        let s = terrain::los::sight(&g, pos, eye, i.pos, &[3.0, 10.0]);
                        s.any() && s.transmittance > 0.3
                    })
                })
                .enumerate()
                .fold(0u8, |m, (s, seen)| if seen { m | (1 << s) } else { m });
            i.seen = Some(seen);
        }
    }

    /// Enemy obstacles seen (M8d, 1 Hz): a unit with a line of sight to a point of the obstacle
    /// within its kind's detection range, cut to the visibility and in poor light (estimate: wire
    /// and ditches are hard to see at night even with night sights).
    fn observe_obstacles(&mut self, events: &mut Vec<Event>) {
        if self.obstacles.list.iter().all(|o| o.known.iter().all(|k| *k)) {
            return;
        }
        let atm = self.weather.at(self.clock_s(), &self.data.detection);
        let vis = 3.912 / atm.beta_visible.max(1e-9);
        let light = atm.light.clamp(0.3, 1.0);
        let g = Ground::new(&self.map, &self.data.terrain).with_standing_if(&self.standing);
        for o in 0..self.obstacles.list.len() {
            let ob = &self.obstacles.list[o];
            let range = self.data.obstacles.kinds[ob.kind].detect_range_m.get().min(vis) * light;
            let mut seen = Vec::new();
            for (s, known) in ob.known.iter().enumerate() {
                if *known {
                    continue;
                }
                let spotted = (0..self.world.len()).any(|k| {
                    if self.world.side[k].0 as usize != s || !self.world.alive(k) || self.world.mounted(k) {
                        return false;
                    }
                    let pos = self.world.transform[k].pos;
                    if ob.distance(pos) > range {
                        return false;
                    }
                    let eye = match self.world.vehicle[k] {
                        Some(vi) => self.vehicles[vi].dimensions.sight_height_m.get(),
                        None => 1.5,
                    };
                    let sight = terrain::los::sight(&g, pos, eye, ob.nearest(pos), &[0.5]);
                    sight.any() && sight.transmittance > 0.3
                });
                if spotted {
                    seen.push(s);
                }
            }
            for s in seen {
                if self.obstacles.learn(o, SideId(s as u8)) {
                    events.push(Event::ObstacleSeen { side: SideId(s as u8), obstacle: o as u32 });
                }
            }
        }
    }

    /// Mine strikes from the mobility step (M8d): the field becomes known to the vehicle's side,
    /// the damage is done and reported; squads aboard share the carrier's fate.
    fn apply_strikes(&mut self, strikes: Vec<(usize, usize, obstacles::Strike)>, events: &mut Vec<Event>) {
        use obstacles::Strike;
        for (k, ob, s) in strikes {
            self.obstacles.learn(ob, self.world.side[k]);
            let kill = match s {
                Strike::Kit | Strike::NoEffect => None,
                Strike::Destroyed => Some(KillKind::Catastrophic),
                Strike::Immobilised => Some(KillKind::Mobility),
            };
            let kill = gunnery::apply_damage(&mut self.world, k, kill, false);
            let thr = self.ineffective_fractions();
            infantry::carrier_hit(
                &mut self.world,
                k,
                kill.is_some(),
                kill,
                &self.data.infantry,
                &thr,
                None,
                &mut self.rngs.mines,
                events,
            );
            events.push(Event::MineStrike { unit: self.world.id[k], kit: s == Strike::Kit, kill });
        }
    }

    /// Per side: the strength fraction below which its squads are combat-ineffective.
    fn ineffective_fractions(&self) -> Vec<f64> {
        self.sides.iter().map(|s| s.doctrine.infantry.ineffective_fraction.get()).collect()
    }

    fn platoon_mut(&mut self, side: SideId, id: PlatoonId) -> Option<&mut platoon::Platoon> {
        self.platoons.iter_mut().find(|p| p.id == id && p.side == side)
    }

    /// Compass bearing from vehicle `k` to the nearest live contact of its side's picture, or its
    /// turret heading when none is known.
    fn nearest_threat_bearing(&self, side: SideId, k: usize) -> f64 {
        let pos = self.world.transform[k].pos;
        self.pictures[side.0 as usize]
            .live_contacts()
            .min_by(|a, b| dist(a.pos, pos).total_cmp(&dist(b.pos, pos)))
            .map(|c| ai::drive::bearing(pos, c.pos))
            .unwrap_or_else(|| self.world.gun[k].as_ref().map_or(self.world.transform[k].heading, |g| g.turret))
    }

    /// Break contact (ATP 3-20.15 App. F): screen with smoke and withdraw directly away from the
    /// nearest known threat by the doctrine distance, in column.
    /// Air assets and air defence (plan AIR-SUPPORT): every tick, air defence at the sensor rate.
    fn air_step(&mut self, tick: u64, events: &mut Vec<Event>) {
        let own: Vec<Vec<Vec2>> = self
            .pictures
            .iter()
            .map(|p| p.own.iter().filter(|u| u.condition != Condition::Destroyed).map(|u| u.pos).collect())
            .collect();
        // Names of air defence types, as a crew would identify them.
        let ad_names: Vec<&str> = self
            .vehicles
            .iter()
            .filter(|v| v.air_defence.is_some())
            .map(|v| v.name.as_str())
            .chain(self.squads.iter().filter(|s| !s.anti_air.is_empty()).map(|s| s.name.as_str()))
            .collect();
        let contacts: Vec<Vec<(Vec2, bool, bool)>> = self
            .pictures
            .iter()
            .map(|p| {
                p.live_contacts()
                    .filter(|c| p.time_s - c.last_report_s < 120.0 && !c.kind.is_some_and(|k| k.airborne()))
                    .map(|c| {
                        (
                            c.pos,
                            c.kind == Some(view::ContactKind::Infantry),
                            c.type_name.as_deref().is_some_and(|n| ad_names.contains(&n)),
                        )
                    })
                    .collect()
            })
            .collect();
        let clouds: Vec<Vec2> = self.smoke.clouds.iter().map(|c| c.pos).collect();
        let mut ctx = air::Ctx {
            world: &mut self.world,
            vehicles: &self.vehicles,
            ammo: &self.ammo,
            loadouts: &self.loadouts,
            data: &self.data,
            map: &self.map,
            tick,
            rng: &mut self.rngs.air,
            events,
            projectiles: &mut self.projectiles,
            own: &own,
            contacts: &contacts,
            smoke: &clouds,
            years: &self.years,
            fratricide: self.scenario.realism.fratricide,
        };
        self.air.step(&mut ctx);
        if tick.is_multiple_of(sensors::SENSOR_EVERY) {
            let g = Ground::new(&self.map, &self.data.terrain).with_standing_if(&self.standing);
            self.air.air_defence(&mut ctx, &g);
        }
        self.air_marks(tick, events);
    }

    /// Smoke marks for CAS (plan AIR-SUPPORT §3.3, decision #10; JP 3-09.3 marks): a request
    /// with a SMOKE mark asks the side's first battery with smoke rounds for one marking round
    /// per pass, called so that it fires before the pass's coordination corridor opens (the
    /// FDC delay and the corridor lead ahead of the pass) and lands as the flight runs in.
    fn air_marks(&mut self, tick: u64, events: &mut Vec<Event>) {
        let lead = self.data.air.corridor_lead_s.get();
        for i in 0..self.air.assets.len() {
            let Some((target, due)) = self.air.assets[i].mark_wanted() else { continue };
            let side = self.air.assets[i].side;
            let Some(bi) = self.batteries.iter().position(|b| b.side == side && b.smoke > 0) else { continue };
            let d = &self.data.fires.batteries[self.batteries[bi].def];
            let call_at = due.saturating_sub(
                ((d.fdc_delay_s.get() + lead + self.data.air.mark_margin_s.get()) * TICK_HZ as f64) as u64,
            );
            if tick < call_at {
                continue;
            }
            self.air.assets[i].marked_pass = Some(due);
            let report = match self.batteries[bi].call(d, target, FireKind::Smoke, 1, tick) {
                Ok(eta_s) => FireReport::Accepted { eta_s },
                Err(why) => FireReport::Denied(why),
            };
            events.push(Event::FireSupport { side, battery: bi as u32, at: target, report });
        }
    }

    fn with_air_ctx(&mut self, tick: u64, events: &mut Vec<Event>, f: impl FnOnce(&mut air::Air, &mut air::Ctx)) {
        let own: Vec<Vec<Vec2>> = self
            .pictures
            .iter()
            .map(|p| p.own.iter().filter(|u| u.condition != Condition::Destroyed).map(|u| u.pos).collect())
            .collect();
        let contacts: Vec<Vec<(Vec2, bool, bool)>> = vec![Vec::new(); self.pictures.len()];
        let clouds: Vec<Vec2> = Vec::new();
        let mut ctx = air::Ctx {
            world: &mut self.world,
            vehicles: &self.vehicles,
            ammo: &self.ammo,
            loadouts: &self.loadouts,
            data: &self.data,
            map: &self.map,
            tick,
            rng: &mut self.rngs.air,
            events,
            projectiles: &mut self.projectiles,
            own: &own,
            contacts: &contacts,
            smoke: &clouds,
            years: &self.years,
            fratricide: self.scenario.realism.fratricide,
        };
        f(&mut self.air, &mut ctx);
    }

    fn request_air(&mut self, side: SideId, asset: u32, req: ai::picture::AirRequest, events: &mut Vec<Event>) {
        let tick = self.tick;
        self.with_air_ctx(tick, events, |a, ctx| a.request(ctx, side, asset, req));
    }

    fn abort_air(&mut self, side: SideId, asset: u32, events: &mut Vec<Event>) {
        let tick = self.tick;
        self.with_air_ctx(tick, events, |a, ctx| a.abort(ctx, side, asset));
    }

    fn return_air(&mut self, side: SideId, asset: u32, events: &mut Vec<Event>) {
        let tick = self.tick;
        self.with_air_ctx(tick, events, |a, ctx| a.return_home(ctx, side, asset));
    }

    /// React to air attack (plan AIR-SUPPORT §5; FM 44-8 (1981) small unit self-defence against
    /// air attack and the FM 17-15 (1996) platoon drill, as summarised in the plan: report, move
    /// out of the line of the attack and open the intervals, return fire under the weapons
    /// control status). A moving platoon set to DISPERSE sidesteps off the attack line, every
    /// other vehicle to the other side, then goes on with its route.
    fn air_attack_drill(&mut self, tick: u64, events: &mut Vec<Event>) {
        let radius = self.data.air.air_attack_radius_m.get();
        let off = self.data.air.disperse_m.get();
        for (pid, from, helicopters) in air::attacked_platoons(&self.world, &self.air.attacks, radius) {
            let Some(pi) = self.platoons.iter().position(|p| p.id == pid) else { continue };
            let p = &self.platoons[pi];
            let recent = p.air_attack_tick.is_some_and(|t| tick.saturating_sub(t) < 30 * TICK_HZ as u64);
            let members = p.members.clone();
            let (side, reaction) = (p.side, p.air_reaction);
            self.platoons[pi].air_attack_tick = Some(tick);
            if recent {
                continue;
            }
            let alive: Vec<usize> = members.iter().copied().filter(|&k| self.world.alive(k)).collect();
            if alive.is_empty() {
                continue;
            }
            let n = alive.len() as f64;
            let c = [
                alive.iter().map(|&k| self.world.transform[k].pos[0]).sum::<f64>() / n,
                alive.iter().map(|&k| self.world.transform[k].pos[1]).sum::<f64>() / n,
            ];
            let bearing = ai::drive::bearing(c, from);
            events.push(Event::PlatoonReport {
                side,
                platoon: pid,
                report: PlatoonReport::AirAttack { helicopters, bearing, reaction },
            });
            if reaction != ai::picture::AirReaction::Disperse {
                continue;
            }
            for (j, &k) in alive.iter().enumerate() {
                let pos = self.world.transform[k].pos;
                let Some(ai) = self.world.ai[k].as_mut() else { continue };
                if let world::Order::Move { route, segment, .. } = &mut ai.order
                    && *segment < route.len()
                {
                    let side_sign = if j % 2 == 0 { 1.0 } else { -1.0 };
                    let perp = bearing + side_sign * std::f64::consts::FRAC_PI_2;
                    let p = [pos[0] + libm::sin(perp) * off, pos[1] + libm::cos(perp) * off];
                    route.insert(*segment, p);
                }
            }
        }
    }

    fn break_contact(&mut self, side: SideId, id: PlatoonId, events: &mut Vec<Event>) {
        let Some(pi) = self.platoons.iter().position(|p| p.id == id && p.side == side) else { return };
        let alive = self.platoons[pi].alive_members(&self.world);
        let Some(&lead) = alive.first() else { return };
        let n = alive.len() as f64;
        let centre = [
            alive.iter().map(|&k| self.world.transform[k].pos[0]).sum::<f64>() / n,
            alive.iter().map(|&k| self.world.transform[k].pos[1]).sum::<f64>() / n,
        ];
        let pic = &self.pictures[side.0 as usize];
        let seen =
            pic.live_contacts().min_by(|a, b| dist(a.pos, centre).total_cmp(&dist(b.pos, centre))).map(|c| c.pos);
        // With nothing seen, the platoon falls back from the way it was facing.
        let threat = seen.unwrap_or_else(|| {
            let h = self.platoons[pi].heading;
            [centre[0] + libm::sin(h) * 1000.0, centre[1] + libm::cos(h) * 1000.0]
        });
        let away = ai::drive::bearing(threat, centre);
        let distance = self.sides[side.0 as usize].doctrine.break_contact_distance_m.get();
        let Some(vi) = self.world.vehicle[lead] else { return };
        let Some(layer) = self.map.mobility(&self.vehicles[vi].id) else { return };
        let cell = self.map.manifest.cell_size_m;
        let (w, h) = (self.map.manifest.width_m(), self.map.manifest.height_m());
        // Straight away if a route exists, else fan out to either side.
        let mut dest = None;
        for step in 0..9 {
            let off = (step as f64 / 2.0).ceil() * 20f64.to_radians() * if step % 2 == 0 { 1.0 } else { -1.0 };
            let b = away + off;
            let d = [centre[0] + libm::sin(b) * distance, centre[1] + libm::cos(b) * distance];
            let d = [d[0].clamp(cell, w - cell), d[1].clamp(cell, h - cell)];
            if dist(d, centre) > distance * 0.5 && self.pathfinder.find(&layer.speed, cell, centre, d).is_some() {
                dest = Some(d);
                break;
            }
        }
        let year = self.years[side.0 as usize];
        // Smoke screens against someone: none without a threat in the picture.
        for &k in alive.iter().filter(|_| seen.is_some()) {
            if smoke::launch(
                &mut self.smoke,
                &mut self.world,
                &self.vehicles,
                k,
                away + std::f64::consts::PI,
                year,
                self.tick,
            ) {
                events.push(Event::SmokeLaunched { unit: self.world.id[k], auto: false });
            }
        }
        let Some(dest) = dest else {
            events.push(Event::PlatoonReport { side, platoon: id, report: PlatoonReport::NoRoute });
            return;
        };
        let p = &mut self.platoons[pi];
        p.formation = sim_data::Formation::Column;
        p.technique = sim_data::Technique::Traveling;
        p.speed_limit = None;
        p.order = platoon::PlatoonOrder::new_move(dest, Vec::new());
        p.held = None;
        p.resume = None;
        p.replanned = 0;
        p.contact_reported = false;
        p.withdraw = true;
        events.push(Event::OrderReceived { side, to: Addressee::Platoon(id) });
        events.push(Event::PlatoonReport {
            side,
            platoon: id,
            report: PlatoonReport::BreakingContact { threat: seen },
        });
    }

    /// A point inside the map: orders cannot send anyone over the edge, where no route ends.
    fn on_map(&self, p: Vec2) -> Vec2 {
        let m = &self.map.manifest;
        let e = 2.0 * m.cell_size_m;
        [p[0].clamp(e, m.width_m() - e), p[1].clamp(e, m.height_m() - e)]
    }

    fn members(&self, side: SideId, to: Addressee) -> Vec<usize> {
        match to {
            Addressee::Unit(u) => self.world.index_of(u).filter(|&k| self.world.side[k] == side).into_iter().collect(),
            Addressee::Platoon(p) => self
                .platoons
                .iter()
                .find(|x| x.id == p && x.side == side)
                .map(|x| x.members.clone())
                .unwrap_or_default(),
        }
    }

    /// Deliver an order. A new direct movement order replaces whatever the platoon had queued.
    fn apply(&mut self, c: &TimedCommand, events: &mut Vec<Event>) {
        let replaced = match &c.cmd {
            Command::PlatoonMove { platoon, .. }
            | Command::OccupyPosition { platoon, .. }
            | Command::Resupply { platoon, .. }
            | Command::Tailgate { platoon, .. }
            | Command::Recover { by: platoon, .. }
            | Command::SetPlan { platoon, .. }
            | Command::BreakContact { platoon } => Some(*platoon),
            Command::Reverse { to: Addressee::Platoon(p), .. } => Some(*p),
            Command::Move { unit, .. } => self.world.index_of(*unit).and_then(|k| self.world.platoon[k]),
            _ => None,
        };
        if let Some(pid) = replaced
            && let Some(p) = self.platoon_mut(c.side, pid)
        {
            p.queue.clear();
        }
        self.execute(c, events);
    }

    fn execute(&mut self, c: &TimedCommand, events: &mut Vec<Event>) {
        match &c.cmd {
            Command::Reverse { to, distance_m } => {
                for k in self.members(c.side, *to) {
                    if !self.world.can_move(k) {
                        continue;
                    }
                    let t = &self.world.transform[k];
                    let (sh, ch) = (libm::sin(t.heading), libm::cos(t.heading));
                    let at = [t.pos[0] - sh * distance_m, t.pos[1] - ch * distance_m];
                    if let Some(ai) = self.world.ai[k].as_mut() {
                        ai.order = world::Order::Reverse { to: at };
                        ai.held = None;
                        ai.set = false;
                        ai.position_note = None;
                    }
                    if let Some(m) = self.world.mobility[k].as_mut() {
                        m.stalled_s = 0.0;
                    }
                }
                match to {
                    Addressee::Platoon(pid) => {
                        if let Some(p) = self.platoon_mut(c.side, *pid) {
                            p.order = platoon::PlatoonOrder::None;
                            p.plan = None;
                            p.held = None;
                            p.withdraw = false;
                        }
                    }
                    Addressee::Unit(u) => {
                        if let Some(k) = self.world.index_of(*u)
                            && let Some(pid) = self.world.platoon[k]
                            && let Some(p) = self.platoon_mut(c.side, pid)
                        {
                            p.order = platoon::PlatoonOrder::None;
                            p.plan = None;
                        }
                    }
                }
                events.push(Event::OrderReceived { side: c.side, to: *to });
            }
            Command::QueueOrder { platoon, then } => {
                if matches!(**then, Command::QueueOrder { .. }) {
                    return;
                }
                if let Some(p) = self.platoon_mut(c.side, *platoon)
                    && p.queue.len() < MAX_QUEUE
                {
                    p.queue.push((**then).clone());
                    events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*platoon) });
                }
            }
            Command::Move { unit, destination, via, speed_limit_mps } => {
                let destination = &self.on_map(*destination);
                let via: &Vec<Vec2> = &via.iter().map(|&v| self.on_map(v)).collect();
                let Some(k) = self.world.index_of(*unit) else { return };
                if self.world.side[k] != c.side || !self.world.can_move(k) || self.world.mounted(k) {
                    return;
                }
                if self.world.squad[k].as_ref().is_some_and(|s| s.ineffective) {
                    return; // combat-ineffective: defends in place
                }
                if self.world.squad[k].is_some() {
                    if let Some(pid) = self.world.platoon[k]
                        && let Some(p) = self.platoon_mut(c.side, pid)
                    {
                        p.order = platoon::PlatoonOrder::None;
                    }
                    let pos = self.world.transform[k].pos;
                    if let Some(s) = self.world.squad[k].as_mut() {
                        s.boarding = None;
                    }
                    match infantry::foot_route(
                        &self.map,
                        &self.layers,
                        c.side,
                        &mut self.pathfinder,
                        pos,
                        via,
                        *destination,
                    ) {
                        Some(route) => {
                            let length = route.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>();
                            self.world.set_route(k, route, *speed_limit_mps, None, false, 2.0);
                            events.push(Event::RoutePlanned { unit: *unit, length_m: length });
                        }
                        None => events.push(Event::NoRoute { unit: *unit }),
                    }
                    return;
                }
                let Some(vi) = self.world.vehicle[k] else { return };
                // A single-vehicle order detaches it from its platoon's current task.
                if let Some(pid) = self.world.platoon[k]
                    && let Some(p) = self.platoon_mut(c.side, pid)
                {
                    p.order = platoon::PlatoonOrder::None;
                    p.plan = None;
                }
                let layer = self.map.mobility(&self.vehicles[vi].id).expect("checked at spawn");
                let pos = self.world.transform[k].pos;
                let cell = self.map.manifest.cell_size_m;
                match self.pathfinder.find_via(&layer.speed, cell, pos, via, *destination) {
                    Some((route, _)) => {
                        let length = route.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>();
                        self.world.set_route(k, route, *speed_limit_mps, None, false, ai::drive::ARRIVAL_RADIUS);
                        events.push(Event::RoutePlanned { unit: *unit, length_m: length });
                    }
                    None => events.push(Event::NoRoute { unit: *unit }),
                }
            }
            Command::Halt { to } => {
                for k in self.members(c.side, *to) {
                    self.world.halt(k);
                    events.push(Event::Halted { unit: self.world.id[k] });
                }
                if let Addressee::Platoon(p) = to
                    && let Some(p) = self.platoon_mut(c.side, *p)
                {
                    p.halt();
                    if let Some(st) = p.plan.as_mut() {
                        st.paused = true;
                    }
                    events.push(Event::OrderReceived { side: c.side, to: *to });
                }
            }
            Command::Resume { to } => {
                let resumed = match to {
                    Addressee::Platoon(p) => self.platoon_mut(c.side, *p).is_some_and(|p| {
                        let was_paused = p.plan.as_mut().is_some_and(|st| std::mem::take(&mut st.paused));
                        match p.held.take() {
                            Some(o) => {
                                p.order = o;
                                p.replanned = 0;
                                p.contact_reported = false;
                                true
                            }
                            None => was_paused,
                        }
                    }),
                    Addressee::Unit(_) => self.members(c.side, *to).into_iter().any(|k| self.world.resume(k)),
                };
                if resumed {
                    events.push(Event::OrderReceived { side: c.side, to: *to });
                }
            }
            Command::SetSpeed { to, speed_limit_mps } => {
                match to {
                    Addressee::Platoon(p) => {
                        if let Some(p) = self.platoon_mut(c.side, *p) {
                            p.speed_limit = *speed_limit_mps;
                            let v = speed_limit_mps.map_or(SpeedSetting::Max, SpeedSetting::Limit);
                            p.rewrite_leg(|l| l.speed = Some(v));
                        }
                    }
                    Addressee::Unit(_) => {
                        for k in self.members(c.side, *to) {
                            self.world.set_speed_limit(k, *speed_limit_mps);
                        }
                    }
                }
                events.push(Event::OrderReceived { side: c.side, to: *to });
            }
            Command::WeaponsControl { to, status } => {
                for k in self.members(c.side, *to) {
                    self.world.weapons[k] = *status;
                }
                if let Addressee::Platoon(p) = to
                    && let Some(p) = self.platoon_mut(c.side, *p)
                {
                    p.rewrite_leg(|l| l.weapons = Some(*status));
                }
                events.push(Event::OrderReceived { side: c.side, to: *to });
            }
            Command::Engage { unit, contact } => {
                let Some(k) = self.world.index_of(*unit).filter(|&k| self.world.side[k] == c.side) else { return };
                // Lay on the crew's own track nearest the reported contact position.
                let Some(cpos) = self.pictures[c.side.0 as usize].contact(*contact).map(|x| x.pos) else { return };
                let best = self.world.sensors[k].as_ref().and_then(|s| {
                    s.tracks
                        .iter()
                        .min_by(|a, b| {
                            dist(self.world.transform[a.target].pos, cpos)
                                .total_cmp(&dist(self.world.transform[b.target].pos, cpos))
                        })
                        .map(|t| t.target)
                });
                if let Some(g) = self.world.gun[k].as_mut() {
                    g.assigned = best;
                    g.ordered = best.is_some();
                }
                if self.world.weapons[k] == WeaponsStatus::Hold {
                    self.world.weapons[k] = WeaponsStatus::Tight;
                }
            }
            Command::PlatoonMove { platoon, destination, via, formation, technique, speed_limit_mps } => {
                let (dest, f, t) = (self.on_map(*destination), *formation, *technique);
                let via: Vec<Vec2> = via.iter().map(|&v| self.on_map(v)).collect();
                if let Some(p) = self.platoon_mut(c.side, *platoon) {
                    if let Some(f) = f {
                        p.formation = f;
                    }
                    p.technique = t;
                    p.speed_limit = *speed_limit_mps;
                    p.order = platoon::PlatoonOrder::new_move(dest, via);
                    p.plan = None;
                    p.held = None;
                    p.withdraw = false;
                    p.replanned = 0;
                    p.contact_reported = false;
                    events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*platoon) });
                }
            }
            Command::SetFormation { platoon, formation } => {
                let f = *formation;
                if let Some(p) = self.platoon_mut(c.side, *platoon) {
                    p.formation = f;
                    p.replanned = 0;
                    p.rewrite_leg(|l| l.formation = Some(f));
                }
            }
            Command::SetTechnique { platoon, technique } => {
                let t = *technique;
                if let Some(p) = self.platoon_mut(c.side, *platoon) {
                    p.technique = t;
                    p.rewrite_leg(|l| l.technique = Some(t));
                    events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*platoon) });
                }
            }
            Command::Smoke { to, mode } => {
                for k in self.members(c.side, *to) {
                    let year = self.years[c.side.0 as usize];
                    match mode {
                        SmokeMode::Screen => {
                            let bearing = self.nearest_threat_bearing(c.side, k);
                            if smoke::launch(
                                &mut self.smoke,
                                &mut self.world,
                                &self.vehicles,
                                k,
                                bearing,
                                year,
                                self.tick,
                            ) {
                                events.push(Event::SmokeLaunched { unit: self.world.id[k], auto: false });
                            }
                        }
                        SmokeMode::EngineOn | SmokeMode::EngineOff => {
                            let has = self.world.vehicle[k].is_some_and(|vi| self.vehicles[vi].engine_smoke.is_some());
                            if has {
                                self.world.smoke[k].engine_on = *mode == SmokeMode::EngineOn;
                            }
                        }
                    }
                }
                events.push(Event::OrderReceived { side: c.side, to: *to });
            }
            Command::BreakContact { platoon } => {
                if let Some(p) = self.platoon_mut(c.side, *platoon) {
                    p.plan = None;
                }
                self.break_contact(c.side, *platoon, events)
            }
            Command::SetPlan { platoon, plan, start } => {
                let mut on_map = plan.clone();
                for s in &mut on_map.steps {
                    s.at = self.on_map(s.at);
                }
                let plan = &on_map;
                let Some(p) = self.platoon_mut(c.side, *platoon) else { return };
                p.finished.clear();
                if plan.steps.is_empty() {
                    p.plan = None;
                } else if let Some(idx) = plan.index_of(*start) {
                    p.plan = Some(match p.plan.take() {
                        Some(old) => old.edited(plan.clone(), idx),
                        None => {
                            p.held = None;
                            plan::PlanState::new(plan.clone(), idx)
                        }
                    });
                } else {
                    return;
                }
                events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*platoon) });
            }
            Command::SelectAmmo { to, kind } => {
                for k in self.members(c.side, *to) {
                    if let Some(g) = self.world.gun[k].as_mut() {
                        g.selected = *kind;
                    }
                }
                events.push(Event::OrderReceived { side: c.side, to: *to });
            }
            Command::FireSmoke { to, at, rounds } => {
                let members: Vec<usize> = self
                    .members(c.side, *to)
                    .into_iter()
                    .filter(|&k| self.world.alive(k) && self.world.condition[k] != Condition::FirepowerKill)
                    .collect();
                let n = members.len() as f64;
                let from = members.first().map_or(*at, |&k| self.world.transform[k].pos);
                let b = ai::drive::bearing(from, *at);
                for (i, &k) in members.iter().enumerate() {
                    // Spread the platoon's rounds across a screen, 40 m apart, square to the line of fire.
                    let off = (i as f64 - (n - 1.0) / 2.0) * 40.0;
                    let aim = [at[0] + libm::cos(b) * off, at[1] - libm::sin(b) * off];
                    if let Some(g) = self.world.gun[k].as_mut() {
                        g.mission = Some(gunnery::SmokeMission { at: aim, rounds_left: (*rounds).max(1) });
                    }
                }
                events.push(Event::OrderReceived { side: c.side, to: *to });
            }
            Command::AutoCommander { on } => {
                let side = c.side;
                self.set_ai_enabled(side, *on);
            }
            Command::CallForFire { battery, at, kind, volleys } => {
                let Some(b) = self.batteries.get_mut(*battery as usize).filter(|b| b.side == c.side) else { return };
                let d = &self.data.fires.batteries[b.def];
                let report = match b.call(d, *at, *kind, *volleys, self.tick) {
                    Ok(eta_s) => FireReport::Accepted { eta_s },
                    Err(why) => FireReport::Denied(why),
                };
                events.push(Event::FireSupport { side: c.side, battery: *battery, at: *at, report });
            }
            Command::AdjustFire { battery, shift, volleys } => {
                let Some(b) = self.batteries.get_mut(*battery as usize).filter(|b| b.side == c.side) else { return };
                let d = &self.data.fires.batteries[b.def];
                let (at, report) = match b.adjust(d, *shift, *volleys, self.tick) {
                    Ok((at, eta_s)) => (at, FireReport::Accepted { eta_s }),
                    Err(why) => (b.last_aim.map_or(b.pos, |a| a.0), FireReport::Denied(why)),
                };
                events.push(Event::FireSupport { side: c.side, battery: *battery, at, report });
            }
            Command::CeaseFire { battery } => {
                let Some(b) = self.batteries.get_mut(*battery as usize).filter(|b| b.side == c.side) else { return };
                let at = b.mission.as_ref().map_or(b.pos, |m| m.at);
                if fires::cease(b) {
                    events.push(Event::FireSupport { side: c.side, battery: *battery, at, report: FireReport::Ceased });
                }
            }
            Command::SetContactReaction { platoon, reaction } => {
                if let Some(p) = self.platoon_mut(c.side, *platoon) {
                    p.contact_reaction = *reaction;
                    let r = *reaction;
                    p.rewrite_leg(|l| l.on_contact = Some(r));
                    events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*platoon) });
                }
            }
            Command::SetAirReaction { platoon, reaction } => {
                if let Some(p) = self.platoon_mut(c.side, *platoon) {
                    p.air_reaction = *reaction;
                    let r = *reaction;
                    p.rewrite_leg(|l| l.on_air_attack = Some(r));
                    events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*platoon) });
                }
            }
            Command::SetDisplaceSmoke { platoon, setting } => {
                if let Some(p) = self.platoon_mut(c.side, *platoon) {
                    p.displace_smoke = *setting;
                    let v = *setting;
                    p.rewrite_leg(|l| l.smoke_on_displacement = Some(v));
                    events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*platoon) });
                }
            }
            Command::RequestAir { asset, request } => self.request_air(c.side, *asset, request.clone(), events),
            Command::AbortAir { asset } => self.abort_air(c.side, *asset, events),
            Command::ReturnAir { asset } => self.return_air(c.side, *asset, events),
            Command::SetObstacleReaction { platoon, reaction } => {
                if let Some(p) = self.platoon_mut(c.side, *platoon) {
                    p.obstacle_reaction = *reaction;
                    let r = *reaction;
                    p.rewrite_leg(|l| l.on_obstacle = Some(r));
                    events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*platoon) });
                }
            }
            Command::SetAmbushReaction { platoon, reaction } => {
                if let Some(p) = self.platoon_mut(c.side, *platoon) {
                    p.ambush_reaction = *reaction;
                    let r = *reaction;
                    p.rewrite_leg(|l| l.on_ambush = Some(r));
                    events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*platoon) });
                }
            }
            Command::SetBuiltUp { platoon, built_up } => {
                if let Some(p) = self.platoon_mut(c.side, *platoon) {
                    p.built_up = *built_up;
                    let b = *built_up;
                    p.rewrite_leg(|l| l.built_up = Some(b));
                    events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*platoon) });
                }
            }
            Command::SetShiftFire { platoon, shift_fire } => {
                let f = *shift_fire;
                if let Some(p) = self.platoon_mut(c.side, *platoon) {
                    p.rewrite_leg(|l| l.shift_fire = Some(f));
                    events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*platoon) });
                }
                if let Some(pi) = self.platoons.iter().position(|p| p.side == c.side && p.id == *platoon) {
                    platoon::set_shift_fire(&mut self.platoons[pi], &mut self.world, f);
                }
            }
            Command::CodeWord { word } => {
                let s = &mut self.sides[c.side.0 as usize];
                // Every platoon hears the word at once unless its net is jammed; those that hear it
                // acknowledge a few seconds later, one after another (plan M8E-RECON-COMMS §4).
                let mut missed = Vec::new();
                let mut n = 0;
                let seed = self.scenario.seed;
                for p in
                    self.platoons.iter().filter(|p| p.side == c.side && p.members.iter().any(|&k| self.world.alive(k)))
                {
                    let key = seed ^ (self.tick << 16) ^ ((p.id.0 as u64) << 8) ^ *word as u64;
                    if p.jam_p > 0.0 && comms::keyed_uniform(key) < p.jam_p {
                        missed.push(p.id);
                        continue;
                    }
                    n += 1;
                    self.acks.push((self.tick + ((4.0 + 1.5 * n as f64) / DT) as u64, c.side, p.id, *word));
                }
                s.picture.code_words.retain(|w| w.word != *word);
                self.acks.retain(|a| !(a.1 == c.side && a.3 == *word && a.0 < self.tick));
                s.picture.code_words.push(ai::picture::CodeWordView {
                    word: *word,
                    tick: self.tick,
                    acked: Vec::new(),
                    missed,
                });
                events.push(Event::CodeWordSent { side: c.side, word: *word });
            }
            Command::AddGraphic { graphic } => {
                let s = &mut self.sides[c.side.0 as usize];
                s.next_graphic += 1;
                let mut g = graphic.clone();
                g.id = s.next_graphic;
                s.picture.graphics.push(g);
            }
            Command::RemoveGraphic { id } => {
                self.sides[c.side.0 as usize].picture.graphics.retain(|g| g.id != *id);
            }
            Command::UpdateGraphic { id, graphic } => {
                let s = &mut self.sides[c.side.0 as usize];
                if let Some(g) = s.picture.graphics.iter_mut().find(|g| g.id == *id) {
                    g.label = graphic.label.clone();
                    g.kind = graphic.kind.clone();
                }
            }
            Command::RemoveTrigger { id } => {
                let s = &mut self.sides[c.side.0 as usize];
                s.triggers.retain(|t| t.id != *id || t.fired);
                s.picture.triggers = control::views(&s.triggers);
            }
            Command::UpdateTrigger { id, condition } => {
                let s = &mut self.sides[c.side.0 as usize];
                let sign = control::reference_sign(&s.picture, condition);
                if let Some(t) = s.triggers.iter_mut().find(|t| t.id == *id && !t.fired) {
                    t.condition = condition.clone();
                    t.reference_sign = sign;
                }
                s.picture.triggers = control::views(&s.triggers);
            }
            Command::AddTrigger { condition, then } => {
                let s = &mut self.sides[c.side.0 as usize];
                let sign = control::reference_sign(&s.picture, condition);
                // Ids stay unique after a cancel (same as len + 1 while none was removed).
                let id = s.triggers.iter().map(|t| t.id).max().unwrap_or(0) + 1;
                s.triggers.push(control::Trigger {
                    id,
                    condition: condition.clone(),
                    then: (**then).clone(),
                    fired: false,
                    reference_sign: sign,
                });
                s.picture.triggers = control::views(&s.triggers);
            }
            Command::Logpac { platoons, kind } => {
                if !c.generated {
                    return;
                }
                if let LogpacKind::Battery { battery, he, smoke } = *kind {
                    if let Some(b) = self.batteries.get_mut(battery as usize).filter(|b| b.side == c.side) {
                        b.he += he;
                        b.smoke += smoke;
                        events.push(Event::FireSupport {
                            side: c.side,
                            battery,
                            at: b.pos,
                            report: FireReport::Resupplied { he, smoke },
                        });
                    }
                    return;
                }
                for p in self.platoons.iter().filter(|p| p.side == c.side && platoons.contains(&p.id)) {
                    let mut any = false;
                    for &k in &p.members {
                        let Some(vi) = self.world.vehicle[k].filter(|_| self.world.alive(k)) else { continue };
                        match *kind {
                            LogpacKind::Rearm { fraction } => {
                                logistics::rearm(&mut self.world, k, &self.vehicles[vi], fraction)
                            }
                            LogpacKind::Refuel { fraction } => {
                                logistics::refuel(&mut self.world, k, &self.vehicles[vi], fraction)
                            }
                            LogpacKind::Battery { .. } => {}
                        }
                        any = true;
                    }
                    if any {
                        events.push(Event::PlatoonReport {
                            side: c.side,
                            platoon: p.id,
                            report: PlatoonReport::LogpacReceived { refuel: matches!(kind, LogpacKind::Refuel { .. }) },
                        });
                    }
                }
            }
            Command::Resupply { platoon, point } => {
                let Some(pi) = logistics::point_of(&self.supply, c.side, *point) else { return };
                let at = self.supply[pi].pos;
                let world = &self.world;
                let Some(p) = self.platoons.iter_mut().find(|p| p.side == c.side && p.id == *platoon) else { return };
                // Wait on the side the platoon comes from, so the queue does not cross the point.
                let movers: Vec<usize> = p.members.iter().copied().filter(|&k| world.alive(k)).collect();
                let n = movers.len().max(1) as f64;
                let cx = movers.iter().map(|&k| world.transform[k].pos[0]).sum::<f64>() / n;
                let cy = movers.iter().map(|&k| world.transform[k].pos[1]).sum::<f64>() / n;
                let approach = if dist([cx, cy], at) > 1.0 { ai::drive::bearing(at, [cx, cy]) } else { 0.0 };
                p.order = platoon::PlatoonOrder::Resupply {
                    point: pi,
                    approach,
                    members: vec![logistics::ServiceState::waiting(); p.members.len()],
                    arrived: false,
                };
                p.plan = None;
                p.held = None;
                p.withdraw = false;
                events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*platoon) });
            }
            Command::Tailgate { platoon, trucks } => {
                let own = |p: &&platoon::Platoon, id: PlatoonId| p.side == c.side && p.id == id;
                let world = &self.world;
                let is_trucks = |p: &platoon::Platoon| p.members.iter().any(|&k| world.cargo[k].is_some());
                let (Some(served), Some(supply)) = (
                    self.platoons.iter().find(|p| own(p, *platoon) && !p.dismount && !is_trucks(p)),
                    self.platoons.iter().find(|p| own(p, *trucks) && is_trucks(p)),
                ) else {
                    return;
                };
                // Release point: behind the platoon, away from where it faces.
                let alive: Vec<usize> = served.members.iter().copied().filter(|&k| world.alive(k)).collect();
                if alive.is_empty() {
                    return;
                }
                let n = alive.len() as f64;
                let cx = alive.iter().map(|&k| world.transform[k].pos[0]).sum::<f64>() / n;
                let cy = alive.iter().map(|&k| world.transform[k].pos[1]).sum::<f64>() / n;
                let (h, back) = (served.heading, self.data.logistics.release_m.get());
                let release = [cx - libm::sin(h) * back, cy - libm::cos(h) * back];
                let targets = served.members.clone();
                let home: Vec<Vec2> = supply.members.iter().map(|&k| world.transform[k].pos).collect();
                let jobs = vec![
                    platoon::TruckJob {
                        serving: None,
                        at_vehicle: false,
                        st: logistics::ServiceState::new(),
                        finished: Vec::new(),
                    };
                    supply.members.len()
                ];
                let served_members = served.members.clone();
                for k in served_members {
                    self.world.halt(k);
                }
                let p = self.platoons.iter_mut().find(|p| p.side == c.side && p.id == *platoon).expect("found above");
                // A platoon set in its position stays set in it after the trucks leave.
                let after = matches!(p.order, platoon::PlatoonOrder::Occupy { reported: true, .. })
                    .then(|| Box::new(p.order.clone()));
                p.order = platoon::PlatoonOrder::Tailgate {
                    trucks: *trucks,
                    members: vec![logistics::ServiceState::new(); targets.len()],
                    after,
                };
                p.plan = None;
                p.held = None;
                p.withdraw = false;
                let q = self.platoons.iter_mut().find(|p| p.side == c.side && p.id == *trucks).expect("found above");
                q.order = platoon::PlatoonOrder::Deliver {
                    to: *platoon,
                    targets,
                    release,
                    home,
                    phase: platoon::DeliverPhase::Gather,
                    jobs,
                };
                q.plan = None;
                q.held = None;
                events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*platoon) });
                events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*trucks) });
            }
            Command::RetrieveBridge { platoon } => {
                let world = &self.world;
                let obstacles = &self.obstacles;
                let Some(p) = self.platoons.iter_mut().find(|p| p.side == c.side && p.id == *platoon) else { return };
                let Some((k, (o, li))) = p
                    .members
                    .iter()
                    .copied()
                    .filter(|&k| world.can_move(k))
                    .find_map(|k| Some((k, obstacles.kits.get(&k)?.laid?)))
                else {
                    return;
                };
                let lane = &obstacles.list[o].lanes[li];
                let pos = world.transform[k].pos;
                let end = if dist(pos, lane.a) <= dist(pos, lane.b) { lane.a } else { lane.b };
                p.order = platoon::PlatoonOrder::Retrieve { vehicle: k, end, started: None };
                p.plan = None;
                p.held = None;
                p.wait_lane = None;
                events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*platoon) });
            }
            Command::BuildObstacle { platoon, kind, from, to } => {
                let model = &self.data.obstacles;
                let Some(ki) = model.kind_index(kind) else { return };
                let Some(per) = model.kinds[ki].build_s_per_100m.as_ref().map(|s| s.get()) else { return };
                let len = dist(*from, *to);
                if len < 5.0 {
                    return;
                }
                let world = &self.world;
                let squads = &self.squads;
                let Some(p) = self.platoons.iter_mut().find(|p| p.side == c.side && p.id == *platoon) else { return };
                let eng: Vec<usize> = p
                    .members
                    .iter()
                    .copied()
                    .filter(|&k| world.squad[k].as_ref().is_some_and(|s| squads[s.def].engineer))
                    .collect();
                if !p.dismount || eng.is_empty() {
                    return;
                }
                let n = eng.len() as f64;
                let toward = [
                    eng.iter().map(|&k| world.transform[k].pos[0]).sum::<f64>() / n,
                    eng.iter().map(|&k| world.transform[k].pos[1]).sum::<f64>() / n,
                ];
                p.order = platoon::PlatoonOrder::Build {
                    kind: ki,
                    a: *from,
                    b: *to,
                    toward,
                    done_s: 0.0,
                    need_s: per * len / 100.0,
                };
                p.plan = None;
                p.held = None;
                events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*platoon) });
            }
            Command::Recover { platoon, by } => {
                let world = &self.world;
                let own = |p: &&platoon::Platoon, id: PlatoonId| p.side == c.side && p.id == id;
                let wreckers = |p: &platoon::Platoon| p.members.iter().all(|&k| world.tow[k].is_some());
                let (Some(from), Some(rec)) = (
                    self.platoons.iter().find(|p| own(p, *platoon) && !p.dismount && *platoon != *by),
                    self.platoons.iter().find(|p| own(p, *by) && !p.members.is_empty() && wreckers(p)),
                ) else {
                    return;
                };
                let alive: Vec<usize> = rec.members.iter().copied().filter(|&k| world.can_move(k)).collect();
                if alive.is_empty() {
                    return;
                }
                // The collection point: the scenario's UMCP, else where the recovery vehicles are
                // (the combat trains).
                let home = self.scenario.sides[c.side.0 as usize]
                    .collection_point
                    .unwrap_or_else(|| platoon_ai::centroid(world, &alive));
                let order = platoon::PlatoonOrder::Recover {
                    from: *platoon,
                    targets: from.members.clone(),
                    home,
                    jobs: vec![recovery::RecoveryJob::new(); rec.members.len()],
                    recovered: 0,
                };
                let q = self.platoons.iter_mut().find(|p| p.side == c.side && p.id == *by).expect("found above");
                q.order = order;
                q.plan = None;
                q.held = None;
                events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*by) });
            }
            Command::Dismount { platoon } | Command::Mount { platoon } => {
                let Some(p) = self.platoons.iter().find(|p| p.id == *platoon && p.side == c.side) else { return };
                // Either platoon of the pair can be addressed.
                let (carrier_pid, dismount_pids): (Option<PlatoonId>, Vec<PlatoonId>) = if p.dismount {
                    (p.carrier_platoon, vec![p.id])
                } else {
                    let ds = self
                        .platoons
                        .iter()
                        .filter(|d| d.dismount && d.carrier_platoon == Some(p.id))
                        .map(|d| d.id)
                        .collect();
                    (Some(p.id), ds)
                };
                let carriers: Vec<usize> = carrier_pid
                    .and_then(|id| self.platoons.iter().find(|x| x.id == id))
                    .map(|x| x.members.clone())
                    .unwrap_or_default();
                let squads: Vec<usize> = self
                    .platoons
                    .iter()
                    .filter(|x| dismount_pids.contains(&x.id))
                    .flat_map(|x| x.members.clone())
                    .collect();
                let acted = if matches!(c.cmd, Command::Dismount { .. }) {
                    infantry::order_dismount(&mut self.world, &self.vehicles, &carriers)
                } else {
                    !infantry::order_mount(&mut self.world, &self.vehicles, &squads).is_empty()
                };
                if !acted {
                    return;
                }
                // A dismount keeps the dismount platoon's own plan (it starts once the squads are
                // out); a mount ends it.
                let mount = matches!(c.cmd, Command::Mount { .. });
                let ended: Vec<PlatoonId> = if mount { dismount_pids } else { Vec::new() };
                for pid in carrier_pid.into_iter().chain(ended) {
                    if let Some(x) = self.platoon_mut(c.side, pid) {
                        x.halt();
                        x.plan = None;
                    }
                }
                events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*platoon) });
            }
            Command::OccupyBuilding { to, building } => {
                let Some(b) = self.map.building(*building) else { return };
                if self.world.collapsed.binary_search(building).is_ok() {
                    return;
                }
                let cap = self.data.terrain.squad_capacity(b.class, b.footprint_m2 as f64, b.height_m as f64) as usize;
                let Some(goal) = self.map.building_goal(*building) else { return };
                let mut taken = (0..self.world.len())
                    .filter(|&q| self.world.alive(q))
                    .filter(|&q| self.world.squad[q].as_ref().is_some_and(|s| s.in_building == Some(*building)))
                    .count();
                let mut any = false;
                for k in self.members(c.side, *to) {
                    let ok = self.world.squad[k].as_ref().is_some_and(|s| s.mounted_in.is_none() && !s.ineffective);
                    if !ok || !self.world.can_move(k) || taken >= cap {
                        continue;
                    }
                    if self.world.squad[k].as_ref().is_some_and(|s| s.in_building == Some(*building)) {
                        continue;
                    }
                    let pos = self.world.transform[k].pos;
                    if let Some(route) =
                        infantry::foot_route(&self.map, &self.layers, c.side, &mut self.pathfinder, pos, &[], goal)
                    {
                        self.world.set_route(k, route, None, None, false, 2.0);
                        if let Some(s) = self.world.squad[k].as_mut() {
                            s.boarding = None;
                        }
                        taken += 1;
                        any = true;
                    }
                }
                if let Addressee::Platoon(pid) = to
                    && let Some(p) = self.platoon_mut(c.side, *pid)
                {
                    p.order = platoon::PlatoonOrder::None;
                    p.held = None;
                }
                if any {
                    events.push(Event::OrderReceived { side: c.side, to: *to });
                }
            }
            Command::OccupyPosition { platoon, centre, radius_m, facing, kind } => {
                let o = platoon::PlatoonOrder::Occupy {
                    centre: self.on_map(*centre),
                    radius: *radius_m,
                    facing: *facing,
                    kind: *kind,
                    assigned: false,
                    reported: false,
                };
                if let Some(p) = self.platoon_mut(c.side, *platoon) {
                    p.order = o;
                    p.plan = None;
                    p.held = None;
                    p.withdraw = false;
                    events.push(Event::OrderReceived { side: c.side, to: Addressee::Platoon(*platoon) });
                }
            }
        }
    }

    fn update_pictures(&mut self) {
        let weather = self.weather.view(&self.weather.at(self.clock_s(), &self.data.detection));
        for side in self.sides.iter_mut() {
            let r = side.doctrine.infantry.built_up.support_radius_m.get();
            let views: Vec<_> =
                self.platoons.iter().filter(|p| p.side == side.picture.side).map(|p| p.view(&self.world, r)).collect();
            side.rebuild_own(&self.world, &self.vehicles, &self.squads, &self.round_labels, &views, self.tick);
        }
        for (dst, src) in self.pictures.iter_mut().zip(&self.sides) {
            dst.clone_from(&src.picture);
            dst.weather = weather.clone();
            dst.impacts = fires::impact_views(&self.impacts, dst.side.0 as usize, self.tick, IMPACT_KEEP_S);
            dst.located_batteries.clone_from(&self.located[dst.side.0 as usize]);
            dst.fire_support = self
                .batteries
                .iter()
                .enumerate()
                .filter(|(_, b)| b.side == dst.side)
                .map(|(i, b)| b.view(i as u32, &self.data.fires.batteries[b.def], self.tick))
                .collect();
            let si = dst.side.0 as usize;
            if !self.air.assets.is_empty() {
                dst.air = self.air.views(&self.world, &self.data.aircraft, dst.side, self.tick, &self.data.air);
            }
            if !self.obstacles.kits.is_empty() {
                for u in dst.own.iter_mut() {
                    if let Some(k) = self.world.index_of(u.id)
                        && let Some(st) = self.obstacles.kits.get(&k)
                    {
                        let kd = &self.data.obstacles.kits[st.kit];
                        u.kit = Some((kd.name.clone(), st.wrecked));
                        u.kit_ability = Some(ai::picture::KitAbility {
                            kind: kd.kind,
                            span_m: kd.span_m.as_ref().map_or(0.0, |s| s.get()),
                            ready: !st.wrecked && kd.charges.as_ref().is_none_or(|c| (st.fired as f64) < c.get()),
                            bridge_laid: st.laid.is_some(),
                        });
                    }
                }
            }
            dst.obstacles = self
                .obstacles
                .list
                .iter()
                .enumerate()
                .filter(|(_, o)| o.known[si])
                .map(|(i, o)| {
                    let kd = &self.data.obstacles.kinds[o.kind];
                    ai::picture::ObstacleView {
                        id: i as u32,
                        kind: kd.id.clone(),
                        name: kd.name.clone(),
                        points: o.points.clone(),
                        width_m: o.half * 2.0,
                        own: o.side == dst.side,
                        blocks: !matches!(kd.vehicle, sim_data::VehicleRule::Slow(_)),
                        breachable: kd.kit_breach
                            || kd.hand_breach_s.is_some()
                            || kd.vehicle == sim_data::VehicleRule::Mined,
                        kit_breach: kd.kit_breach,
                        blade_breach: kd.blade_breach,
                        gap: kd.vehicle == sim_data::VehicleRule::Gap,
                        hand_breach: kd.hand_breach_s.is_some() || kd.vehicle == sim_data::VehicleRule::Mined,
                        lanes: o
                            .lanes
                            .iter()
                            .map(|l| ai::picture::LaneView { a: l.a, b: l.b, width_m: l.half * 2.0, open: l.open })
                            .collect(),
                    }
                })
                .collect();
            dst.collection_point = self.scenario.sides[dst.side.0 as usize].collection_point;
            if dst.collapsed_buildings.len() != self.world.collapsed.len() {
                dst.collapsed_buildings = self.world.collapsed.clone();
            }
            dst.supply_points = self
                .supply
                .iter()
                .enumerate()
                .filter(|(_, sp)| sp.side == dst.side)
                .map(|(i, sp)| ai::picture::SupplyPointView {
                    id: i as u32,
                    callsign: sp.callsign.clone(),
                    pos: sp.pos,
                    unlimited: sp.stock.unlimited,
                    fuel_l: sp.stock.fuel_l,
                    rounds: sp
                        .stock
                        .rounds
                        .iter()
                        .enumerate()
                        .filter(|&(_, &n)| n > 0)
                        .map(|(a, &n)| (self.ammo[a].name.clone(), n))
                        .collect(),
                    smoke_salvos: sp.stock.smoke_salvos,
                })
                .collect();
            for p in self.platoons.iter().filter(|p| p.side == dst.side) {
                if let platoon::PlatoonOrder::Resupply { members, .. }
                | platoon::PlatoonOrder::Tailgate { members, .. } = &p.order
                {
                    for (&k, st) in p.members.iter().zip(members) {
                        if let Some(u) = dst.own.iter_mut().find(|u| u.id == self.world.id[k]) {
                            u.service = Some(st.stage);
                        }
                    }
                }
            }
            for p in self.platoons.iter().filter(|p| p.side == dst.side) {
                let platoon::PlatoonOrder::Recover { targets, jobs, .. } = &p.order else { continue };
                use ai::picture::RecoveryStage as S;
                use recovery::RecoveryStep;
                let mut stage = |k: usize, s: S| {
                    if let Some(u) = dst.own.iter_mut().find(|u| u.id == self.world.id[k]) {
                        u.recovery = Some(s);
                    }
                };
                for &t in targets.iter().filter(|&&t| self.world.condition[t] == Condition::MobilityKill) {
                    stage(t, S::Awaiting);
                }
                for (&k, j) in p.members.iter().zip(jobs) {
                    let (own, towed) = match j.step {
                        RecoveryStep::Idle => (S::Returning, None),
                        RecoveryStep::ToVehicle => (S::ToVehicle, None),
                        RecoveryStep::HookingUp => (S::HookingUp, None),
                        RecoveryStep::Towing => (S::Towing, Some(S::UnderTow)),
                        RecoveryStep::Unhooking => (S::Unhooking, Some(S::UnderTow)),
                    };
                    if self.world.alive(k) {
                        stage(k, own);
                    }
                    if let (Some(v), Some(s)) = (j.target, towed) {
                        stage(targets[v], s);
                    }
                }
            }
            for u in dst.own.iter_mut() {
                if let Some(s) =
                    self.world.index_of(u.id).and_then(|k| recovery::repair_stage(&self.repairs, k, self.tick))
                {
                    u.recovery = Some(s);
                }
            }
            for u in dst.own.iter_mut() {
                let Some(c) = self.world.index_of(u.id).and_then(|k| self.world.cargo[k].as_ref()) else { continue };
                u.cargo = Some(ai::picture::CargoView {
                    fuel_l: c.fuel_l,
                    rounds: c
                        .rounds
                        .iter()
                        .enumerate()
                        .filter(|&(_, &n)| n > 0)
                        .map(|(a, &n)| (self.ammo[a].name.clone(), n))
                        .collect(),
                    smoke_salvos: c.smoke_salvos,
                });
            }
            if !self.smoke.is_empty() {
                let near = |p: Vec2| {
                    dst.own.iter().any(|u| u.condition != Condition::Destroyed && dist(u.pos, p) < SMOKE_VIEW_M)
                };
                dst.smoke = self.smoke.views().into_iter().filter(|v| near(v.pos)).collect();
            }
        }
    }

    /// Hash of the full simulation state (golden replay tests, desync detection).
    /// HE bursting on buildings (TODO D4; FM 90-10-1 (1993) ch. 7): each burst adds its charge
    /// (the artillery shell's, scaled by the cube of the radius scale) to the building it lands
    /// on, half to one within 4 m of it; a building whose class charge is reached collapses to
    /// rubble: lower for sight lines, not entered again, and the squads inside lose a share of
    /// their men and are out in the open.
    fn damage_buildings(&mut self, events: &mut Vec<Event>) {
        let hits = std::mem::take(&mut self.building_hits);
        if hits.is_empty() || self.map.buildings.is_empty() {
            return;
        }
        let reference = self.data.air.reference_charge_kg.get();
        let mut collapsed_now = Vec::new();
        for (at, scale) in hits {
            let kg = reference * scale * scale * scale;
            let Some((id, share)) = building_near(&self.map, at, 4.0) else { continue };
            let k = id as usize - 1;
            let Some(b) = self.map.buildings.get(k) else { continue };
            let Some(cd) = self.data.terrain.building(b.class).collapse.as_ref() else { continue };
            if self.building_damage.is_empty() {
                self.building_damage = vec![0.0; self.map.buildings.len()];
                self.standing = vec![1.0; self.map.buildings.len()];
            }
            if self.standing[k] < 1.0 {
                continue;
            }
            self.building_damage[k] += (kg * share) as f32;
            if self.building_damage[k] as f64 >= cd.charge_kg.get() {
                self.standing[k] = cd.rubble_share.get() as f32;
                collapsed_now.push((id, cd.casualty_share.get()));
            }
        }
        for (id, share) in collapsed_now {
            self.collapse(id, share, events);
        }
    }

    /// Bring building `id` down now (TODO D4): what enough HE does; also for tests and scripted
    /// scenarios. The class's rubble height and casualty share apply.
    pub fn collapse_building(&mut self, id: u32, events: &mut Vec<Event>) {
        let Some(b) = self.map.building(id) else { return };
        let Some(cd) = self.data.terrain.building(b.class).collapse.clone() else { return };
        if self.building_damage.is_empty() {
            self.building_damage = vec![0.0; self.map.buildings.len()];
            self.standing = vec![1.0; self.map.buildings.len()];
        }
        let k = id as usize - 1;
        if self.standing[k] < 1.0 {
            return;
        }
        self.building_damage[k] = self.building_damage[k].max(cd.charge_kg.get() as f32);
        self.standing[k] = cd.rubble_share.get() as f32;
        self.collapse(id, cd.casualty_share.get(), events);
    }

    fn collapse(&mut self, id: u32, share: f64, events: &mut Vec<Event>) {
        // Sight lines through the building have changed.
        self.los_cache = sensors::LosCache::default();
        let thr = self.ineffective_fractions();
        if let Err(i) = self.world.collapsed.binary_search(&id) {
            self.world.collapsed.insert(i, id);
        }
        let b = &self.map.buildings[id as usize - 1];
        events.push(Event::BuildingCollapsed { building: id, at: [b.centroid[0] as f64, b.centroid[1] as f64] });
        for k in 0..self.world.len() {
            let inside =
                self.world.squad[k].as_ref().is_some_and(|s| s.in_building == Some(id) && s.mounted_in.is_none());
            if !inside {
                continue;
            }
            let alive = self.world.alive(k);
            let s = self.world.squad[k].as_mut().expect("checked");
            s.in_building = None;
            if !alive {
                continue;
            }
            let lost = (s.strength as f64 * share).round() as u8;
            let side = self.world.side[k].0 as usize;
            infantry::casualties(&mut self.world, k, lost, None, command::CasualtyCause::Collapse, thr[side], events);
        }
    }

    /// A heavy vehicle that has driven into a light building brings it down (TODO D4b; the speed
    /// raster lets it in at a crawl), and may throw a track on the debris.
    fn push_through_buildings(&mut self, events: &mut Vec<Event>) {
        if self.map.buildings.is_empty() {
            return;
        }
        let mut pushed = Vec::new();
        for k in 0..self.world.len() {
            let Some(vi) = self.world.vehicle[k] else { continue };
            if !self.world.can_move(k) || self.world.aircraft(k) {
                continue;
            }
            let p = self.world.transform[k].pos;
            let Some(b) = self.map.building_at(p[0], p[1]) else { continue };
            if self.world.collapsed.binary_search(&b.id).is_ok() {
                continue;
            }
            let Some(push) = self.data.terrain.building(b.class).push.as_ref() else { continue };
            if self.vehicles[vi].mobility.combat_mass_kg.get() < push.min_mass_kg.get() {
                continue;
            }
            pushed.push((k, b.id, push.throw_track_p.get()));
        }
        for (k, id, p) in pushed {
            self.collapse_building(id, events);
            if sensors::uniform(&mut self.rngs.mobility) < p {
                self.world.condition[k] = Condition::MobilityKill;
                events.push(Event::Hit { unit: self.world.id[k], penetrated: false, kill: Some(KillKind::Mobility) });
            }
        }
    }

    /// Share of each building's height still standing (TODO D4); empty while none is damaged.
    pub fn building_standing(&self) -> &[f32] {
        &self.standing
    }

    pub fn state_hash(&self) -> u64 {
        let mut h = StableHasher::new();
        h.u64(self.tick);
        self.world.hash_into(&mut h);
        // Jamming (M8e): only when the scenario has jammers, so other hashes stay.
        if !self.comms.jammers.is_empty() {
            for j in &self.comms.jammers {
                h.u8(j.on as u8 | (j.alive as u8) << 1);
            }
            for p in &self.platoons {
                h.f64(p.jam_p);
            }
        }
        for s in &self.sides {
            h.u64(s.picture.contacts.len() as u64);
            for c in &s.picture.contacts {
                h.u32(c.id.0);
                h.f64(c.pos[0]);
                h.f64(c.pos[1]);
            }
        }
        for s in &self.sides {
            h.u64(s.triggers.iter().filter(|t| t.fired).count() as u64);
        }
        // Building damage (TODO D4): only once a building has been hit, so other hashes stay.
        if !self.building_damage.is_empty() {
            for (d, s) in self.building_damage.iter().zip(&self.standing) {
                h.f64(*d as f64);
                h.f64(*s as f64);
            }
        }
        // Weather changes (TODO J11): only with a schedule, so other hashes stay.
        if self.weather.has_changes() {
            h.u64(self.weather.applied() as u64);
        }
        // Radar locations (TODO F13): only with radars, so other hashes stay.
        if !self.radars.is_empty() {
            for &(side, at, ready) in &self.locating {
                h.u8(side.0);
                h.f64(at[0]);
                h.f64(at[1]);
                h.u64(ready);
            }
            for l in &self.located {
                h.u64(l.len() as u64);
            }
        }
        self.smoke.hash_into(&mut h);
        for p in &self.platoons {
            if let Some(st) = &p.plan {
                st.hash_into(p.id, &mut h);
            }
            if !p.queue.is_empty() {
                h.u32(p.id.0);
                h.u64(p.queue.len() as u64);
            }
            if p.contact_reaction != ai::picture::ContactReaction::Drill {
                h.u32(p.id.0);
                h.u8(p.contact_reaction as u8);
            }
            if p.ambush_reaction != Default::default() || p.built_up != Default::default() || p.ambush.is_some() {
                h.u32(p.id.0);
                h.u8(p.ambush_reaction as u8);
                h.u8(p.built_up as u8);
                h.u64(p.ambush.map_or(0, |a| a.0));
                h.u64(p.ambush_handled);
            }
            if p.shift_fire != Default::default() {
                h.u32(p.id.0);
                h.u8(p.shift_fire as u8);
            }
            // Obstacle drill state (M8d; default and empty in scenarios without obstacles).
            if p.obstacle_reaction != Default::default() || p.obstacle_tick.is_some() || p.wait_lane.is_some() {
                h.u32(p.id.0);
                h.u8(p.obstacle_reaction as u8);
                h.u64(p.obstacle_tick.unwrap_or(u64::MAX));
                h.u64(p.wait_lane.map_or(u64::MAX, |o| o as u64));
            }
            if p.air_reaction != Default::default() || p.air_attack_tick.is_some() {
                h.u32(p.id.0);
                h.u8(p.air_reaction as u8);
                h.u64(p.air_attack_tick.unwrap_or(u64::MAX));
            }
            if p.displace_smoke != Default::default() {
                h.u32(p.id.0);
                h.u8(p.displace_smoke as u8 + 1);
            }
            if let platoon::PlatoonOrder::Build { kind, done_s, .. } = &p.order {
                h.u32(p.id.0);
                h.u64(*kind as u64);
                h.f64(*done_s);
            }
            if let platoon::PlatoonOrder::Retrieve { vehicle, started, .. } = &p.order {
                h.u32(p.id.0);
                h.u64(*vehicle as u64);
                h.u64(started.unwrap_or(u64::MAX));
            }
            if let platoon::PlatoonOrder::Breach { obstacle, breacher, engineers, lane, .. } = &p.order {
                h.u32(p.id.0);
                h.u64(*obstacle as u64);
                h.u64(breacher.map_or(u64::MAX, |k| k as u64));
                h.u32(engineers.len() as u32);
                h.u64(lane.map_or(u64::MAX, |l| l as u64));
            }
        }
        for b in &self.batteries {
            b.hash_into(&mut h);
        }
        // Air assets (nothing without them: old hashes hold).
        if !self.air.is_empty() {
            self.air.hash_into(&mut h);
            h.u64(self.rngs.air.get_word_pos() as u64);
        }
        // Obstacles, lanes, kits (nothing when a scenario has none: old hashes hold).
        if !self.obstacles.is_empty() {
            self.obstacles.hash_into(&mut h);
        }
        // Supply points and resupply progress (nothing when a scenario has none: old hashes hold).
        for sp in &self.supply {
            sp.hash_into(&mut h);
        }
        for p in &self.platoons {
            if let platoon::PlatoonOrder::Resupply { point, members, .. } = &p.order {
                h.u32(p.id.0);
                h.u64(*point as u64);
                for m in members {
                    m.hash_into(&mut h);
                }
            }
            if let platoon::PlatoonOrder::Tailgate { trucks, members, .. } = &p.order {
                h.u32(p.id.0);
                h.u32(trucks.0);
                for m in members {
                    m.hash_into(&mut h);
                }
            }
            if let platoon::PlatoonOrder::Deliver { to, phase, jobs, .. } = &p.order {
                h.u32(p.id.0);
                h.u32(to.0);
                h.u8(match phase {
                    platoon::DeliverPhase::Gather => 0,
                    platoon::DeliverPhase::Serve => 1,
                    platoon::DeliverPhase::Return { withdraw } => 2 + *withdraw as u8,
                });
                for j in jobs {
                    h.u64(j.serving.map_or(u64::MAX, |v| v as u64));
                    h.u8(j.at_vehicle as u8);
                    j.st.hash_into(&mut h);
                    for &v in &j.finished {
                        h.u64(v as u64);
                    }
                }
            }
        }
        // Recovery work and repairs (nothing without recovery vehicles: old hashes hold).
        for p in &self.platoons {
            if let platoon::PlatoonOrder::Recover { from, jobs, recovered, .. } = &p.order {
                h.u32(p.id.0);
                h.u32(from.0);
                h.u8(*recovered);
                for j in jobs {
                    j.hash_into(&mut h);
                }
            }
        }
        for r in &self.repairs {
            h.u64(r.k as u64);
            h.u64(r.done_tick);
        }
        for r in [
            &self.rngs.mobility,
            &self.rngs.sensors,
            &self.rngs.gunnery,
            &self.rngs.ai,
            &self.rngs.comms,
            &self.rngs.fires,
        ] {
            h.u64(r.get_word_pos() as u64);
        }
        h.finish()
    }
}

/// Behaviour version of the simulation. A replay records it and is only played back by a build
/// with the same version: bump it whenever a change makes an old command log play out
/// differently (plan M8B-INFANTRY §8, DESIGN.md §14 #29). Replays from before versioning read as 0.
pub const SIM_VERSION: u32 = 17;

/// A recorded game: scenario id plus the external command log. Re-simulating it reproduces the
/// game exactly (determinism), which is what the after-action review and replays rely on.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Replay {
    pub scenario: String,
    pub commands: Vec<TimedCommand>,
    pub final_tick: u64,
    pub final_hash: u64,
    /// Sides played by a human (commander AI switched off).
    #[serde(default)]
    pub player_sides: Vec<SideId>,
    /// `SIM_VERSION` of the build that recorded it.
    #[serde(default)]
    pub sim_version: u32,
    /// The whole scenario, when it exists in no file: a generated quick battle or one with
    /// configured vehicles (plan QB-QUICK-BATTLE-WORKSHOP §5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario_def: Option<ScenarioDef>,
}

impl Replay {
    pub fn record(sim: &Sim) -> Self {
        let start = sim.ai_start.as_ref().unwrap_or(&sim.ai_enabled);
        let player_sides = (0..sim.commanders.len())
            .filter(|&si| sim.commanders[si].is_some() && !start[si])
            .map(|si| SideId(si as u8))
            .collect();
        Self {
            scenario: sim.scenario.id.clone(),
            commands: sim.player_log(),
            final_tick: sim.tick,
            final_hash: sim.state_hash(),
            player_sides,
            sim_version: SIM_VERSION,
            scenario_def: (sim.scenario.generated.is_some() || !sim.scenario.configs.is_empty())
                .then(|| sim.scenario.clone()),
        }
    }

    pub fn to_ron(&self) -> String {
        ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default()).unwrap_or_default()
    }

    /// Parse a replay. One recorded by a build with another `SIM_VERSION` is rejected: it would
    /// not reproduce the game.
    pub fn from_ron(s: &str) -> Result<Self, String> {
        let mut r: Self = ron::from_str(s).map_err(|e| e.to_string())?;
        if let Some(def) = &mut r.scenario_def {
            sim_data::legacy::upgrade_scenario(def);
        }
        if r.sim_version != SIM_VERSION {
            return Err(format!("replay from sim version {}; this build is {SIM_VERSION}", r.sim_version));
        }
        Ok(r)
    }

    /// Re-simulate on a fresh `Sim` to the recorded tick, calling `each` after every step.
    pub fn play(&self, sim: &mut Sim, mut each: impl FnMut(&Sim, &[Event])) {
        for &s in &self.player_sides {
            sim.set_ai_enabled(s, false);
        }
        let mut cmds = self.commands.clone();
        cmds.sort_by_key(|c| c.tick);
        let mut next = 0;
        while sim.tick() < self.final_tick {
            while next < cmds.len() && cmds[next].tick <= sim.tick() {
                sim.inject(cmds[next].clone());
                next += 1;
            }
            let ev = sim.step();
            each(sim, &ev);
        }
    }
}

/// Per building id (1-based, index 0 unused): how many other buildings have their centroid within
/// `radius` of its own (B26, built-up clutter).
fn building_clutter(map: &BakedMap, radius: f64) -> Vec<u16> {
    let b = &map.buildings;
    let max_id = b.iter().map(|x| x.id as usize).max().unwrap_or(0);
    let mut out = vec![0u16; max_id + 1];
    let r2 = (radius * radius) as f32;
    for x in b {
        let n = b
            .iter()
            .filter(|y| {
                let (dx, dy) = (x.centroid[0] - y.centroid[0], x.centroid[1] - y.centroid[1]);
                y.id != x.id && dx * dx + dy * dy <= r2
            })
            .count();
        out[x.id as usize] = n.min(u16::MAX as usize) as u16;
    }
    out
}

/// The building at `at` (share 1), else the nearest one with a cell within `r` m of it
/// (share 0.5): (id, share of the burst's charge it takes) (TODO D4).
fn building_near(map: &terrain::BakedMap, at: Vec2, r: f64) -> Option<(u32, f64)> {
    let (ci, cj) = map.elevation.cell_of(at[0], at[1]);
    let here = map.building_id.get(ci, cj);
    if here != 0 {
        return Some((here, 1.0));
    }
    let cell = map.manifest.cell_size_m;
    let n = (r / cell).ceil() as i64;
    let mut best: Option<(f64, u32)> = None;
    for di in -n..=n {
        for dj in -n..=n {
            let (i, j) = (ci as i64 + di, cj as i64 + dj);
            if i < 0 || j < 0 || i >= map.building_id.w as i64 || j >= map.building_id.h as i64 {
                continue;
            }
            let id = map.building_id.get(i as usize, j as usize);
            let d = ((di * di + dj * dj) as f64).sqrt() * cell;
            if id != 0 && d <= r && best.is_none_or(|(bd, bid)| d < bd || (d == bd && id < bid)) {
                best = Some((d, id));
            }
        }
    }
    best.map(|(_, id)| (id, 0.5))
}

/// (side index, vehicle id, platoon) → crew variant id (TODO Q7; per platoon, TODO V1).
type CrewIds = std::collections::BTreeMap<(usize, String, Option<String>), String>;

/// Crew quality (TODO Q7): for each side whose `crew` level (or a platoon's `platoon_crew`
/// level, TODO V1) is not the data as written, a variant of each of its vehicles with the
/// level's multipliers (laying time, aiming errors, sight cycles), added to the data set.
/// Returns the data and (side, vehicle id, platoon) → variant id. The variant id keeps the base
/// before `~`, so it plans on the base's raster.
/// A unit's platoon crew level override (TODO V1), if its side has one for its platoon.
fn platoon_crew<'a>(side: &'a sim_data::SideDef, u: &sim_data::UnitDef) -> Option<&'a (String, String)> {
    side.platoon_crew.iter().find(|(p, _)| u.platoon.as_deref() == Some(p.as_str()))
}

fn crew_variants(scenario: &ScenarioDef, data: Arc<DataSet>) -> Result<(Arc<DataSet>, CrewIds), String> {
    let mut ids = CrewIds::new();
    let mut extra: Vec<sim_data::VehicleDef> = Vec::new();
    for (si, side) in scenario.sides.iter().enumerate() {
        for u in side.units.iter().filter(|u| u.squad.is_none()) {
            let pc = platoon_crew(side, u);
            let Some(level) = pc.map(|(_, l)| l.as_str()).or(side.crew.as_deref()) else { continue };
            let l = data.crew.level(level).ok_or_else(|| format!("{}: unknown crew level '{level}'", side.name))?;
            if l.neutral() {
                continue;
            }
            let key = (si, u.vehicle.clone(), pc.map(|(p, _)| p.clone()));
            if ids.contains_key(&key) {
                continue;
            }
            let Some(base) = data.vehicle(&u.vehicle) else { continue };
            let sep = if base.id.contains(sim_data::CONFIG_SEP) { '+' } else { sim_data::CONFIG_SEP };
            let id = format!("{}{sep}crew-{}", base.id, l.id);
            if !extra.iter().any(|v| v.id == id) {
                let mut v = base.clone();
                v.id = id.clone();
                let fc = &mut v.fire_control;
                fc.lay_time_s.value *= l.lay_time.get();
                fc.aim_error_mrad.value *= l.aim_error.get();
                fc.moving_error_mrad.value *= l.aim_error.get();
                for s in v.sensors.iter_mut() {
                    s.cycles_per_mrad.value *= l.sight_cycles.get();
                }
                extra.push(v);
            }
            ids.insert(key, id);
        }
    }
    if extra.is_empty() {
        return Ok((data, ids));
    }
    let mut ds = (*data).clone();
    ds.vehicles.extend(extra);
    ds.vehicles.sort_by(|a, b| a.id.cmp(&b.id));
    Ok((Arc::new(ds), ids))
}
