//! Dismounted infantry (docs/plans/M8B-INFANTRY.md; DESIGN.md §14 #29): squads riding in and
//! leaving their carriers, losses, and what happens to the men when the carrier is hit.

use ai::picture::Condition;
use rand_chacha::ChaCha8Rng;
use sim_data::InfantryModel;

use crate::Event;
use crate::command::{CasualtyCause, KillKind};
use crate::sensors::uniform;
use crate::world::{Posture, World};

/// Mounted squads ride with their carrier: same position and heading (plan §2).
pub fn follow_carriers(world: &mut World) {
    for k in 0..world.len() {
        let Some(c) = world.squad[k].as_ref().and_then(|s| s.mounted_in) else { continue };
        world.transform[k] = world.transform[c];
    }
}

/// Take `lost` men off squad `k`. Below the doctrine's threshold the squad is combat-ineffective;
/// with no men left it is destroyed.
pub fn casualties(
    world: &mut World,
    k: usize,
    lost: u8,
    by: Option<usize>,
    cause: CasualtyCause,
    ineffective_fraction: f64,
    events: &mut Vec<Event>,
) {
    let Some(s) = world.squad[k].as_mut() else { return };
    let lost = lost.min(s.strength);
    if lost == 0 {
        return;
    }
    s.strength -= lost;
    if (s.strength as f64) < ineffective_fraction * s.men as f64 {
        s.ineffective = true;
    }
    let left = s.strength;
    if left == 0 {
        world.condition[k] = Condition::Destroyed;
        s.target = None;
        s.speed = 0.0;
        if let Some(c) = s.mounted_in.take()
            && let Some(cs) = world.carrier[c].as_mut()
        {
            cs.embarked.retain(|&q| q != k);
        }
    }
    events.push(Event::Casualties { unit: world.id[k], by: by.map(|b| world.id[b]), lost, left, cause });
}

/// Squads in a carrier share its fate (plan §2): a penetration costs a fraction of the men, a
/// catastrophic kill the data's (larger) fraction. If the carrier is destroyed, the survivors
/// bail out beside it.
#[allow(clippy::too_many_arguments)]
pub fn carrier_hit(
    world: &mut World,
    carrier: usize,
    penetrated: bool,
    kill: Option<KillKind>,
    model: &InfantryModel,
    ineffective: &[f64],
    by: Option<usize>,
    rng: &mut ChaCha8Rng,
    events: &mut Vec<Event>,
) {
    let Some(cs) = world.carrier[carrier].as_ref() else { return };
    if cs.embarked.is_empty() || !penetrated {
        return;
    }
    let destroyed = world.condition[carrier] == Condition::Destroyed;
    let p = if destroyed || kill == Some(KillKind::Catastrophic) {
        model.mounted_loss.catastrophic.get()
    } else {
        model.mounted_loss.penetration.get()
    };
    for k in cs.embarked.clone() {
        let Some(s) = world.squad[k].as_ref() else { continue };
        let lost = (0..s.strength).filter(|_| uniform(rng) < p).count() as u8;
        let thr = ineffective[world.side[k].0 as usize];
        casualties(world, k, lost, by, CasualtyCause::Carrier, thr, events);
        if destroyed {
            bail_out(world, carrier, k);
        }
    }
    if destroyed && let Some(cs) = world.carrier[carrier].as_mut() {
        cs.embarked.clear();
        cs.dismounting = None;
    }
}

/// Put a squad on the ground behind its carrier (the ramp or doors are at the rear).
pub fn bail_out(world: &mut World, carrier: usize, k: usize) {
    let t = world.transform[carrier];
    let Some(s) = world.squad[k].as_mut() else { return };
    s.mounted_in = None;
    s.posture = Posture::Halted;
    s.halted_s = 0.0;
    s.boarding = None;
    let (sh, ch) = (libm::sin(t.heading), libm::cos(t.heading));
    world.transform[k].pos = [t.pos[0] - sh * 6.0, t.pos[1] - ch * 6.0];
}

// --- movement, posture, mount and dismount -------------------------------------------------

/// Arrival tolerance of a squad on its route (m).
const FOOT_ARRIVE_M: f64 = 2.0;
/// Speed assumed inside a no-go cell (leaving a wall cell after bailing out) (m/s).
const FOOT_ESCAPE_MPS: f64 = 0.3;
/// A squad boards when this close to its carrier's ramp (m).
const BOARD_M: f64 = 8.0;
/// A carrier counts as stopped for the ramp drill below this speed (m/s).
const STOPPED_MPS: f64 = 0.5;
/// Ramp and doors are this far behind the carrier's centre (m).
const RAMP_M: f64 = 6.0;
/// React to contact (ATP 3-21.8 (2016) battle drill 2): a squad moving in the open goes to ground
/// and seeks cover when suppression passes this.
const REACT_SUPPRESSION: f64 = 0.3;
/// After this long quiet in cover, a squad that reacted to contact continues its move (s).
const REACT_QUIET_S: f64 = 30.0;
/// A building covers a direction if it sees a point this far out along it (m).
const COVER_AXIS_M: f64 = 500.0;

