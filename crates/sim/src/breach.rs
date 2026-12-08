//! React to obstacle and breaching (docs/plans/M8D-ENGINEERS.md §2–§3; DESIGN.md §14 #40).
//!
//! ATP 3-20.15 battle drill *react to obstacle*: a platoon whose route meets an obstacle it knows
//! it cannot cross halts short of it, reports, and by its ON OBSTACLE setting bypasses it
//! (ATP 3-90.4: when time and terrain allow), breaches it, or waits for orders. A breach follows
//! FM 3-34.2 (2000) SOSRA as far as the platoon itself goes: the breacher reduces a lane (a plough
//! or roller tank at its breaching speed, FM 20-32 (1998) ch. 10; or engineer squads by hand),
//! the rest overwatch from where they halted, then the platoon goes through the lane. Suppression
//! and obscuration are the commander's: other platoons, smoke, fire missions.

use ai::picture::ObstacleReaction;
use sim_data::{KitKind, VehicleRule};

use crate::command::PlatoonReport;
use crate::obstacles::{Lane, Passage};
use crate::platoon::{Platoon, PlatoonOrder};
use crate::platoon_ai::{Ctx, centroid};
use crate::world::Order;
use crate::{DT, Vec2, dist};

/// The breacher has reached the point of breach within this distance (m).
const AT_ENTRY_M: f64 = 15.0;
/// Engineers work at the lane head from within this distance (m).
const AT_HEAD_M: f64 = 20.0;
/// Hand breaching: the lane runs this far either side of the band (m).
const HAND_OVERRUN_M: f64 = 5.0;

/// The obstacle drill for one platoon (1 Hz), before its order step.
pub fn step(p: &mut Platoon, ctx: &mut Ctx) {
    if ctx.obstacles.list.is_empty() {
        return;
    }
    // Waiting for a lane: go on through it once one is open.
    if let Some(o) = p.wait_lane {
        match &p.held {
            Some(PlatoonOrder::Move { .. }) if p.order == PlatoonOrder::None => {
                // A lane is open, or the platoon has since been told to breach and can: go on
                // (the drill then breaches at the obstacle).
                let lane = ctx.obstacles.list[o].lanes.iter().any(|l| !l.open);
                if lane || (p.obstacle_reaction == ObstacleReaction::Breach && can_breach(p, ctx, o)) {
                    let held = p.held.take().expect("matched");
                    if let Some((dest, ahead)) = held.move_ahead() {
                        p.order = PlatoonOrder::new_move(dest, ahead);
                    }
                    p.wait_lane = None;
                }
            }
            _ => p.wait_lane = None, // another order came
        }
    }
    if matches!(p.order, PlatoonOrder::Breach { .. }) {
        breach_step(p, ctx);
        return;
    }
    if !matches!(p.order, PlatoonOrder::Move { .. }) || p.withdraw {
        return;
    }
    let Some((o, at)) = blocking(p, ctx) else { return };
    // Engineers riding in the platoon's carriers, with no vehicle kit for the obstacle: drive on
    // and dismount them close to it (FM 3-34.2 (2000) ch. 2), not where it is first known.
    if let Some(m) = ctx.obstacle_model.engineer_dismount_m.as_ref()
        && p.obstacle_reaction == ObstacleReaction::Breach
        && !p.dismount
        && assets(p, ctx, o).0.is_none()
        && carried_engineers(p, ctx).is_some()
    {
        let movers = movers(p, ctx);
        if !movers.is_empty() && dist(centroid(ctx.world, &movers), at) > m.get() {
            return;
        }
    }
    react(p, ctx, o, at);
}

/// The platoon of engineer squads riding in this platoon's carriers, if any (TODO D8).
fn carried_engineers(p: &Platoon, ctx: &Ctx) -> Option<ai::picture::PlatoonId> {
    let w = &ctx.world;
    (0..w.len()).find_map(|k| {
        let s = w.squad[k].as_ref()?;
        (w.alive(k)
            && !s.ineffective
            && ctx.squads[s.def].engineer
            && s.mounted_in.is_some_and(|c| p.members.contains(&c)))
        .then_some(w.platoon[k])
        .flatten()
    })
}

/// Is `pt` closed by a known obstacle for this platoon? Vehicle platoons: closed to the leader's
/// type, or mined. Squads: closed on foot; engineers also stop at what closes the road to
/// vehicles (wire, abatis, a minefield) when ordered to breach, to open it for the tanks.
fn closed_at(p: &Platoon, ctx: &Ctx, leader: Option<usize>, engineers: bool, pt: Vec2) -> Option<usize> {
    let f = &*ctx.obstacles;
    let o = f.at(pt)?;
    let ob = &f.list[o];
    if !ob.known[p.side.0 as usize] {
        return None;
    }
    // A lane opens the obstacle, unless it is a laid bridge too light for the leader (TODO D13b).
    if let Some(l) = ob.lane_at(pt) {
        let mass = leader.and_then(|k| ctx.world.vehicle[k]).map(|vi| ctx.vehicles[vi].mobility.combat_mass_kg.get());
        if mass.is_none_or(|m| l.vehicle_passage(m) != Passage::Blocked) {
            return None;
        }
    }
    let model = ctx.obstacle_model;
    let rule = model.kinds[ob.kind].vehicle;
    let closed = match leader {
        Some(k) => {
            let v = &ctx.vehicles[ctx.world.vehicle[k]?];
            rule == VehicleRule::Mined || f.vehicle_passage(model, o, v, pt) == Passage::Blocked
        }
        None => {
            f.foot_passage(model, o, pt) == Passage::Blocked
                || (engineers && matches!(rule, VehicleRule::Mined | VehicleRule::NoGo | VehicleRule::Slow(_)))
        }
    };
    closed.then_some(o)
}

