//! Platoons: membership, order state and the platoon view. Behaviour is in `platoon_ai.rs`.

use ai::picture::{
    AmbushReaction, BuiltUp, ContactReaction, ObstacleReaction, PlatoonId, PlatoonView, ShiftFire, SideId,
};
use ai::position::Candidate;
use sim_data::{Formation, Technique};

use crate::Vec2;
use crate::command::PositionKind;
use crate::world::World;

#[derive(Debug, Clone, PartialEq)]
pub enum PlatoonOrder {
    None,
    /// Formation move along a planned route through checkpoints `via`. `checkpoints` = arc
    /// length of each checkpoint on `route`; `progress` = arc length reached by each section's
    /// virtual leader; `active` = bounding section.
    Move {
        destination: Vec2,
        via: Vec<Vec2>,
        checkpoints: Vec<f64>,
        route: Vec<Vec2>,
        progress: [f64; 2],
        active: usize,
    },
    Occupy {
        centre: Vec2,
        radius: f64,
        facing: f64,
        kind: PositionKind,
        assigned: bool,
        reported: bool,
    },
    /// React to contact: halted, fighting from current positions.
    Contact,
    /// Service-station resupply at supply point `point` (index into the sim's points); members
    /// wait in a holding line on the `approach` bearing (compass rad from the point) until a
    /// station is free. One `ServiceState` per member, in platoon order.
    Resupply {
        point: usize,
        approach: f64,
        members: Vec<crate::logistics::ServiceState>,
        /// The first vehicle has been served: the AT SUPPLY POINT report is out (not hashed:
        /// it only gates that report).
        arrived: bool,
    },
    /// Tailgate resupply by the supply trucks of platoon `trucks`: the platoon holds in its
    /// positions. One `ServiceState` per member (stage for the picture; `done`, `short`).
    Tailgate {
        trucks: PlatoonId,
        members: Vec<crate::logistics::ServiceState>,
        /// The position order to go back to when the trucks leave.
        after: Option<Box<PlatoonOrder>>,
    },
    /// Supply trucks serving platoon `to` (plan M8C-TAILGATE-TRUCKS §3). `targets` = its members'
    /// world indices in platoon order; `release` = gathering point behind it; `home` = where each
    /// truck started. One `TruckJob` per member of this platoon.
    Deliver {
        to: PlatoonId,
        targets: Vec<usize>,
        release: Vec2,
        home: Vec<Vec2>,
        phase: DeliverPhase,
        jobs: Vec<TruckJob>,
    },
    /// Breaching obstacle `obstacle` (M8d; FM 3-34.2 (2000) SOSRA, FM 20-32 (1998) ch. 10): a
    /// lane from `entry` to `exit` across it, cut by `breacher` (a vehicle with a plough or
    /// roller) or by the platoon's engineer squads; then the move to `resume` (destination,
    /// checkpoints ahead) goes on through the lane.
    Breach {
        obstacle: usize,
        entry: Vec2,
        exit: Vec2,
        breacher: Option<usize>,
        engineers: Vec<usize>,
        /// Index of the lane in the obstacle's lanes, once cutting has begun.
        lane: Option<usize>,
        resume: (Vec2, Vec<Vec2>),
    },
    /// Engineers building an obstacle of `kind` (index) along `a`-`b`, from the side `toward`
    /// points away from; `done_s` of `need_s` of work done (TODO D9).
    Build {
        kind: usize,
        a: Vec2,
        b: Vec2,
        toward: Vec2,
        done_s: f64,
        need_s: f64,
    },
    /// Bridge layer `vehicle` taking its laid bridge back up from `end` (TODO D13); `started` =
    /// tick the work began at that end.
    Retrieve {
        vehicle: usize,
        end: Vec2,
        started: Option<u64>,
    },
    /// Recovery vehicles recovering the immobilised vehicles of platoon `from` (plan
    /// M8C-RECOVERY §3). `targets` = its members' world indices in platoon order; `home` = the
    /// collection point; one `RecoveryJob` per member of this platoon; `recovered` so far.
    Recover {
        from: PlatoonId,
        targets: Vec<usize>,
        home: Vec2,
        jobs: Vec<crate::recovery::RecoveryJob>,
        recovered: u8,
    },
}

/// Stage of a tailgate resupply run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliverPhase {
    /// Driving to the release point.
    Gather,
    /// Going from vehicle to vehicle.
    Serve,
    /// Driving back home (`withdraw`: under fire, to the release point instead).
    Return { withdraw: bool },
}