pub struct Ctx<'a> {
    pub world: &'a mut World,
    pub squads: &'a [sim_data::SquadDef],
    pub vehicles: &'a [sim_data::VehicleDef],
    pub map: &'a terrain::BakedMap,
    pub td: &'a sim_data::TerrainData,
    pub model: &'a InfantryModel,
    pub doctrines: &'a [sim_data::DoctrinePack],
    pub pathfinder: &'a mut terrain::path::Pathfinder,
    pub tick: u64,
    pub events: &'a mut Vec<Event>,
    /// Planning rasters with the obstacles each side knows (M8d).
    pub layers: &'a crate::obstacles::Layers,
    pub obstacle_model: &'a sim_data::ObstacleModel,
}

fn foot_layer(map: &terrain::BakedMap) -> Option<&terrain::bake::MobilityLayer> {
    map.mobility(terrain::mobility::FOOT_CLASS)
}

/// Foot route on the foot raster (buildings entered only through entrances, TODO H9), with the
/// obstacles `side` knows (M8d).
pub fn foot_route(
    map: &terrain::BakedMap,
    layers: &crate::obstacles::Layers,
    side: crate::SideId,
    pf: &mut terrain::path::Pathfinder,
    from: crate::Vec2,
    via: &[crate::Vec2],
    to: crate::Vec2,
) -> Option<Vec<crate::Vec2>> {
    let speed = layers.foot(map, side.0)?;
    pf.find_via(speed, map.manifest.cell_size_m, from, via, to).map(|r| r.0)
}

fn ramp_of(world: &World, c: usize) -> crate::Vec2 {
    let t = &world.transform[c];
    [t.pos[0] - libm::sin(t.heading) * RAMP_M, t.pos[1] - libm::cos(t.heading) * RAMP_M]
}

/// Walk squads along their routes (every tick): the planning speed of the foot raster, none
/// while pinned (plan §6: follow a foot route).
pub fn move_squads(
    world: &mut World,
    map: &terrain::BakedMap,
    td: &sim_data::TerrainData,
    model: &InfantryModel,
    events: &mut Vec<Event>,
    mut obs: Option<(&mut crate::obstacles::ObstacleField, &sim_data::ObstacleModel)>,
) {
    use crate::obstacles::Passage;
    let Some(layer) = foot_layer(map) else { return };
    let cell = map.manifest.cell_size_m;
    let pinned = model.pinned_above.get();
    for k in 0..world.len() {
        let Some(s) = world.squad[k].as_ref() else { continue };
        if s.mounted_in.is_some() || !world.alive(k) {
            continue;
        }
        let suppressed = world.suppression[k] > pinned;
        let Some(ai) = world.ai[k].as_mut() else { continue };
        let crate::world::Order::Move { route, segment, speed_limit, face, platoon_slot, arrive } = &mut ai.order
        else {
            if let Some(s) = world.squad[k].as_mut() {
                s.speed = 0.0;
            }
            continue;
        };
        let t = &mut world.transform[k];
        let (i, j) = (libm::floor(t.pos[0] / cell) as i64, libm::floor(t.pos[1] / cell) as i64);
        let q = if layer.speed.in_bounds(i, j) { layer.speed.get(i as usize, j as usize) } else { 0 };
        let mut v = if q == 0 { FOOT_ESCAPE_MPS } else { q as f64 * terrain::mobility::SPEED_QUANTUM };
        if let Some(l) = speed_limit {
            v = v.min(*l);
        }
        if suppressed {
            v = 0.0;
        }
        // Obstacles (M8d): wire stops men until a lane is cut; ditches and abatis slow them.
        if let Some((field, om)) = obs.as_mut()
            && v > 0.0
            && let Some(next) = route.get(*segment + 1)
        {
            let here = field.at(t.pos);
            if let Some(o) = here
                && let Passage::Slow(f) = field.foot_passage(om, o, t.pos)
            {
                v *= f;
            }
            let d = crate::dist(t.pos, *next).max(1e-6);
            let reach = v * crate::DT + 1.0;
            let probe = [t.pos[0] + (next[0] - t.pos[0]) / d * reach, t.pos[1] + (next[1] - t.pos[1]) / d * reach];
            let blocked =
                field.at(probe).filter(|&o| here != Some(o) && field.foot_passage(om, o, probe) == Passage::Blocked);
            match blocked {
                Some(o) => {
                    v = 0.0;
                    if field.met.get(&k) != Some(&o) {
                        field.met.insert(k, o);
                        field.learn(o, world.side[k]);
                        events.push(Event::ObstacleMet { unit: world.id[k], obstacle: o as u32 });
                    }
                }
                None => {
                    field.met.remove(&k);
                }
            }
        }
        let mut left = v * crate::DT;
        let tol = arrive.max(FOOT_ARRIVE_M);
        let mut arrived = route.len() < 2 || *segment + 1 >= route.len();
        while left > 0.0 && !arrived {
            let next = route[*segment + 1];
            let d = crate::dist(t.pos, next);
            if d <= left {
                t.pos = next;
                left -= d;
                *segment += 1;
                arrived = *segment + 1 >= route.len();
            } else {
                t.heading = ai::drive::bearing(t.pos, next);
                t.pos = [t.pos[0] + (next[0] - t.pos[0]) / d * left, t.pos[1] + (next[1] - t.pos[1]) / d * left];
                left = 0.0;
            }
        }
        if !arrived && *segment + 2 >= route.len() && route.last().is_some_and(|e| crate::dist(t.pos, *e) <= tol) {
            arrived = true;
        }
        let moved = v > 0.0 && !arrived;
        let (face, slot) = (*face, *platoon_slot);
        if arrived {
            if let Some(h) = face {
                t.heading = h;
            }
            ai.order = crate::world::Order::Idle;
            ai.set = true;
            if !slot {
                events.push(Event::Arrived { unit: world.id[k] });
            }
        }
        if let Some(s) = world.squad[k].as_mut() {
            s.speed = if moved { v } else { 0.0 };
        }
        if arrived {
            occupy_here(world, map, td, k);
        }
    }
}

