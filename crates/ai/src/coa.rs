//! Course-of-action choice for the commander AI (TODO F1; DESIGN.md §9.1): an HTN-style method
//! library of templated courses of action, each scored by a weighted utility over features read
//! from the side's picture and the terrain (FM 5-0 (2022) ch. 5: COA development, analysis and
//! comparison by weighted criteria). Pure functions; reads only `PerceivedWorld` and the ground.
//!
//! - Attack (FM 3-90 (2023) ch. 3, forms of manoeuvre): **frontal** along the axis; **envelopment**
//!   left or right, the assault coming in from a flank while a support-by-fire element fixes the
//!   enemy from the axis; **bypass**, the march passing known enemy positions short of the
//!   objective at a distance (FM 3-90 ch. 2, bypass criteria; ATP 3-20.15 ch. 3).
//! - Defend (FM 3-90 ch. 6, ATP 3-20.15 ch. 5): **forward slope** on the given battle position;
//!   **reverse slope**, back behind the crest so the far approach cannot see (or shell) the
//!   position and the enemy is met as he crosses the crest; **in depth**, the platoons split over
//!   the battle position and a rear position from the start.
//!
//! The weights are doctrine data (`DoctrinePack::coa`), tuned offline with `tanks-headless tune`
//! (TODO N7).

use sim_data::{BattlePosition, CoaDoctrine, DoctrinePack, ObjectiveDef};
use terrain::ground::Ground;
use terrain::los::sight;
use terrain::mobility::SPEED_QUANTUM;

use crate::picture::{ContactKind, PerceivedWorld, Vec2};

/// Sight heights for the scoring: a tank commander's eye and a hull top.
const EYE_M: f64 = 2.4;
const TARGET_M: f64 = 2.2;
/// A sight line through more canopy than this is taken as blocked.
const MIN_TRANSMITTANCE: f64 = 0.2;
/// Contacts older than this are not used to score (s).
const CONTACT_MEMORY_S: f64 = 900.0;
/// Planning speed assumed on cells the class cannot cross (m/s): a route across no-go ground is
/// very slow rather than impossible (the platoon's planner finds the way round).
const NO_GO_SPEED: f64 = 0.5;

fn dist(a: Vec2, b: Vec2) -> f64 {
    libm::hypot(a[0] - b[0], a[1] - b[1])
}

/// Unit vector of a compass bearing (rad; 0 = north = +y).
fn dir_vec(b: f64) -> Vec2 {
    [libm::sin(b), libm::cos(b)]
}

fn add(a: Vec2, v: Vec2, k: f64) -> Vec2 {
    [a[0] + v[0] * k, a[1] + v[1] * k]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AttackMethod {
    Frontal,
    EnvelopLeft,
    EnvelopRight,
    Bypass,
}

impl AttackMethod {
    pub fn label(self) -> &'static str {
        match self {
            AttackMethod::Frontal => "FRONTAL",
            AttackMethod::EnvelopLeft => "ENVELOPMENT LEFT",
            AttackMethod::EnvelopRight => "ENVELOPMENT RIGHT",
            AttackMethod::Bypass => "BYPASS",
        }
    }
}

/// Features of an attack course of action (see `sim_data::AttackWeights`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AttackFeatures {
    pub exposure: f64,
    pub time: f64,
    pub flank: f64,
    pub threat: f64,
    pub ratio: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AttackCoa {
    pub method: AttackMethod,
    /// March route of the assault element up to its assault position (pass-through waypoints).
    pub route: Vec<Vec2>,
    /// Bearing of the assault (compass rad, towards the objective).
    pub dir: f64,
    /// Centre of the assault position, `ap_m` short of the objective along `dir`.
    pub ap: Vec2,
    /// Support by fire (FM 3-90 ch. 3): position and facing, with the route to it.
    pub sbf: Option<(Vec2, f64)>,
    pub sbf_route: Vec<Vec2>,
    pub features: AttackFeatures,
    pub utility: f64,
}

/// What the attack scoring needs.
pub struct AttackInput<'a> {
    pub g: &'a Ground<'a>,
    pub pic: &'a PerceivedWorld,
    pub d: &'a DoctrinePack,
    pub coa: &'a CoaDoctrine,
    /// Centroid of the task now.
    pub lead: Vec2,
    /// Axis waypoints not yet reached.
    pub axis: &'a [Vec2],
    pub obj: &'a ObjectiveDef,
    pub platoons: usize,
    /// Own vehicles fit to fight in the task.
    pub own: usize,
    /// Mobility class for the going (a vehicle id of the task).
    pub class: Option<&'a str>,
}