/// One truck's work in a tailgate run.
#[derive(Debug, Clone, PartialEq)]
pub struct TruckJob {
    /// Index into `targets` of the vehicle it is serving.
    pub serving: Option<usize>,
    /// Parked behind that vehicle and handing over.
    pub at_vehicle: bool,
    /// Transfer credit and last route goal.
    pub st: crate::logistics::ServiceState,
    /// Indices into `targets` of the vehicles this truck has finished with.
    pub finished: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct Platoon {
    pub id: PlatoonId,
    pub side: SideId,
    pub callsign: String,
    /// World indices in platoon order (1 = leader).
    pub members: Vec<usize>,
    pub formation: Formation,
    pub technique: Technique,
    /// March speed limit (m/s) set by the last move or speed order; None = formation speed.
    pub speed_limit: Option<f64>,
    pub order: PlatoonOrder,
    /// Formation heading (compass rad).
    pub heading: f64,
    /// Tick slot routes were last re-planned.
    pub replanned: u64,
    pub contact_reported: bool,
    /// Last slot point each member was routed to.
    pub slot_targets: Vec<Vec2>,
    /// Battle-position assignment: (member world index, chosen position).
    pub bp: Vec<(usize, Candidate)>,
    /// Move to resume after a contact drill: (destination, checkpoints not yet passed, technique).
    pub resume: Option<(Vec2, Vec<Vec2>, Technique)>,
    /// Order interrupted by a HALT, continued by RESUME. Any new order discards it.
    pub held: Option<PlatoonOrder>,
    pub quiet_since: u64,
    /// The contact drill does not trigger on sighting alone before this tick (set when a drill
    /// ends quiet, so a visible but silent enemy does not stop the platoon again at once).
    pub drill_off_until: u64,
    pub last_strength: u8,
    /// Tick of the last "react to indirect fire" report.
    pub last_indirect: Option<u64>,
    /// Breaking contact: the react-to-contact halt is suppressed until the move ends.
    pub withdraw: bool,
    /// Checkpoint plan being executed (DESIGN.md §8.3).
    pub plan: Option<crate::plan::PlanState>,
    /// Step ids passed by the plan that last ran to its end.
    pub finished: Vec<u16>,
    pub contact_reaction: ContactReaction,
    pub ambush_reaction: AmbushReaction,
    pub obstacle_reaction: ObstacleReaction,
    /// Tick the platoon last met an obstacle on its route (OBSTACLE branch condition).
    pub obstacle_tick: Option<u64>,
    /// What it does under air attack, and when it was last attacked from the air (plan
    /// AIR-SUPPORT §5).
    pub air_reaction: ai::picture::AirReaction,
    pub air_attack_tick: Option<u64>,
    /// Smoke on leaving a set battle position under fire (M12).
    pub displace_smoke: ai::picture::DisplaceSmoke,
    /// Halted at obstacle `n` (index in the sim's obstacles): the held move goes on by itself
    /// once a lane through it is open.
    pub wait_lane: Option<usize>,
    pub built_up: BuiltUp,
    pub shift_fire: ShiftFire,
    /// Rockets or missiles last fired at a member from inside the doctrine's close-ambush range:
    /// (tick, launch point). The crew sees the launch at that range.
    pub ambush: Option<(u64, Vec2)>,
    /// Tick of the ambush the drill last reacted to.
    pub ambush_handled: u64,
    /// Driving through an ambush, or leaving on a plan branch: the contact drill does not halt
    /// the platoon before this tick.
    pub drive_through_until: u64,
    /// Orders to carry out in turn once the current task is finished.
    pub queue: Vec<crate::command::Command>,
    /// Every member is a squad (a dismount platoon, plan M8B-INFANTRY §6).
    pub dismount: bool,
    /// The carrier platoon a dismount platoon belongs to (`1-D` belongs to `1`).
    pub carrier_platoon: Option<PlatoonId>,
    /// Chance a transmission on its net fails now (M8e jamming), and whether it has reported
    /// the jamming.
    pub jam_p: f64,
    pub jam_reported: bool,
}

impl PlatoonOrder {
    /// A fresh formation move (planned on the next platoon tick).
    pub fn new_move(destination: Vec2, via: Vec<Vec2>) -> Self {
        PlatoonOrder::Move {
            destination,
            via,
            checkpoints: Vec::new(),
            route: Vec::new(),
            progress: [0.0, 0.0],
            active: 0,
        }
    }