/// A squad that ends a move inside a building occupies it, if there is room (TODO B7; capacity
/// from the building class and floor area, `TerrainData::squad_capacity`).
pub fn occupy_here(world: &mut World, map: &terrain::BakedMap, td: &sim_data::TerrainData, k: usize) -> bool {
    let pos = world.transform[k].pos;
    let Some(b) = map.building_at(pos[0], pos[1]) else { return false };
    // Rubble is not occupied (TODO D4).
    if world.collapsed.binary_search(&b.id).is_ok() {
        return false;
    }
    let cap = td.squad_capacity(b.class, b.footprint_m2 as f64, b.height_m as f64) as usize;
    let inside = (0..world.len())
        .filter(|&q| q != k && world.alive(q))
        .filter(|&q| world.squad[q].as_ref().is_some_and(|s| s.in_building == Some(b.id)))
        .count();
    if inside >= cap {
        return false;
    }
    if let Some(s) = world.squad[k].as_mut() {
        s.in_building = Some(b.id);
        s.posture = Posture::DugIn;
        s.shots_here = 0;
        s.shelled_here = false;
    }
    true
}

/// Squads already in building `id`.
fn occupants(world: &World, id: u32) -> usize {
    (0..world.len())
        .filter(|&q| world.alive(q) && world.squad[q].as_ref().is_some_and(|s| s.in_building == Some(id)))
        .count()
}