fn movers(p: &Platoon, ctx: &Ctx) -> Vec<usize> {
    p.members.iter().copied().filter(|&k| ctx.world.can_move(k) && !ctx.world.mounted(k)).collect()
}

fn engineers_of(p: &Platoon, ctx: &Ctx) -> Vec<usize> {
    movers(p, ctx)
        .into_iter()
        .filter(|&k| ctx.world.squad[k].as_ref().is_some_and(|s| !s.ineffective && ctx.squads[s.def].engineer))
        .collect()
}

/// The first point of the platoon's remaining route closed by a known obstacle, or a member
/// stopped at one.
fn blocking(p: &Platoon, ctx: &Ctx) -> Option<(usize, Vec2)> {
    let movers = movers(p, ctx);
    let leader = (!p.dismount).then(|| movers.first().copied()).flatten();
    let engineers = p.dismount && p.obstacle_reaction == ObstacleReaction::Breach && !engineers_of(p, ctx).is_empty();
    for &k in &movers {
        if let Some(&o) = ctx.obstacles.met.get(&k)
            && ctx.obstacles.list[o].known[p.side.0 as usize]
        {
            return Some((o, ctx.world.transform[k].pos));
        }
    }
    let mut paths: Vec<Vec<Vec2>> = Vec::new();
    match &p.order {
        PlatoonOrder::Move { route, progress, .. } if !p.dismount && !route.is_empty() => {
            paths.push(ai::formation::remaining(route, progress[0]));
        }
        _ => {
            for &k in &movers {
                if let Some(Order::Move { route, segment, .. }) = ctx.world.ai[k].as_ref().map(|a| &a.order) {
                    let mut r = vec![ctx.world.transform[k].pos];
                    r.extend(route.iter().skip(segment + 1).copied());
                    paths.push(r);
                }
            }
        }
    }
    let step = ctx.obstacles.cell_m * 0.5;
    for path in paths {
        for w in path.windows(2) {
            let n = (dist(w[0], w[1]) / step).ceil().max(1.0) as usize;
            for i in 0..=n {
                let t = i as f64 / n as f64;
                let pt = [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t];
                if let Some(o) = closed_at(p, ctx, leader, engineers, pt) {
                    return Some((o, pt));
                }
            }
        }
    }
    None
}

fn report(p: &Platoon, ctx: &mut Ctx, r: PlatoonReport) {
    ctx.report(p, r);
}

/// Halt short of obstacle `o` with the move held, and wait for a lane or orders.
fn halt_for_lane(p: &mut Platoon, ctx: &mut Ctx, o: usize) {
    let resume = p.order.move_ahead();
    p.halt();
    if p.held.is_none()
        && let Some((d, ahead)) = resume
    {
        p.held = Some(PlatoonOrder::new_move(d, ahead));
    }
    p.wait_lane = Some(o);
    for &k in &p.members {
        ctx.world.halt(k);
    }
}

/// React to obstacle `o` met at `at` (ATP 3-20.15 battle drill react to obstacle).
fn react(p: &mut Platoon, ctx: &mut Ctx, o: usize, at: Vec2) {
    let reaction = p.obstacle_reaction;
    p.obstacle_tick = Some(ctx.tick);
    let name = ctx.obstacle_model.kinds[ctx.obstacles.list[o].kind].name.clone();
    report(p, ctx, PlatoonReport::Obstacle { kind: name, at, reaction });
    match reaction {
        ObstacleReaction::Halt => halt_for_lane(p, ctx, o),
        ObstacleReaction::Bypass => {
            if !bypass(p, ctx) {
                report(p, ctx, PlatoonReport::NoBypass);
                halt_for_lane(p, ctx, o);
            }
        }
        ObstacleReaction::Breach => {
            if !start_breach(p, ctx, o, at) {
                let r = if engineers_aboard(p, ctx, o, at) {
                    PlatoonReport::Breaching { at: ctx.obstacles.list[o].nearest(at) }
                } else {
                    PlatoonReport::NoBreachAsset
                };
                report(p, ctx, r);
                halt_for_lane(p, ctx, o);
            }
        }
    }
}