/// Distance of the assault position from the objective centre (m).
pub fn assault_distance(d: &DoctrinePack) -> f64 {
    d.assault.as_ref().map_or(d.battle_distance_m.get(), |a| a.assault_position_m.get())
}

/// Known enemy (live, reported in the last `CONTACT_MEMORY_S`), vehicles and infantry.
fn known_enemy(pic: &PerceivedWorld) -> impl Iterator<Item = Vec2> + '_ {
    pic.live_contacts().filter(move |c| pic.time_s - c.last_report_s <= CONTACT_MEMORY_S).map(|c| c.pos)
}

/// ln(own / known enemy vehicles), clamped; 0 when nothing is known (parity assumed).
pub fn force_ratio(pic: &PerceivedWorld, own: usize) -> f64 {
    let enemy = pic
        .live_contacts()
        .filter(|c| pic.time_s - c.last_report_s <= CONTACT_MEMORY_S)
        .filter(|c| c.kind.is_none_or(|k| k == ContactKind::Vehicle))
        .count();
    if enemy == 0 || own == 0 {
        return 0.0;
    }
    libm::log(own as f64 / enemy as f64).clamp(-2.0, 2.0)
}

fn clamp_to_map(g: &Ground, p: Vec2) -> Vec2 {
    let m = &g.map.manifest;
    let margin = 100.0;
    [p[0].clamp(margin, m.width_m() - margin), p[1].clamp(margin, m.height_m() - margin)]
}

/// Points along a polyline every `step` m (both ends included).
fn sample(route: &[Vec2], step: f64) -> Vec<Vec2> {
    let mut out = Vec::new();
    for w in route.windows(2) {
        let l = dist(w[0], w[1]);
        let n = (l / step).ceil().max(1.0) as usize;
        for k in 0..n {
            let t = k as f64 / n as f64;
            out.push([w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t]);
        }
    }
    if let Some(&l) = route.last() {
        out.push(l);
    }
    out
}

/// Seen from any observer within `range` (terrain, buildings and canopy).
fn seen(g: &Ground, observers: &[Vec2], p: Vec2, range: f64) -> bool {
    observers.iter().any(|o| {
        dist(*o, p) <= range && {
            let s = sight(g, *o, EYE_M, p, &[TARGET_M]);
            s.any() && s.transmittance > MIN_TRANSMITTANCE
        }
    })
}

/// Estimated time to drive the route on the class's planning raster (s).
fn route_time(g: &Ground, class: Option<&str>, route: &[Vec2]) -> f64 {
    let layer = class.and_then(|c| g.map.mobility(c));
    let mut t = 0.0;
    for w in route.windows(2) {
        let l = dist(w[0], w[1]);
        let n = (l / 50.0).ceil().max(1.0) as usize;
        for k in 0..n {
            let f = (k as f64 + 0.5) / n as f64;
            let p = [w[0][0] + (w[1][0] - w[0][0]) * f, w[0][1] + (w[1][1] - w[0][1]) * f];
            let v = layer.map_or(8.0, |m| {
                let (i, j) = g.map.elevation.cell_of(p[0], p[1]);
                m.speed.get(i, j) as f64 * SPEED_QUANTUM
            });
            t += (l / n as f64) / v.max(NO_GO_SPEED);
        }
    }
    t
}

/// Where the defenders are, as far as the side knows: contacts on or near the objective, else
/// the objective itself (centre and four points at half its radius).
fn presumed_defenders(pic: &PerceivedWorld, obj: &ObjectiveDef) -> Vec<Vec2> {
    let near: Vec<Vec2> = known_enemy(pic).filter(|c| dist(*c, obj.centre) <= obj.radius_m + 1000.0).collect();
    if !near.is_empty() {
        return near;
    }
    let r = obj.radius_m * 0.5;
    let c = obj.centre;
    vec![c, [c[0] + r, c[1]], [c[0] - r, c[1]], [c[0], c[1] + r], [c[0], c[1] - r]]
}

/// The axis waypoints short of the assault position (the march part of the route).
fn march_part(axis: &[Vec2], obj: Vec2, ap_m: f64) -> Vec<Vec2> {
    axis.iter().copied().filter(|w| dist(*w, obj) > ap_m + 200.0).collect()
}