/// Buildings for `n` squads within `radius` m of `centre` that cover the direction `facing`
/// (plan M8F1-INFANTRY-AI §5; FM 3-06.11 (2002): positions in buildings that cover the avenue
/// of approach, masonry and upper floors preferred). One squad to a building while there are
/// enough, then filled up to capacity. A building sees the approach if its facade towards a
/// point 500 m out along `facing` has a line of sight to it.
#[allow(clippy::too_many_arguments)]
pub fn choose_buildings(
    world: &World,
    map: &terrain::BakedMap,
    td: &sim_data::TerrainData,
    centre: crate::Vec2,
    radius: f64,
    facing: f64,
    n: usize,
    exclude: Option<u32>,
) -> Vec<u32> {
    let g = terrain::ground::Ground::new(map, td);
    let axis = [centre[0] + libm::sin(facing) * COVER_AXIS_M, centre[1] + libm::cos(facing) * COVER_AXIS_M];
    let mut scored: Vec<(f64, u32, usize)> = map
        .buildings
        .iter()
        .filter(|b| !b.entrances.is_empty() && Some(b.id) != exclude && world.collapsed.binary_search(&b.id).is_err())
        .filter_map(|b| {
            let c = [b.centroid[0] as f64, b.centroid[1] as f64];
            let d = crate::dist(c, centre);
            if d > radius {
                return None;
            }
            let cap = td.squad_capacity(b.class, b.footprint_m2 as f64, b.height_m as f64) as usize;
            let room = cap.saturating_sub(occupants(world, b.id));
            if room == 0 {
                return None;
            }
            let floors = td.floors(b.class, b.height_m as f64);
            let floor = (floors.min(2) - 1) as f64 * td.building(b.class).floor_height_m.get();
            let face = facade_point(map, b.id, c, axis);
            let sees = terrain::los::sight(&g, face, floor + 1.5, axis, &[1.0]).any();
            let ahead =
                ((c[0] - centre[0]) * libm::sin(facing) + (c[1] - centre[1]) * libm::cos(facing)) / radius.max(1.0);
            let walls = 1.0 - td.protection(b.class, sim_data::BuildingThreat::Fragments);
            let score = 2.0 * sees as u8 as f64 + 0.5 * ahead + walls + 0.3 * (floors > 1) as u8 as f64;
            Some((score, b.id, room))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut out: Vec<u32> = scored.iter().take(n).map(|s| s.1).collect();
    'fill: while out.len() < n {
        let before = out.len();
        for &(_, id, room) in &scored {
            if out.iter().filter(|&&x| x == id).count() < room {
                out.push(id);
                if out.len() == n {
                    break 'fill;
                }
            }
        }
        if out.len() == before {
            break;
        }
    }
    out
}

/// Anti-tank teams shoot and move (plan M8F1-INFANTRY-AI §5, decision #4; Grau (FMSO, 1997):
/// Grozny hunter-killer teams fired and changed position before the return fire): after the
/// doctrine's number of rockets or missiles from one building, or once HE reaches it there, a
/// squad with launchers left moves to the next building that covers the threat, not nearer to it.
fn displace(ctx: &mut Ctx, k: usize) {
    let Some(s) = ctx.world.squad[k].as_ref() else { return };
    let Some(here) = s.in_building else { return };
    let amb = &ctx.doctrines[ctx.world.side[k].0 as usize].infantry.ambush;
    let due = s.shots_here as f64 >= amb.displace_after_shots.get() || s.shelled_here;
    let armed = s.anti_armour.iter().any(|w| w.stock.iter().any(|&n| n > 0));
    if !due || !armed || s.ineffective || s.boarding.is_some() || ctx.world.suppression[k] > REACT_SUPPRESSION * 2.0 {
        return;
    }
    let pos = ctx.world.transform[k].pos;
    // Towards the nearest vehicle it tracks (its own sight of the enemy).
    let threat = ctx.world.sensors[k].as_ref().and_then(|sn| {
        sn.tracks
            .iter()
            .filter(|t| {
                ctx.world.alive(t.target) && ctx.world.vehicle[t.target].is_some() && !ctx.world.aircraft(t.target)
            })
            .min_by(|a, b| a.range_m.total_cmp(&b.range_m).then(a.target.cmp(&b.target)))
            .map(|t| ctx.world.transform[t.target].pos)
    });
    let Some(threat) = threat else { return };
    let facing = ai::drive::bearing(pos, threat);
    let r = amb.displace_radius_m.get();
    let to_threat = crate::dist(pos, threat);
    let next = choose_buildings(ctx.world, ctx.map, ctx.td, pos, r, facing, 4, Some(here))
        .into_iter()
        .filter_map(|id| ctx.map.building(id))
        .find(|b| crate::dist([b.centroid[0] as f64, b.centroid[1] as f64], threat) >= to_threat - 10.0)
        .map(|b| b.id);
    let Some(goal) = next.and_then(|id| ctx.map.building_goal(id)) else { return };
    let Some(route) = foot_route(ctx.map, ctx.layers, ctx.world.side[k], ctx.pathfinder, pos, &[], goal) else {
        return;
    };
    ctx.world.set_route(k, route, None, None, true, FOOT_ARRIVE_M);
    if let Some(s) = ctx.world.squad[k].as_mut() {
        s.in_building = None;
        s.shots_here = 0;
        s.shelled_here = false;
        s.posture = Posture::Moving;
        s.halted_s = 0.0;
    }
}

/// Squad AI and carrier drills (5 Hz, after the vehicle AI so a carrier in a ramp drill is held).
pub fn step(ctx: &mut Ctx) {
    let dt = crate::VEHICLE_AI_EVERY as f64 * crate::DT;
    carriers(ctx, dt);
    for k in 0..ctx.world.len() {
        let Some(s) = ctx.world.squad[k].as_ref() else { continue };
        if s.mounted_in.is_some() || !ctx.world.alive(k) {
            continue;
        }
        boarding(ctx, k, dt);
        displace(ctx, k);
        posture(ctx, k, dt);
        react_to_contact(ctx, k);
    }
}

/// Posture (plan §0): moving, halted (kneeling/prone), dug in after the dig-in time or when
/// occupying a building.
fn posture(ctx: &mut Ctx, k: usize, dt: f64) {
    let w = &mut *ctx.world;
    let Some(s) = w.squad[k].as_mut() else { return };
    let dig = ctx.squads[s.def].dig_in_s.get();
    if s.speed > 0.1 {
        s.posture = Posture::Moving;
        s.halted_s = 0.0;
        s.in_building = None;
    } else {
        s.halted_s += dt;
        s.posture = if s.in_building.is_some() || s.halted_s >= dig { Posture::DugIn } else { Posture::Halted };
    }
}

/// ATP 3-21.8 (2016) battle drill 2, "React to contact": a squad moving under fire goes to ground,
/// returns fire and moves to the nearest cover within the doctrine's search distance; once quiet
/// in cover it continues the interrupted move.
fn react_to_contact(ctx: &mut Ctx, k: usize) {
    let sup = ctx.world.suppression[k];
    let Some(s) = ctx.world.squad[k].as_ref() else { return };
    let (in_building, halted_s, ineffective) = (s.in_building.is_some(), s.halted_s, s.ineffective);
    let Some(ai) = ctx.world.ai[k].as_ref() else { return };
    let moving = matches!(ai.order, crate::world::Order::Move { .. });
    let held = ai.held.is_some();
    if in_building {
        return;
    }
    if moving && sup >= REACT_SUPPRESSION && !held {
        let pos = ctx.world.transform[k].pos;
        let reach = ctx.doctrines[ctx.world.side[k].0 as usize].infantry.cover_search_m.get();
        let cover = cover_near(ctx.map, ctx.td, pos, reach)
            .and_then(|c| foot_route(ctx.map, ctx.layers, ctx.world.side[k], ctx.pathfinder, pos, &[], c));
        let ai = ctx.world.ai[k].as_mut().expect("checked");
        ai.held = Some(std::mem::replace(&mut ai.order, crate::world::Order::Idle));
        if let Some(route) = cover {
            ai.order = crate::world::Order::Move {
                route,
                segment: 0,
                speed_limit: None,
                face: None,
                platoon_slot: true,
                arrive: FOOT_ARRIVE_M,
            };
        }
        return;
    }
    // Quiet again in cover: continue the interrupted move.
    if !moving && held && !ineffective && sup < 0.05 && halted_s >= REACT_QUIET_S {
        ctx.world.resume(k);
    }
}

/// Nearest point with cover from view and fire within `reach`: forest, scrub, village gardens or a
/// building's open cell, on passable foot ground.
pub fn cover_near(
    map: &terrain::BakedMap,
    td: &sim_data::TerrainData,
    pos: crate::Vec2,
    reach: f64,
) -> Option<crate::Vec2> {
    let foot = foot_layer(map)?;
    let cell = map.manifest.cell_size_m;
    let (ci, cj) = map.elevation.cell_of(pos[0], pos[1]);
    let r = (reach / cell).ceil() as i64;
    let mut best: Option<(i64, crate::Vec2)> = None;
    for dj in -r..=r {
        for di in -r..=r {
            let d2 = di * di + dj * dj;
            if (d2 as f64) * cell * cell > reach * reach || best.is_some_and(|b| d2 >= b.0) {
                continue;
            }
            let (i, j) = (ci as i64 + di, cj as i64 + dj);
            if !foot.speed.in_bounds(i, j) {
                continue;
            }
            let (i, j) = (i as usize, j as usize);
            if foot.speed.get(i, j) == 0 {
                continue;
            }
            let lc = td.landcover(map.landcover.get(i, j));
            let covered = map.building_id.get(i, j) != 0 || lc.canopy_height_m.get() >= 1.0;
            if covered {
                best = Some((d2, [(i as f64 + 0.5) * cell, (j as f64 + 0.5) * cell]));
            }
        }
    }
    best.map(|b| b.1)
}

/// Ramp drills: a carrier dismounting is held stopped; when the drill time has passed with it
/// stopped, its squads leave by the ramp and walk to security positions around it (plan §6,
/// ATP 3-21.71 (2010) ch. 3: dismount and establish local security).
fn carriers(ctx: &mut Ctx, dt: f64) {
    let mut finished: Vec<usize> = Vec::new();
    for c in 0..ctx.world.len() {
        let Some(left) = ctx.world.carrier[c].as_ref().and_then(|cs| cs.dismounting) else { continue };
        if !ctx.world.alive(c) {
            continue;
        }
        let speed = ctx.world.mobility[c].as_ref().map_or(0.0, |m| m.speed);
        if let Some(m) = ctx.world.mobility[c].as_mut() {
            m.cmd_speed = 0.0;
        }
        if speed > STOPPED_MPS {
            continue;
        }
        let left = left - dt;
        if left > 0.0 {
            if let Some(cs) = ctx.world.carrier[c].as_mut() {
                cs.dismounting = Some(left);
            }
            continue;
        }
        let squads = ctx.world.carrier[c].as_mut().map(|cs| {
            cs.dismounting = None;
            std::mem::take(&mut cs.embarked)
        });
        let squads = squads.unwrap_or_default();
        let radius = ctx.doctrines[ctx.world.side[c].0 as usize].infantry.security_radius_m.get();
        let n = squads.len() as f64;
        let heading = ctx.world.transform[c].heading;
        let centre = ctx.world.transform[c].pos;
        for (i, &k) in squads.iter().enumerate() {
            bail_out(ctx.world, c, k);
            // Security positions on the rear arc, spread ±45° for more than one squad.
            let a = heading + std::f64::consts::PI + if n > 1.0 { (i as f64 / (n - 1.0) - 0.5) * 1.57 } else { 0.0 };
            let at = [centre[0] + libm::sin(a) * radius, centre[1] + libm::cos(a) * radius];
            let from = ctx.world.transform[k].pos;
            if let Some(route) = foot_route(ctx.map, ctx.layers, ctx.world.side[k], ctx.pathfinder, from, &[], at) {
                ctx.world.set_route(k, route, None, Some(a), true, FOOT_ARRIVE_M);
            }
        }
        ctx.events.push(Event::Dismounted { unit: ctx.world.id[c] });
        finished.push(c);
    }
    // The carrier platoon reports once its last carrier is empty.
    let mut reported = Vec::new();
    for c in finished {
        let Some(pid) = ctx.world.platoon[c] else { continue };
        let busy = (0..ctx.world.len()).any(|q| {
            ctx.world.platoon[q] == Some(pid)
                && ctx.world.carrier[q].as_ref().is_some_and(|cs| cs.dismounting.is_some())
        });
        if !busy && !reported.contains(&pid) {
            reported.push(pid);
            let side = ctx.world.side[c];
            ctx.events.push(Event::PlatoonReport {
                side,
                platoon: pid,
                report: crate::command::PlatoonReport::Dismounted,
            });
        }
    }
}

/// A squad ordered to mount walks to its carrier's ramp and boards once there with the carrier
/// stopped (the mount drill time from the carrier's data).
fn boarding(ctx: &mut Ctx, k: usize, dt: f64) {
    let Some(s) = ctx.world.squad[k].as_ref() else { return };
    let Some(c) = s.carrier else { return };
    let Some(left) = s.boarding else { return };
    if !ctx.world.alive(c) {
        if let Some(s) = ctx.world.squad[k].as_mut() {
            s.boarding = None;
        }
        return;
    }
    let ramp = ramp_of(ctx.world, c);
    let pos = ctx.world.transform[k].pos;
    let speed = ctx.world.mobility[c].as_ref().map_or(0.0, |m| m.speed);
    if crate::dist(pos, ramp) > BOARD_M || speed > STOPPED_MPS {
        // Still walking (or the carrier moved): keep heading for the ramp.
        let idle = ctx.world.ai[k].as_ref().is_some_and(|a| a.order == crate::world::Order::Idle);
        let far = match ctx.world.ai[k].as_ref().map(|a| &a.order) {
            Some(crate::world::Order::Move { route, .. }) => route.last().is_none_or(|e| crate::dist(*e, ramp) > 10.0),
            _ => true,
        };
        if (idle || far)
            && ctx.tick.is_multiple_of(crate::PLATOON_AI_EVERY)
            && let Some(route) = foot_route(ctx.map, ctx.layers, ctx.world.side[k], ctx.pathfinder, pos, &[], ramp)
        {
            ctx.world.set_route(k, route, None, None, true, FOOT_ARRIVE_M);
        }
        let t = mount_time(ctx.vehicles, ctx.world, c);
        if let Some(s) = ctx.world.squad[k].as_mut() {
            s.boarding = Some(t);
        }
        return;
    }
    if let Some(ai) = ctx.world.ai[k].as_mut() {
        ai.order = crate::world::Order::Idle;
    }
    let left = left - dt;
    if left > 0.0 {
        if let Some(s) = ctx.world.squad[k].as_mut() {
            s.boarding = Some(left);
        }
        return;
    }
    let room = ctx.world.carrier[c].as_ref().is_some_and(|cs| {
        let aboard: u32 =
            cs.embarked.iter().filter_map(|&q| ctx.world.squad[q].as_ref()).map(|q| q.strength as u32).sum();
        aboard + s.strength as u32 <= cs.capacity_men as u32
    });
    let s = ctx.world.squad[k].as_mut().expect("squad");
    s.boarding = None;
    if !room {
        return;
    }
    s.mounted_in = Some(c);
    s.in_building = None;
    s.speed = 0.0;
    s.target = None;
    if let Some(cs) = ctx.world.carrier[c].as_mut() {
        cs.embarked.push(k);
    }
    if let Some(ai) = ctx.world.ai[k].as_mut() {
        ai.held = None;
        ai.set = false;
    }
    ctx.world.transform[k] = ctx.world.transform[c];
    ctx.events.push(Event::Mounted { unit: ctx.world.id[k] });
    // The dismount platoon reports once every squad still fighting is aboard.
    if let Some(pid) = ctx.world.platoon[k] {
        let all = (0..ctx.world.len())
            .filter(|&q| ctx.world.platoon[q] == Some(pid) && ctx.world.alive(q))
            .all(|q| ctx.world.mounted(q));
        if all {
            let side = ctx.world.side[k];
            ctx.events.push(Event::PlatoonReport {
                side,
                platoon: pid,
                report: crate::command::PlatoonReport::Mounted,
            });
        }
    }
}

fn mount_time(vehicles: &[sim_data::VehicleDef], world: &World, c: usize) -> f64 {
    world.vehicle[c].and_then(|vi| vehicles[vi].troops.as_ref()).map_or(30.0, |t| t.mount_s.get())
}

/// Start the ramp drill on every carrier of the given members that has squads aboard.
pub fn order_dismount(world: &mut World, vehicles: &[sim_data::VehicleDef], carriers: &[usize]) -> bool {
    let mut any = false;
    for &c in carriers {
        if !world.alive(c) {
            continue;
        }
        let t = world.vehicle[c].and_then(|vi| vehicles[vi].troops.as_ref()).map(|t| t.dismount_s.get());
        if let (Some(t), Some(cs)) = (t, world.carrier[c].as_mut())
            && !cs.embarked.is_empty()
            && cs.dismounting.is_none()
        {
            cs.dismounting = Some(t);
            any = true;
        }
    }
    if any {
        for &c in carriers {
            world.halt(c);
        }
    }
    any
}

/// Send squads back to their carriers to mount.
pub fn order_mount(world: &mut World, vehicles: &[sim_data::VehicleDef], squads: &[usize]) -> Vec<usize> {
    let mut carriers = Vec::new();
    for &k in squads {
        let Some(s) = world.squad[k].as_ref() else { continue };
        if s.mounted_in.is_some() || !world.alive(k) {
            continue;
        }
        let Some(c) = s.carrier.filter(|&c| world.alive(c)) else { continue };
        let t = mount_time(vehicles, world, c);
        if let Some(s) = world.squad[k].as_mut() {
            s.boarding = Some(t);
            s.in_building = None;
        }
        if let Some(ai) = world.ai[k].as_mut() {
            ai.held = None;
        }
        if !carriers.contains(&c) {
            carriers.push(c);
        }
    }
    for &c in &carriers {
        world.halt(c);
    }
    carriers
}

// --- dismount platoons ---------------------------------------------------------------------

/// Dismount platoon orders (1 Hz): a move puts the squads on line across the direction of travel,
/// `squad_spacing_m` apart, each on its own foot route (ATP 3-21.8 (2016) ch. 2, platoon line);
/// a battle position is a move to its centre. Arrival is reported once every squad is there.
pub fn platoon_step(platoons: &mut [crate::platoon::Platoon], ctx: &mut Ctx) {
    use crate::platoon::PlatoonOrder;
    for p in platoons.iter_mut().filter(|p| p.dismount) {
        if let PlatoonOrder::Occupy { centre, .. } = p.order {
            p.order = PlatoonOrder::new_move(centre, Vec::new());
        }
        let PlatoonOrder::Move { destination, via, route, .. } = &mut p.order else { continue };
        let movers: Vec<usize> = p
            .members
            .iter()
            .copied()
            .filter(|&k| ctx.world.can_move(k) && !ctx.world.mounted(k))
            .filter(|&k| ctx.world.squad[k].as_ref().is_some_and(|s| s.boarding.is_none() && !s.ineffective))
            .collect();
        if movers.is_empty() {
            continue;
        }
        let n = movers.len() as f64;
        let centre = [
            movers.iter().map(|&k| ctx.world.transform[k].pos[0]).sum::<f64>() / n,
            movers.iter().map(|&k| ctx.world.transform[k].pos[1]).sum::<f64>() / n,
        ];
        let spacing = ctx.doctrines[p.side.0 as usize].infantry.squad_spacing_m.get();
        let from = via.first().copied().unwrap_or(centre);
        let b = if crate::dist(from, *destination) > 1.0 { ai::drive::bearing(from, *destination) } else { p.heading };
        let slot = |i: usize| {
            let off = (i as f64 - (n - 1.0) / 2.0) * spacing;
            [destination[0] + libm::cos(b) * off, destination[1] - libm::sin(b) * off]
        };
        let idle =
            movers.iter().all(|&k| ctx.world.ai[k].as_ref().is_none_or(|a| a.order == crate::world::Order::Idle));
        if route.is_empty() {
            // New order: plan every squad's route.
            // Round known obstacles where that works; else, or when the platoon is to breach,
            // straight at them for the obstacle drill (M8d, `crate::breach`).
            let base = crate::obstacles::Layers::default();
            let breach = p.obstacle_reaction == ai::picture::ObstacleReaction::Breach;
            for (i, &k) in movers.iter().enumerate() {
                let pos = ctx.world.transform[k].pos;
                let side = ctx.world.side[k];
                let planned = foot_route(ctx.map, ctx.layers, side, ctx.pathfinder, pos, via, slot(i));
                let direct = foot_route(ctx.map, &base, side, ctx.pathfinder, pos, via, slot(i));
                let len = |r: &Vec<crate::Vec2>| ai::formation::length(r);
                let m = ctx.obstacle_model;
                let factor = if breach { m.breach_detour_factor.get() } else { m.bypass_detour_factor.get() };
                let chosen = match (planned, direct) {
                    (Some(a), Some(b)) => Some(if len(&a) > factor * len(&b).max(1.0) { b } else { a }),
                    (a, b) => a.or(b),
                };
                match chosen {
                    Some(r) => ctx.world.set_route(k, r, p.speed_limit, Some(b), true, FOOT_ARRIVE_M),
                    None => ctx.events.push(Event::NoRoute { unit: ctx.world.id[k] }),
                }
            }
            *route = vec![centre, *destination];
            p.heading = b;
            continue;
        }
        if !idle {
            continue;
        }
        // Everyone stopped: there, or interrupted (a halt, a contact drill): re-plan the rest.
        let there = movers.iter().enumerate().all(|(i, &k)| crate::dist(ctx.world.transform[k].pos, slot(i)) < 15.0);
        if there {
            let at = *destination;
            p.order = PlatoonOrder::None;
            ctx.events.push(Event::PlatoonReport {
                side: p.side,
                platoon: p.id,
                report: crate::command::PlatoonReport::SetAt { pos: at },
            });
        } else if movers.iter().all(|&k| ctx.world.ai[k].as_ref().is_none_or(|a| a.held.is_none())) {
            route.clear();
        }
    }
}

// --- how squads look and see (plan §3) ------------------------------------------------------

/// A squad's signature row and the height of the floor it fights from (0 outside buildings;
/// in a building the upper floor if there is one).
pub fn signature<'a>(
    def: &'a sim_data::SquadDef,
    s: &crate::world::SquadState,
    map: &terrain::BakedMap,
    td: &sim_data::TerrainData,
) -> (&'a sim_data::PostureSignature, f64) {
    let sig = &def.signature;
    if let Some(b) = s.in_building.and_then(|id| map.building(id)) {
        let floors = td.floors(b.class, b.height_m as f64);
        let floor = (floors.min(2) - 1) as f64 * td.building(b.class).floor_height_m.get();
        return (&sig.in_building, floor);
    }
    let row = match s.posture {
        Posture::Moving => &sig.moving,
        Posture::Halted => &sig.halted,
        Posture::DugIn => &sig.dug_in,
    };
    (row, 0.0)
}

/// Where a squad inside building `id` at `inside` looks out towards `toward` (and is seen from
/// there): just outside the wall on that side, so the building's own height does not block the
/// sight line (plan §5: visible only through the facade facing the observer).
pub fn facade_point(map: &terrain::BakedMap, id: u32, inside: crate::Vec2, toward: crate::Vec2) -> crate::Vec2 {
    let d = crate::dist(inside, toward);
    if d < 1.0 {
        return inside;
    }
    let (ux, uy) = ((toward[0] - inside[0]) / d, (toward[1] - inside[1]) / d);
    let mut p = inside;
    for _ in 0..80 {
        let (i, j) = map.elevation.cell_of(p[0], p[1]);
        if map.building_id.get(i, j) != id {
            return p;
        }
        p = [p[0] + ux * 0.5, p[1] + uy * 0.5];
    }
    p
}