/// Engineer squads riding in the platoon's carriers (TODO D8; FM 3-34.2 (2000) ch. 2: the
/// breach force carries its engineers forward and dismounts them at the obstacle): they get out
/// and are sent across the obstacle, where their own drill breaches it by hand; the carriers
/// wait for the lane (`halt_for_lane`) and the engineers stay on it to mark it. True if sent.
fn engineers_aboard(p: &Platoon, ctx: &mut Ctx, o: usize, at: Vec2) -> bool {
    let kind = &ctx.obstacle_model.kinds[ctx.obstacles.list[o].kind];
    if p.dismount || (kind.hand_breach_s.is_none() && kind.vehicle != VehicleRule::Mined) {
        return false;
    }
    let Some(dp) = carried_engineers(p, ctx) else { return false };
    // Across the band, square to it, on from the side the platoon is on.
    let ob = &ctx.obstacles.list[o];
    let q = ob.nearest(at);
    let movers = movers(p, ctx);
    let c = centroid(ctx.world, &movers);
    let d = dist(q, c).max(1.0);
    let far = ob.half + 30.0;
    let to = [q[0] + (q[0] - c[0]) / d * far, q[1] + (q[1] - c[1]) / d * far];
    ctx.sim_cmds.push((p.side, crate::Command::Dismount { platoon: p.id }));
    ctx.sim_cmds
        .push((p.side, crate::Command::SetObstacleReaction { platoon: dp, reaction: ObstacleReaction::Breach }));
    ctx.sim_cmds.push((
        p.side,
        crate::Command::PlatoonMove {
            platoon: dp,
            destination: to,
            via: vec![],
            formation: None,
            technique: sim_data::Technique::Traveling,
            speed_limit_mps: None,
        },
    ));
    true
}

/// Re-plan round what the side knows, if the detour is within the doctrine's factor of the
/// route that is left (ATP 3-90.4: bypass when time and terrain allow).
fn bypass(p: &mut Platoon, ctx: &mut Ctx) -> bool {
    let Some((dest, ahead)) = p.order.move_ahead() else { return false };
    let movers = movers(p, ctx);
    let Some(&lead) = movers.first() else { return false };
    let from = ctx.world.transform[lead].pos;
    let old: f64 = match &p.order {
        PlatoonOrder::Move { route, progress, .. } if !route.is_empty() && !p.dismount => {
            ai::formation::length(route) - progress[0]
        }
        _ => {
            let mut pts = vec![from];
            pts.extend(ahead.iter().copied());
            pts.push(dest);
            pts.windows(2).map(|w| dist(w[0], w[1])).sum()
        }
    };
    let new = if p.dismount {
        crate::infantry::foot_route(ctx.map, ctx.layers, p.side, ctx.pathfinder, from, &ahead, dest)
    } else {
        let avoid = crate::platoon_ai::avoids_built_up(p, ctx);
        ctx.route_via(lead, &ahead, dest, avoid).map(|r| r.0)
    };
    let Some(r) = new else { return false };
    let len: f64 = r.windows(2).map(|w| dist(w[0], w[1])).sum();
    if len > old.max(1.0) * ctx.obstacle_model.bypass_detour_factor.get() {
        return false;
    }
    p.order = PlatoonOrder::new_move(dest, ahead);
    true
}

/// Start a breach of obstacle `o` met at `at`, if the platoon has a plough or roller that can
/// reduce it, or engineer squads. The lane crosses the band square on at the nearest point of
/// its line, from the side the platoon is on.
fn start_breach(p: &mut Platoon, ctx: &mut Ctx, o: usize, at: Vec2) -> bool {
    let Some((dest, ahead)) = p.order.move_ahead() else { return false };
    let model = ctx.obstacle_model;
    let movers = movers(p, ctx);
    let (breacher, engineers) = assets(p, ctx, o);
    let ob = &ctx.obstacles.list[o];
    if breacher.is_none() && engineers.is_empty() {
        return false;
    }
    let q = ob.nearest(at);
    // The band's direction at q, and its normal pointing the way the platoon is going.
    let seg = ob
        .points
        .windows(2)
        .min_by(|a, b| crate::obstacles::seg_dist(q, a[0], a[1]).total_cmp(&crate::obstacles::seg_dist(q, b[0], b[1])))
        .expect("two points");
    let (tx, ty) = (seg[1][0] - seg[0][0], seg[1][1] - seg[0][1]);
    let l = (tx * tx + ty * ty).sqrt().max(1e-9);
    let mut n = [-ty / l, tx / l];
    let centre = centroid(ctx.world, &movers);
    let toward = [q[0] - centre[0], q[1] - centre[1]];
    if n[0] * toward[0] + n[1] * toward[1] < 0.0 {
        n = [-n[0], -n[1]];
    }
    let line = breacher.and_then(|k| line_charge(ctx, k));
    let timed = breacher.and_then(|k| timed_kit(ctx, k));
    // A charge lands from the near edge of the band on (its stand-off is behind it); a bridge or
    // a blade works from the edge.
    let over = match (breacher, line, timed) {
        (Some(_), Some(_), _) => 0.0,
        (Some(_), None, None) => model.lane_overrun_m.get(),
        _ => HAND_OVERRUN_M,
    };
    let reach = ob.half + over;
    // A line charge is fired from its stand-off short of the band (FM 20-32 (1998) ch. 10).
    let back = reach + line.map_or(0.0, |l| l.standoff_m);
    let (m, e) = (&ctx.map.manifest, 2.0 * ctx.map.manifest.cell_size_m);
    let clamp = |v: Vec2| [v[0].clamp(e, m.width_m() - e), v[1].clamp(e, m.height_m() - e)];
    let entry = clamp([q[0] - n[0] * back, q[1] - n[1] * back]);
    let exit = clamp([q[0] + n[0] * reach, q[1] + n[1] * reach]);
    // Everyone else halts in place and overwatches.
    for &k in &p.members {
        if Some(k) != breacher && !engineers.contains(&k) {
            ctx.world.halt(k);
        }
    }
    for &k in breacher.iter().chain(engineers.iter()) {
        route_to(ctx, k, entry, p.side);
    }
    report(p, ctx, PlatoonReport::Breaching { at: q });
    p.order = PlatoonOrder::Breach { obstacle: o, entry, exit, breacher, engineers, lane: None, resume: (dest, ahead) };
    true
}