/// Every attack course of action that applies, scored, best first (ties in method order).
pub fn attack_options(inp: &AttackInput) -> Vec<AttackCoa> {
    let (g, obj, cd) = (inp.g, inp.obj, inp.coa);
    let w = &cd.attack;
    let ap_m = assault_distance(inp.d);
    let march = march_part(inp.axis, obj.centre, ap_m);
    let origin = march.last().copied().unwrap_or(inp.lead);
    let dir0 = crate::drive::bearing(origin, obj.centre);
    let back = dir0 + std::f64::consts::PI;
    let range = inp.d.engagement_range_m.get().max(2000.0);
    let defenders = presumed_defenders(inp.pic, obj);
    let threats: Vec<Vec2> = known_enemy(inp.pic).filter(|c| dist(*c, obj.centre) > obj.radius_m + 300.0).collect();
    let clearance = cd.bypass_clearance_m.get();
    let ratio = force_ratio(inp.pic, inp.own);
    let sbf = (inp.platoons as u32 >= cd.sbf_min_platoons).then(|| {
        let p = clamp_to_map(g, add(obj.centre, dir_vec(back), cd.sbf_distance_m.get()));
        (p, dir0)
    });
    let sbf_route = march.clone();

    // Candidate geometry: (method, march route, assault position).
    let mut cands: Vec<(AttackMethod, Vec<Vec2>, Vec2)> = Vec::new();
    let ap_front = clamp_to_map(g, add(obj.centre, dir_vec(back), ap_m));
    cands.push((AttackMethod::Frontal, march.clone(), ap_front));
    let theta = cd.envelop_angle_deg.get().to_radians();
    for (m, s) in [(AttackMethod::EnvelopLeft, 1.0), (AttackMethod::EnvelopRight, -1.0)] {
        let ap = clamp_to_map(g, add(obj.centre, dir_vec(back + s * theta), ap_m));
        // Swing wide: a release point half-way round, further out than the assault position.
        let out = (ap_m * 1.35).max(dist(origin, obj.centre).min(ap_m * 1.8));
        let release = clamp_to_map(g, add(obj.centre, dir_vec(back + s * theta * 0.5), out));
        let mut r: Vec<Vec2> = march.iter().copied().filter(|p| dist(*p, obj.centre) > out + 300.0).collect();
        r.push(release);
        cands.push((m, r, ap));
    }
    // Bypass only when there is something to pass.
    let full: Vec<Vec2> = std::iter::once(inp.lead).chain(march.iter().copied()).chain([ap_front]).collect();
    let near_route = |route: &[Vec2]| -> usize {
        let pts = sample(route, 100.0);
        threats.iter().filter(|t| pts.iter().any(|p| dist(*p, **t) < clearance)).count()
    };
    if near_route(&full) > 0 {
        let pts = sample(&full, 250.0);
        let pushed: Vec<Vec2> = pts
            .iter()
            .map(|p| {
                let mut q = *p;
                for t in &threats {
                    let d = dist(q, *t);
                    if d < clearance {
                        let away = if d < 1.0 {
                            dir_vec(dir0 + std::f64::consts::FRAC_PI_2)
                        } else {
                            [(q[0] - t[0]) / d, (q[1] - t[1]) / d]
                        };
                        q = add(*t, away, clearance);
                    }
                }
                clamp_to_map(g, q)
            })
            .collect();
        // Keep the march part (beyond the assault position), at most eight checkpoints.
        let body: Vec<Vec2> = pushed.into_iter().skip(1).filter(|p| dist(*p, obj.centre) > ap_m + 200.0).collect();
        let k = body.len().div_ceil(8).max(1);
        let mut r: Vec<Vec2> = body.iter().copied().step_by(k).collect();
        if let Some(&l) = body.last()
            && r.last() != Some(&l)
        {
            r.push(l);
        }
        cands.push((AttackMethod::Bypass, r, ap_front));
    }

    let mut t_front = None;
    let mut out = Vec::new();
    for (method, route, ap) in cands {
        let path: Vec<Vec2> = std::iter::once(inp.lead).chain(route.iter().copied()).chain([ap, obj.centre]).collect();
        let t = route_time(g, inp.class, &path);
        let t0 = *t_front.get_or_insert(t);
        // Exposure on the final approach: the last leg of the march and the assault.
        let tail: Vec<Vec2> = path[path.len().saturating_sub(3)..].to_vec();
        let pts = sample(&tail, 150.0);
        let exposure = if pts.is_empty() {
            0.0
        } else {
            pts.iter().filter(|p| seen(g, &defenders, **p, range)).count() as f64 / pts.len() as f64
        };
        let dir = crate::drive::bearing(ap, obj.centre);
        let f = AttackFeatures {
            exposure,
            time: (t / t0.max(1.0)) - 1.0,
            flank: libm::fabs(libm::sin(dir - dir0)),
            threat: near_route(&path[..path.len() - 1]) as f64,
            ratio,
        };
        let prior = match method {
            AttackMethod::Frontal => w.frontal.get(),
            AttackMethod::EnvelopLeft | AttackMethod::EnvelopRight => w.envelop.get(),
            AttackMethod::Bypass => w.bypass.get(),
        };
        let mut u = prior
            + w.exposure.get() * f.exposure
            + w.time.get() * f.time
            + w.flank.get() * f.flank
            + w.threat.get() * f.threat;
        if method == AttackMethod::Frontal {
            u += w.ratio.get() * f.ratio;
        }
        let (sbf, sbf_route) = match method {
            // A bypass passes the enemy by: no element is left to fix him.
            AttackMethod::Bypass => (None, Vec::new()),
            _ => (sbf, sbf_route.clone()),
        };
        out.push(AttackCoa { method, route, dir, ap, sbf, sbf_route, features: f, utility: u });
    }
    out.sort_by(|a, b| b.utility.total_cmp(&a.utility).then(a.method.cmp(&b.method)));
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DefendMethod {
    Forward,
    ReverseSlope,
    InDepth,
}

impl DefendMethod {
    pub fn label(self) -> &'static str {
        match self {
            DefendMethod::Forward => "FORWARD SLOPE",
            DefendMethod::ReverseSlope => "REVERSE SLOPE",
            DefendMethod::InDepth => "IN DEPTH",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DefendFeatures {
    pub far_view: f64,
    pub near_view: f64,
    pub exposure: f64,
    pub outnumbered: f64,
    /// Share of the side's own obstacles in front of the position that it sees (TODO D10).
    pub obstacle_view: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DefendCoa {
    pub method: DefendMethod,
    pub primary: BattlePosition,
    /// In depth: the rear position some of the platoons take from the start.
    pub depth: Option<BattlePosition>,
    pub features: DefendFeatures,
    pub utility: f64,
}

pub struct DefendInput<'a> {
    pub g: &'a Ground<'a>,
    pub pic: &'a PerceivedWorld,
    pub coa: &'a CoaDoctrine,
    pub bp: &'a BattlePosition,
    pub alternates: &'a [BattlePosition],
    pub platoons: usize,
    pub own: usize,
}

/// Share of the points seen from `from`.
fn view(g: &Ground, from: Vec2, pts: &[Vec2]) -> f64 {
    if pts.is_empty() {
        return 0.0;
    }
    pts.iter()
        .filter(|p| {
            let s = sight(g, from, EYE_M, **p, &[TARGET_M]);
            s.any() && s.transmittance > MIN_TRANSMITTANCE
        })
        .count() as f64
        / pts.len() as f64
}

/// A fan of points `ranges` out from `c` towards `facing`, `lateral` m to either side.
fn fan(g: &Ground, c: Vec2, facing: f64, ranges: &[f64], lateral: f64) -> Vec<Vec2> {
    let (f, side) = (dir_vec(facing), dir_vec(facing + std::f64::consts::FRAC_PI_2));
    let mut out = Vec::new();
    for &r in ranges {
        for k in [-1.0, -0.5, 0.0, 0.5, 1.0] {
            out.push(clamp_to_map(g, add(add(c, f, r), side, k * lateral)));
        }
    }
    out
}

/// The enemy's long-range threat to a position that sees far (0..1): his artillery bursts the
/// side has seen near its own units in the last ten minutes, and his superiority.
pub fn long_range_threat(pic: &PerceivedWorld, ratio: f64) -> f64 {
    let own: Vec<Vec2> = pic.own.iter().map(|u| u.pos).collect();
    let bursts = pic
        .impacts
        .iter()
        .filter(|i| !i.smoke && pic.time_s - i.time_s <= 600.0)
        .filter(|i| own.iter().any(|p| dist(*p, i.pos) < 400.0))
        .count();
    (bursts as f64 / 12.0 + (-ratio).max(0.0) / 2.0).clamp(0.0, 1.0)
}

/// Points along the side's own blocking obstacles in front of a position (within 3 km and
/// ahead of it), every 100 m: what its fire must cover (FM 90-7 (1994) ch. 1, obstacles are
/// covered by observed fire).
fn own_obstacle_points(pic: &PerceivedWorld, c: Vec2, facing: f64) -> Vec<Vec2> {
    let f = dir_vec(facing);
    let mut out = Vec::new();
    for o in pic.obstacles.iter().filter(|o| o.own && o.blocks) {
        for w in o.points.windows(2) {
            let n = (dist(w[0], w[1]) / 100.0).ceil().max(1.0) as usize;
            for k in 0..=n {
                let t = k as f64 / n as f64;
                let p = [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t];
                let ahead = (p[0] - c[0]) * f[0] + (p[1] - c[1]) * f[1];
                if ahead > 0.0 && dist(p, c) <= 3000.0 {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// Every defence course of action that applies, scored, best first.
pub fn defend_options(inp: &DefendInput) -> Vec<DefendCoa> {
    let (g, bp, cd) = (inp.g, inp.bp, inp.coa);
    let w = &cd.defend;
    let facing = bp.facing_deg.to_radians();
    let ratio = force_ratio(inp.pic, inp.own);
    let threat = long_range_threat(inp.pic, ratio);
    let far_pts = fan(g, bp.centre, facing, &[1500.0, 2250.0, 3000.0], 600.0);
    let obst_pts = own_obstacle_points(inp.pic, bp.centre, facing);
    let feats = |p: Vec2| -> DefendFeatures {
        let far = view(g, p, &far_pts);
        let near = view(g, p, &fan(g, p, facing, &[300.0, 550.0, 800.0], 300.0));
        DefendFeatures {
            far_view: far,
            near_view: near,
            exposure: far * threat,
            outnumbered: (-ratio).max(0.0),
            obstacle_view: view(g, p, &obst_pts),
        }
    };
    let w_obst = w.obstacle_view.as_ref().map_or(0.0, |s| s.get());
    let score = |prior: f64, f: &DefendFeatures, deep: bool| {
        prior
            + w.far_view.get() * f.far_view
            + w.near_view.get() * f.near_view
            + w.exposure.get() * f.exposure
            + w_obst * f.obstacle_view
            + if deep { w.outnumbered.get() * f.outnumbered } else { 0.0 }
    };
    let mut out = Vec::new();
    let fwd = feats(bp.centre);
    out.push(DefendCoa {
        method: DefendMethod::Forward,
        primary: bp.clone(),
        depth: None,
        features: fwd,
        utility: score(w.forward.get(), &fwd, false),
    });
    // Reverse slope: the candidate behind the crest that sees the near side best while hidden
    // from the far approach.
    let back = dir_vec(facing + std::f64::consts::PI);
    let mut best: Option<(Vec2, DefendFeatures, f64)> = None;
    let mut k = 150.0;
    while k <= cd.reverse_slope_max_m.get() {
        let c = clamp_to_map(g, add(bp.centre, back, k));
        let f = feats(c);
        let gain = f.near_view - f.far_view;
        if f.near_view >= 0.25 && f.far_view <= fwd.far_view - 0.2 && best.as_ref().is_none_or(|b| gain > b.2) {
            best = Some((c, f, gain));
        }
        k += 150.0;
    }
    if let Some((c, f, _)) = best {
        out.push(DefendCoa {
            method: DefendMethod::ReverseSlope,
            primary: BattlePosition { centre: c, ..bp.clone() },
            depth: None,
            features: f,
            utility: score(w.reverse_slope.get(), &f, true),
        });
    }
    if inp.platoons >= 2 {
        let rear = inp.alternates.first().cloned().unwrap_or_else(|| BattlePosition {
            centre: clamp_to_map(g, add(bp.centre, back, cd.depth_m.get())),
            ..bp.clone()
        });
        let fr = feats(rear.centre);
        let f = DefendFeatures {
            far_view: (fwd.far_view + fr.far_view) / 2.0,
            near_view: (fwd.near_view + fr.near_view) / 2.0,
            exposure: (fwd.exposure + fr.exposure) / 2.0,
            outnumbered: fwd.outnumbered,
            obstacle_view: (fwd.obstacle_view + fr.obstacle_view) / 2.0,
        };
        out.push(DefendCoa {
            method: DefendMethod::InDepth,
            primary: bp.clone(),
            depth: Some(rear),
            features: f,
            utility: score(w.in_depth.get(), &f, true),
        });
    }
    out.sort_by(|a, b| b.utility.total_cmp(&a.utility).then(a.method.cmp(&b.method)));
    out
}

/// The frontal course of action without scoring (a doctrine pack without a `coa` block): the
/// axis as given, no support-by-fire element.
pub fn frontal(d: &DoctrinePack, lead: Vec2, axis: &[Vec2], obj: &ObjectiveDef) -> AttackCoa {
    let ap_m = assault_distance(d);
    let route = march_part(axis, obj.centre, ap_m);
    let origin = route.last().copied().unwrap_or(lead);
    let dir = crate::drive::bearing(origin, obj.centre);
    let ap = add(obj.centre, dir_vec(dir + std::f64::consts::PI), ap_m);
    AttackCoa {
        method: AttackMethod::Frontal,
        route,
        dir,
        ap,
        sbf: None,
        sbf_route: Vec::new(),
        features: AttackFeatures::default(),
        utility: 0.0,
    }
}