    /// Destination and the checkpoints not yet passed by the lead section.
    pub fn move_ahead(&self) -> Option<(Vec2, Vec<Vec2>)> {
        let PlatoonOrder::Move { destination, via, checkpoints, progress, .. } = self else { return None };
        let ahead = if checkpoints.len() == via.len() {
            via.iter().zip(checkpoints).filter(|(_, s)| **s > progress[0]).map(|(v, _)| *v).collect()
        } else {
            via.clone() // not planned yet
        };
        Some((*destination, ahead))
    }

    /// Remaining route of the virtual leader and the waypoints still ahead (checkpoints, then
    /// the destination) for display.
    fn route_view(&self) -> (Vec<Vec2>, Vec<Vec2>) {
        let PlatoonOrder::Move { destination, via, checkpoints, route, progress, .. } = self else {
            return (Vec::new(), Vec::new());
        };
        let s = progress[0].min(progress[1]);
        let mut wp: Vec<Vec2> = via.iter().zip(checkpoints).filter(|(_, c)| **c > s).map(|(v, _)| *v).collect();
        if checkpoints.len() != via.len() {
            wp = via.clone(); // not planned yet
        }
        wp.push(*destination);
        let r = if route.is_empty() { Vec::new() } else { ai::formation::remaining(route, s) };
        (r, wp)
    }
}

impl Platoon {
    /// A posture order given while a plan runs also rewrites the leg in progress.
    pub fn rewrite_leg(&mut self, set: impl Fn(&mut ai::picture::LegSettings)) {
        if let Some(st) = self.plan.as_mut() {
            st.rewrite_leg(set);
        }
    }

    /// HALT (ATP 3-20.15 ch. 3, a halt during movement): stop in place but keep the interrupted
    /// order, so RESUME continues it from where the platoon stopped. Halting again keeps the
    /// order already held.
    pub fn halt(&mut self) {
        let held = match &self.order {
            // Kept as is: the route and the sections' progress along it are still valid.
            PlatoonOrder::Move { .. } => Some(self.order.clone()),
            // Not yet set: positions are chosen again on resume.
            PlatoonOrder::Occupy { centre, radius, facing, kind, reported: false, .. } => Some(PlatoonOrder::Occupy {
                centre: *centre,
                radius: *radius,
                facing: *facing,
                kind: *kind,
                assigned: false,
                reported: false,
            }),
            PlatoonOrder::Contact => self.resume.take().map(|(d, via, t)| {
                self.technique = t;
                PlatoonOrder::new_move(d, via)
            }),
            _ => None,
        };
        if held.is_some() {
            self.held = held;
        }
        self.order = PlatoonOrder::None;
        self.withdraw = false;
    }

    pub fn alive_members(&self, w: &World) -> Vec<usize> {
        self.members.iter().copied().filter(|&k| w.alive(k)).collect()
    }