/// Route `k` to `to`; from inside an obstacle band (where it was halted) there may be no planned
/// route out, so then straight back the way it came.
/// The plough or roller tank and the engineer squads able to breach obstacle `o`.
fn assets(p: &Platoon, ctx: &Ctx, o: usize) -> (Option<usize>, Vec<usize>) {
    let kind = &ctx.obstacle_model.kinds[ctx.obstacles.list[o].kind];
    let width = 2.0 * ctx.obstacles.list[o].half;
    // What each kit can reduce: ploughs, rollers and line charges the kit-breach kinds (mines,
    // wire); a bridge a gap it spans; a blade ditches, abatis and teeth.
    let fits = |kd: &sim_data::KitDef| match kd.kind {
        KitKind::Plough | KitKind::Roller | KitKind::LineCharge => kind.kit_breach,
        KitKind::Bridge => kind.vehicle == VehicleRule::Gap && kd.span_m.as_ref().is_some_and(|s| width <= s.get()),
        KitKind::Blade => kind.blade_breach,
    };
    // A line charge goes first where there is one, and the plough or roller then proofs its lane
    // (TODO D13d; FM 20-32 (1998) ch. 10: the MICLIC clears the lane, a roller or plough proofs
    // it); otherwise the first fitting kit in the platoon.
    let breacher = (!p.dismount)
        .then(|| {
            movers(p, ctx)
                .into_iter()
                .filter(|k| {
                    ctx.obstacles.kits.get(k).is_some_and(|s| {
                        let kd = &ctx.obstacle_model.kits[s.kit];
                        !s.wrecked && fits(kd) && kd.charges.as_ref().is_none_or(|c| (s.fired as f64) < c.get())
                    })
                })
                .min_by_key(|k| {
                    let kind = ctx.obstacles.kits.get(k).map(|s| ctx.obstacle_model.kits[s.kit].kind);
                    u8::from(kind != Some(KitKind::LineCharge))
                })
        })
        .flatten();
    let engineers = if p.dismount && (kind.hand_breach_s.is_some() || kind.vehicle == VehicleRule::Mined) {
        engineers_of(p, ctx)
    } else {
        Vec::new()
    };
    (breacher, engineers)
}

/// Engineers build an obstacle during the battle (TODO D9; FM 90-7 (1994) ch. 2: obstacles are
/// emplaced by engineer squads along the line the commander sites; ATP 3-90.8 (2014) ch. 3). Each
/// squad works its own stretch of the line from the side the platoon came from; work goes on at
/// the share of squads at their stretch and not suppressed above `breach_suppression_stop`.
/// Finished, the obstacle is the side's (a minefield with the side's pressure mine at
/// `hasty_density`); the platoon reports and stands.
pub fn build_step(p: &mut Platoon, ctx: &mut Ctx) {
    let PlatoonOrder::Build { kind, a, b, toward, mut done_s, need_s } = p.order.clone() else { return };
    let model = ctx.obstacle_model;
    let kd = &model.kinds[kind];
    let eng = engineers_of(p, ctx);
    if eng.is_empty() {
        p.order = PlatoonOrder::None;
        report(p, ctx, PlatoonReport::BuildStopped);
        return;
    }
    let dt = crate::PLATOON_AI_EVERY as f64 * DT;
    let len = dist(a, b).max(1.0);
    let (tx, ty) = ((b[0] - a[0]) / len, (b[1] - a[1]) / len);
    let mut nrm = [-ty, tx];
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    if nrm[0] * (toward[0] - mid[0]) + nrm[1] * (toward[1] - mid[1]) < 0.0 {
        nrm = [-nrm[0], -nrm[1]];
    }
    let back = kd.width_m.get() / 2.0 + 10.0;
    let n = eng.len();
    let stop = model.breach_suppression_stop.get();
    let mut working = 0usize;
    for (i, &k) in eng.iter().enumerate() {
        let t = (i as f64 + 0.5) / n as f64 * len;
        let spot = [a[0] + tx * t + nrm[0] * back, a[1] + ty * t + nrm[1] * back];
        let pos = ctx.world.transform[k].pos;
        if dist(pos, spot) <= AT_HEAD_M {
            if ctx.world.suppression[k] < stop {
                working += 1;
            }
        } else if idle(ctx, k) {
            route_to(ctx, k, spot, p.side);
        }
    }
    done_s += dt * working as f64 / n as f64;
    if done_s < need_s {
        if let PlatoonOrder::Build { done_s: d, .. } = &mut p.order {
            *d = done_s;
        }
        return;
    }
    let mines = if kd.vehicle == VehicleRule::Mined {
        let year = ctx.years[p.side.0 as usize];
        let mine = model
            .mines
            .iter()
            .position(|m| m.fuze == sim_data::Fuze::Pressure && m.in_service.contains(year))
            .or_else(|| model.mines.iter().position(|m| m.in_service.contains(year)));
        match (mine, model.hasty_density.as_ref()) {
            (Some(mi), Some(d)) => vec![(mi, d.get())],
            _ => {
                p.order = PlatoonOrder::None;
                report(p, ctx, PlatoonReport::BuildStopped);
                return;
            }
        }
    } else {
        Vec::new()
    };
    ctx.obstacles.add(p.side, kind, vec![a, b], kd.width_m.get() / 2.0, kd.height_m.get(), mines);
    p.order = PlatoonOrder::None;
    report(p, ctx, PlatoonReport::ObstacleBuilt { kind: kd.name.clone(), at: mid });
}

/// What a line-charge kit on vehicle `k` does (None for a plough or roller).
#[derive(Debug, Clone, Copy)]
struct LineCharge {
    charges: u32,
    length_m: f64,
    fire_s: f64,
    standoff_m: f64,
}

/// The work time of a bridge or blade kit on vehicle `k` (None for other kits).
fn timed_kit(ctx: &Ctx, k: usize) -> Option<f64> {
    let kd = &ctx.obstacle_model.kits[ctx.obstacles.kits.get(&k)?.kit];
    matches!(kd.kind, KitKind::Bridge | KitKind::Blade).then(|| kd.work_s.as_ref().map_or(0.0, |w| w.get()))
}

/// The load limits of the bridge kit on vehicle `k` as masses (TODO D13b; FM 5-34 risk
/// crossings): the class over `mlc_per_kg` (MLC = short tons, as for the map's bridges).
fn bridge_load(ctx: &Ctx, k: usize) -> Option<crate::obstacles::LaneLoad> {
    let kd = &ctx.obstacle_model.kits[ctx.obstacles.kits.get(&k)?.kit];
    if kd.kind != KitKind::Bridge {
        return None;
    }
    let per_kg = ctx.td.bridges.mlc_per_kg.get();
    let mlc = kd.mlc.as_ref()?.get();
    let caution = kd.caution_mlc.as_ref().map_or(mlc, |c| c.get());
    Some(crate::obstacles::LaneLoad {
        normal_kg: mlc / per_kg,
        caution_kg: caution / per_kg,
        caution_mps: kd.caution_speed_mps.as_ref().map_or(f64::INFINITY, |v| v.get()),
    })
}

fn line_charge(ctx: &Ctx, k: usize) -> Option<LineCharge> {
    let kd = &ctx.obstacle_model.kits[ctx.obstacles.kits.get(&k)?.kit];
    (kd.kind == sim_data::KitKind::LineCharge).then(|| LineCharge {
        charges: kd.charges.as_ref().map_or(0, |c| c.get() as u32),
        length_m: kd.lane_length_m.as_ref().map_or(0.0, |l| l.get()),
        fire_s: kd.fire_s.as_ref().map_or(0.0, |f| f.get()),
        standoff_m: kd.standoff_m.as_ref().map_or(0.0, |d| d.get()),
    })
}

/// A plough or roller tank of the platoon other than `k`, able to proof a lane (TODO D13a).
fn proofer(p: &Platoon, ctx: &Ctx, k: usize) -> Option<usize> {
    movers(p, ctx).into_iter().find(|&j| {
        j != k
            && ctx.obstacles.kits.get(&j).is_some_and(|s| {
                !s.wrecked && matches!(ctx.obstacle_model.kits[s.kit].kind, KitKind::Plough | KitKind::Roller)
            })
    })
}

fn can_breach(p: &Platoon, ctx: &Ctx, o: usize) -> bool {
    let (b, e) = assets(p, ctx, o);
    b.is_some() || !e.is_empty()
}

fn route_to(ctx: &mut Ctx, k: usize, to: Vec2, side: crate::SideId) {
    let from = ctx.world.transform[k].pos;
    if ctx.world.squad[k].is_some() {
        let r = crate::infantry::foot_route(ctx.map, ctx.layers, side, ctx.pathfinder, from, &[], to);
        ctx.world.set_route(k, r.unwrap_or_else(|| vec![from, to]), None, None, true, 3.0);
    } else {
        let r = ctx.route_for(k, to);
        ctx.world.set_route(k, r.unwrap_or_else(|| vec![from, to]), None, None, true, 5.0);
    }
}