    /// `support_radius_m`: the side's built-up doctrine (`unsupported`).
    pub fn view(&self, w: &World, support_radius_m: f64) -> PlatoonView {
        let task = match &self.order {
            PlatoonOrder::None | PlatoonOrder::Occupy { .. } if matches!(&self.plan, Some(st) if matches!(st.phase, crate::plan::Phase::Waiting { .. })) =>
            {
                format!("WAITING AT CP {}", self.plan.as_ref().map_or(0, |st| st.cursor + 1))
            }
            PlatoonOrder::None => match &self.held {
                Some(PlatoonOrder::Move { .. }) if self.wait_lane.is_some() => "HALTED AT OBSTACLE".to_owned(),
                Some(PlatoonOrder::Move { .. }) => "HALTED, ROUTE HELD".to_owned(),
                Some(_) => "HALTED, BP ORDER HELD".to_owned(),
                None => "HALTED".to_owned(),
            },
            PlatoonOrder::Move { .. } => match &self.plan {
                Some(st) => format!("PLAN CP {}/{}", st.cursor + 1, st.plan.steps.len()),
                None => "MOVING".to_owned(),
            },
            PlatoonOrder::Occupy { reported: true, .. } => "SET IN BATTLE POSITION".to_owned(),
            PlatoonOrder::Occupy { .. } => "OCCUPYING BATTLE POSITION".to_owned(),
            PlatoonOrder::Contact => "IN CONTACT".to_owned(),
            PlatoonOrder::Breach { lane: None, .. } => "MOVING TO BREACH".to_owned(),
            PlatoonOrder::Breach { .. } => "BREACHING".to_owned(),
            PlatoonOrder::Retrieve { started: None, .. } => "MOVING TO BRIDGE".to_owned(),
            PlatoonOrder::Retrieve { .. } => "RETRIEVING BRIDGE".to_owned(),
            PlatoonOrder::Build { done_s, need_s, .. } => {
                format!("BUILDING OBSTACLE {:.0} %", 100.0 * done_s / need_s.max(1.0))
            }
            PlatoonOrder::Resupply { members, .. } | PlatoonOrder::Tailgate { members, .. } => {
                format!("RESUPPLY {}/{}", members.iter().filter(|m| m.done).count(), members.len())
            }
            PlatoonOrder::Deliver { phase, .. } => match phase {
                DeliverPhase::Gather => "TO RELEASE POINT".to_owned(),
                DeliverPhase::Serve => "RESUPPLYING".to_owned(),
                DeliverPhase::Return { withdraw: false } => "RETURNING".to_owned(),
                DeliverPhase::Return { withdraw: true } => "WITHDRAWING".to_owned(),
            },
            PlatoonOrder::Recover { jobs, .. } => {
                use crate::recovery::RecoveryStep;
                if jobs.iter().any(|j| matches!(j.step, RecoveryStep::Towing | RecoveryStep::Unhooking)) {
                    "RECOVERING, TOWING".to_owned()
                } else if jobs.iter().any(|j| j.target.is_some()) {
                    "RECOVERING".to_owned()
                } else {
                    "RECOVERY, RETURNING".to_owned()
                }
            }
        };
        let (route, waypoints) = match (&self.order, &self.held) {
            (PlatoonOrder::Move { .. }, _) => self.order.route_view(),
            (PlatoonOrder::Contact, _) => match &self.resume {
                Some((d, via, _)) => (Vec::new(), via.iter().copied().chain(std::iter::once(*d)).collect()),
                None => (Vec::new(), Vec::new()),
            },
            (PlatoonOrder::None, Some(h)) => h.route_view(),
            _ => (Vec::new(), Vec::new()),
        };
        PlatoonView {
            plan_done: self.finished.clone(),
            route,
            waypoints,
            id: self.id,
            callsign: self.callsign.clone(),
            members: self.members.iter().map(|&k| w.id[k]).collect(),
            formation: self.formation,
            technique: self.technique,
            task,
            held: self.held.is_some(),
            speed_limit: self.speed_limit,
            plan: self.plan.as_ref().map(|s| s.view()),
            contact_reaction: self.contact_reaction,
            ambush_reaction: self.ambush_reaction,
            obstacle_reaction: self.obstacle_reaction,
            obstacle_tick: self.obstacle_tick,
            air_reaction: self.air_reaction,
            displace_smoke: self.displace_smoke,
            air_attack_tick: self.air_attack_tick,
            built_up: self.built_up,
            unsupported: crate::platoon_ai::unsupported(self, w, support_radius_m),
            shift_fire: self.shift_fire,
            ambushed_tick: (self.ambush_handled > 0).then_some(self.ambush_handled),
            queued: self.queue.len() as u8,
            resupply_at: match &self.order {
                PlatoonOrder::Resupply { point, .. } => Some(*point as u32),
                _ => None,
            },
            resupply_by: match &self.order {
                PlatoonOrder::Tailgate { trucks, .. } => Some(*trucks),
                _ => None,
            },
            idle: self.is_idle(w),
            jammed: self.jam_reported,
        }
    }

    /// Nothing left to do: no move, no battle position being occupied, no plan, not halted with
    /// an order held, and every vehicle has finished its own order.
    pub fn is_idle(&self, w: &World) -> bool {
        let done = match &self.order {
            PlatoonOrder::None => true,
            PlatoonOrder::Occupy { reported, .. } => *reported,
            _ => false,
        };
        done && self.held.is_none()
            && self.plan.is_none()
            && self
                .members
                .iter()
                .filter(|&&k| w.can_move(k))
                .all(|&k| w.ai[k].as_ref().is_none_or(|a| a.order == crate::world::Order::Idle))
    }
}

/// Set whether the platoon's crews shift off a target their rounds do not hurt.
pub fn set_shift_fire(p: &mut Platoon, world: &mut crate::world::World, f: ShiftFire) {
    p.shift_fire = f;
    for &k in &p.members {
        if let Some(g) = world.gun[k].as_mut() {
            g.stay_on_target = f == ShiftFire::Stay;
        }
    }
}