fn idle(ctx: &Ctx, k: usize) -> bool {
    ctx.world.ai[k].as_ref().is_none_or(|a| matches!(a.order, Order::Idle | Order::Face { .. }))
}

fn breach_step(p: &mut Platoon, ctx: &mut Ctx) {
    let PlatoonOrder::Breach { obstacle: o, entry, exit, breacher, engineers, mut lane, resume } = p.order.clone()
    else {
        return;
    };
    let model = ctx.obstacle_model;
    let dt = crate::PLATOON_AI_EVERY as f64 * DT;
    let total = dist(entry, exit);
    let dir = [(exit[0] - entry[0]) / total.max(1e-9), (exit[1] - entry[1]) / total.max(1e-9)];
    let along = |pt: Vec2| ((pt[0] - entry[0]) * dir[0] + (pt[1] - entry[1]) * dir[1]).clamp(0.0, total);
    // A failed breach is taken up by the platoon's next asset able to reduce the obstacle, if
    // any (FM 3-34.2 (2000) ch. 2: the breach force plans redundant assets, as losses of breaching
    // vehicles are expected); else the platoon halts for a lane.
    let fail = |p: &mut Platoon, ctx: &mut Ctx| {
        report(p, ctx, PlatoonReport::BreachFailed);
        p.order = PlatoonOrder::new_move(resume.0, resume.1.clone());
        let mid = [(entry[0] + exit[0]) / 2.0, (entry[1] + exit[1]) / 2.0];
        if !start_breach(p, ctx, o, mid) {
            halt_for_lane(p, ctx, o);
        }
    };
    let done = |p: &mut Platoon, ctx: &mut Ctx, li: usize| {
        let l = &mut ctx.obstacles.list[o].lanes[li];
        l.b = exit;
        l.open = false;
        ctx.obstacles.touch(o);
        let q = ctx.obstacles.list[o].nearest([(entry[0] + exit[0]) / 2.0, (entry[1] + exit[1]) / 2.0]);
        report(p, ctx, PlatoonReport::LaneOpen { at: q });
        // Through the lane one at a time (FM 20-32 ch. 10: traffic in a 4.5 m lane is one way).
        p.formation = sim_data::Formation::Column;
        p.order = PlatoonOrder::new_move(resume.0, resume.1.clone());
    };
    match (breacher, engineers.is_empty()) {
        // Bridge layer (TODO D9; FM 90-13 (1998) gap crossing, FM 5-34: an AVLB launches its
        // scissors bridge over the gap in a few minutes) or a combat engineer vehicle's blade
        // (FM 5-34: the dozer fills a lane through a ditch or pushes felled trees and blocks
        // aside): at the near edge, `work_s` of work, then the lane is open across the band.
        (Some(k), _) if timed_kit(ctx, k).is_some() => {
            let work = timed_kit(ctx, k).expect("checked");
            if !ctx.world.can_move(k) {
                return fail(p, ctx);
            }
            let pos = ctx.world.transform[k].pos;
            if dist(pos, entry) > AT_ENTRY_M {
                if idle(ctx, k) {
                    route_to(ctx, k, entry, p.side);
                }
                return;
            }
            ctx.world.halt(k);
            let li = match lane {
                Some(li) => li,
                None => {
                    let half = model.lane_width_m.get() / 2.0;
                    let load = bridge_load(ctx, k);
                    let lanes = &mut ctx.obstacles.list[o].lanes;
                    lanes.push(Lane { a: entry, b: entry, half, residual: 0.0, open: true, load });
                    if let Some(st) = ctx.obstacles.kits.get_mut(&k) {
                        st.armed = Some(ctx.tick);
                    }
                    lanes.len() - 1
                }
            };
            lane = Some(li);
            let armed = ctx.obstacles.kits.get(&k).and_then(|s| s.armed).unwrap_or(ctx.tick);
            if (ctx.tick - armed) as f64 * DT >= work {
                let bridge = bridge_load(ctx, k).is_some();
                if let Some(st) = ctx.obstacles.kits.get_mut(&k) {
                    st.fired += 1;
                    st.armed = None;
                    if bridge {
                        st.laid = Some((o, li));
                    }
                }
                return done(p, ctx, li);
            }
        }
        // Line charge (TODO D9; FM 20-32 (1998) ch. 10, FM 90-13-1 (1991)): from the launch point
        // the charge is fired across the band and clears its length at once; the launcher moves
        // up the cleared lane to fire the next. The lane is not proofed: the mines the blast
        // missed are still in it.
        (Some(k), _) if line_charge(ctx, k).is_some() => {
            let lc = line_charge(ctx, k).expect("checked");
            if !ctx.world.can_move(k) {
                return fail(p, ctx);
            }
            let kit = ctx.obstacles.kits.get(&k).cloned().expect("a kit");
            let kd = &model.kits[kit.kit];
            let head = lane.map_or(entry, |li| ctx.obstacles.list[o].lanes[li].b);
            // Launch from the stand-off behind the head of the lane (the entry for the first).
            let along_head = along(head);
            let launch = if lane.is_none() {
                entry
            } else {
                let s = (along_head - lc.standoff_m).max(0.0);
                [entry[0] + dir[0] * s, entry[1] + dir[1] * s]
            };
            let pos = ctx.world.transform[k].pos;
            if dist(pos, launch) > AT_ENTRY_M {
                if idle(ctx, k) {
                    route_to(ctx, k, launch, p.side);
                }
                if let Some(st) = ctx.obstacles.kits.get_mut(&k) {
                    st.armed = None;
                }
            } else if kit.fired >= lc.charges {
                return fail(p, ctx);
            } else {
                ctx.world.halt(k);
                let armed = *ctx.obstacles.kits.get_mut(&k).expect("a kit").armed.get_or_insert(ctx.tick);
                if (ctx.tick - armed) as f64 * DT >= lc.fire_s {
                    let reach = (along_head + lc.standoff_m.max(0.0) + lc.length_m).min(total);
                    let b = [entry[0] + dir[0] * reach, entry[1] + dir[1] * reach];
                    let li = match lane {
                        Some(li) => li,
                        None => {
                            let residual = 1.0 - kd.clear_pressure.get().min(kd.clear_full_width.get());
                            let half = model.lane_width_m.get() / 2.0;
                            let lanes = &mut ctx.obstacles.list[o].lanes;
                            lanes.push(Lane { a: entry, b: entry, half, residual, open: true, load: None });
                            lanes.len() - 1
                        }
                    };
                    ctx.obstacles.list[o].lanes[li].b = b;
                    ctx.obstacles.touch(o);
                    let st = ctx.obstacles.kits.get_mut(&k).expect("a kit");
                    st.fired += 1;
                    st.armed = None;
                    lane = Some(li);
                    if reach >= total - 3.0 {
                        // FM 20-32 (1998) ch. 10: a line-charge lane is proofed by a roller or
                        // plough before traffic uses it (TODO D13a). The platoon's plough or
                        // roller tank, if any, drives the lane; it is open once that is done.
                        if let Some(pk) = proofer(p, ctx, k) {
                            // The plough or roller clears ahead of itself as it goes: the lane
                            // holds what it misses (it stays closed to traffic until through).
                            let pkd = &model.kits[ctx.obstacles.kits[&pk].kit];
                            let missed = 1.0 - pkd.clear_pressure.get().min(pkd.clear_full_width.get());
                            let l = &mut ctx.obstacles.list[o].lanes[li];
                            l.residual = l.residual.min(missed * model.lane_follow_factor.get());
                            route_to(ctx, pk, entry, p.side);
                            if let PlatoonOrder::Breach { breacher: b, lane: l, .. } = &mut p.order {
                                *b = Some(pk);
                                *l = Some(li);
                            }
                            return;
                        }
                        return done(p, ctx, li);
                    }
                }
            }
        }
        // Plough or roller.
        (Some(k), _) => {
            let kit = ctx.obstacles.kits.get(&k).cloned();
            if !ctx.world.can_move(k) || kit.as_ref().is_none_or(|s| s.wrecked) {
                return fail(p, ctx);
            }
            let kd = &model.kits[kit.expect("checked").kit];
            let pos = ctx.world.transform[k].pos;
            match lane {
                None => {
                    if dist(pos, entry) <= AT_ENTRY_M {
                        let missed = 1.0 - kd.clear_pressure.get().min(kd.clear_full_width.get());
                        let residual = missed * model.lane_follow_factor.get();
                        let half = model.lane_width_m.get() / 2.0;
                        let lanes = &mut ctx.obstacles.list[o].lanes;
                        lanes.push(Lane { a: entry, b: entry, half, residual, open: true, load: None });
                        lane = Some(lanes.len() - 1);
                        ctx.world.set_route(k, vec![pos, exit], Some(kd.breach_speed_mps.get()), None, false, 3.0);
                    } else if idle(ctx, k) {
                        route_to(ctx, k, entry, p.side);
                    }
                }
                Some(li) => {
                    let s = along(pos);
                    let l = &mut ctx.obstacles.list[o].lanes[li];
                    let head = [entry[0] + dir[0] * s, entry[1] + dir[1] * s];
                    if dist(head, entry) > dist(l.b, entry) {
                        l.b = head;
                    }
                    ctx.obstacles.touch(o);
                    if s >= total - 3.0 {
                        // Through: what the plough or roller missed is what is left, unless the
                        // lane (proofed after a line charge) already held less.
                        let missed = 1.0 - kd.clear_pressure.get().min(kd.clear_full_width.get());
                        let l = &mut ctx.obstacles.list[o].lanes[li];
                        l.residual = l.residual.min(missed * model.lane_follow_factor.get());
                        return done(p, ctx, li);
                    }
                    if idle(ctx, k) {
                        ctx.world.set_route(k, vec![pos, exit], Some(kd.breach_speed_mps.get()), None, false, 3.0);
                    }
                }
            }
        }
        // Engineers by hand.
        (None, false) => {
            let alive: Vec<usize> = engineers
                .iter()
                .copied()
                .filter(|&k| ctx.world.can_move(k) && ctx.world.squad[k].as_ref().is_some_and(|s| !s.ineffective))
                .collect();
            if alive.is_empty() {
                return fail(p, ctx);
            }
            let ob = &ctx.obstacles.list[o];
            let kind = &model.kinds[ob.kind];
            let rate = if kind.vehicle == VehicleRule::Mined {
                model.hand_breach_mine_m_per_min.get() / 60.0
            } else {
                total / kind.hand_breach_s.as_ref().map_or(f64::INFINITY, |s| s.get()).max(1.0)
            };
            match lane {
                None => {
                    if alive.iter().any(|&k| dist(ctx.world.transform[k].pos, entry) <= AT_ENTRY_M) {
                        let half = model.lane_width_m.get() / 2.0;
                        let lanes = &mut ctx.obstacles.list[o].lanes;
                        lanes.push(Lane { a: entry, b: entry, half, residual: 0.0, open: true, load: None });
                        lane = Some(lanes.len() - 1);
                    } else {
                        for &k in &alive {
                            if idle(ctx, k) {
                                route_to(ctx, k, entry, p.side);
                            }
                        }
                    }
                }
                Some(li) => {
                    let head = ctx.obstacles.list[o].lanes[li].b;
                    let stop = model.breach_suppression_stop.get();
                    let working = alive.iter().any(|&k| {
                        dist(ctx.world.transform[k].pos, head) <= AT_HEAD_M && ctx.world.suppression[k] < stop
                    });
                    let s = along(head) + if working { rate * dt } else { 0.0 };
                    let new_head = [entry[0] + dir[0] * s.min(total), entry[1] + dir[1] * s.min(total)];
                    ctx.obstacles.list[o].lanes[li].b = new_head;
                    ctx.obstacles.touch(o);
                    if s >= total {
                        return done(p, ctx, li);
                    }
                    // The squads follow the lane head, just behind it.
                    let behind = [new_head[0] - dir[0] * 2.0, new_head[1] - dir[1] * 2.0];
                    for &k in &alive {
                        if dist(ctx.world.transform[k].pos, behind) > 6.0 && idle(ctx, k) {
                            let from = ctx.world.transform[k].pos;
                            ctx.world.set_route(k, vec![from, behind], None, None, true, 3.0);
                        }
                    }
                }
            }
        }
        (None, true) => return fail(p, ctx),
    }
    if let PlatoonOrder::Breach { lane: l, .. } = &mut p.order {
        *l = lane;
    }
}

/// Take a laid bridge back up (TODO D13; FM 5-34 and FM 90-13 (1998) ch. 4: once the force is
/// across, the AVLB recovers its bridge from either bank and carries it to the next gap). The
/// bridge layer drives to the chosen end, waits until no vehicle is on the bridge, and works
/// `retrieve_s`; the lane then closes (it shrinks to its entry point, outside the band) and the
/// kit has its bridge again.
pub fn retrieve_step(p: &mut Platoon, ctx: &mut Ctx) {
    let PlatoonOrder::Retrieve { vehicle: k, end, started } = p.order.clone() else { return };
    let Some((o, li)) = ctx.obstacles.kits.get(&k).and_then(|s| s.laid) else {
        p.order = PlatoonOrder::None;
        return;
    };
    if !ctx.world.can_move(k) {
        p.order = PlatoonOrder::None;
        report(p, ctx, PlatoonReport::RetrieveStopped);
        return;
    }
    if dist(ctx.world.transform[k].pos, end) > AT_ENTRY_M {
        if idle(ctx, k) {
            route_to(ctx, k, end, p.side);
        }
        return;
    }
    ctx.world.halt(k);
    let lane = ctx.obstacles.list[o].lanes[li].clone();
    let occupied = (0..ctx.world.len()).any(|j| {
        j != k && ctx.world.alive(j) && ctx.world.vehicle[j].is_some() && lane.contains(ctx.world.transform[j].pos)
    });
    let Some(t0) = started else {
        if !occupied {
            p.order = PlatoonOrder::Retrieve { vehicle: k, end, started: Some(ctx.tick) };
        }
        return;
    };
    let kd = &ctx.obstacle_model.kits[ctx.obstacles.kits[&k].kit];
    let need = kd.retrieve_s.as_ref().or(kd.work_s.as_ref()).map_or(0.0, |s| s.get());
    if ((ctx.tick - t0) as f64 * DT) < need {
        return;
    }
    let l = &mut ctx.obstacles.list[o].lanes[li];
    l.b = l.a;
    l.open = true;
    ctx.obstacles.touch(o);
    if let Some(st) = ctx.obstacles.kits.get_mut(&k) {
        st.fired = st.fired.saturating_sub(1);
        st.laid = None;
    }
    p.order = PlatoonOrder::None;
    let at = ctx.obstacles.list[o].nearest(end);
    report(p, ctx, PlatoonReport::BridgeRetrieved { at });
}
