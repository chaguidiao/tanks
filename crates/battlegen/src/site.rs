//! Where a generated battle is fought: the objective and the axis (plan §2.1 steps 1–2).
//!
//! Everything is relative to the player: `toward_enemy` points from the player's side of the
//! objective to the enemy's. Choices are scored on the baked map and broken by the seeded
//! stream, so the same map and seed always give the same site.

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::Rng;
use terrain::bake::BakedMap;
use terrain::path::Pathfinder;
use terrain::{Grid, Vec2};

/// Land cover ids of roads and tracks (`data/terrain/landcover.ron`).
const ROAD_COVER: [u8; 2] = [9, 10];
/// Keep zones this far inside the map edge (m).
pub const EDGE_M: f64 = 450.0;
/// Planning speed below which a cell is not a place to stand (0.1 m/s units: 2 m/s).
pub const MIN_SPEED: u8 = 20;
/// Shortest distance from the objective to either zone on a small map (m): beyond the reach
/// of the infantry anti-tank weapons and most first-round tank fire, so the battle still opens
/// with an approach.
pub const MIN_STAND_OFF_M: f64 = 1200.0;

#[derive(Debug, Clone)]
pub struct Site {
    pub objective: Vec2,
    pub radius_m: f64,
    /// Unit vector from the player's approach to the enemy's.
    pub toward_enemy: Vec2,
    /// Where the player's force starts (its zone centre).
    pub player_zone: Vec2,
    pub enemy_zone: Vec2,
    /// Route of whoever moves onto the objective: the player's (attack, meeting, recon in
    /// force) and the enemy's (defend, meeting), from its zone to the objective.
    pub player_route: Option<Vec<Vec2>>,
    pub enemy_route: Option<Vec<Vec2>>,
}

pub fn unit01(rng: &mut ChaCha8Rng) -> f64 {
    (rng.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
}

pub fn add(a: Vec2, b: Vec2, k: f64) -> Vec2 {
    [a[0] + b[0] * k, a[1] + b[1] * k]
}

pub fn dist(a: Vec2, b: Vec2) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// Compass bearing (deg, clockwise from north) from `a` to `b`.
pub fn bearing_deg(a: Vec2, b: Vec2) -> f64 {
    (b[0] - a[0]).atan2(b[1] - a[1]).to_degrees().rem_euclid(360.0)
}

pub fn size_m(map: &BakedMap) -> f64 {
    map.elevation.width_m().min(map.elevation.height_m())
}

fn inside(map: &BakedMap, p: Vec2, margin: f64) -> bool {
    let (w, h) = (map.elevation.width_m(), map.elevation.height_m());
    p[0] >= margin && p[1] >= margin && p[0] <= w - margin && p[1] <= h - margin
}

/// Can a vehicle stand here: passable, dry and outside buildings?
pub fn standable(map: &BakedMap, speed: &Grid<u8>, p: Vec2) -> bool {
    if !inside(map, p, 30.0) {
        return false;
    }
    let (i, j) = map.elevation.cell_of(p[0], p[1]);
    speed.get(i, j) >= MIN_SPEED && map.water_depth.get(i, j) <= 0.0 && map.building_id.get(i, j) == 0
}

/// Share of standable points on a 5 × 5 sample within `r` of `c`.
fn open_share(map: &BakedMap, speed: &Grid<u8>, c: Vec2, r: f64) -> f64 {
    let mut n = 0;
    for a in -2..=2 {
        for b in -2..=2 {
            n += usize::from(standable(map, speed, [c[0] + a as f64 * r / 2.0, c[1] + b as f64 * r / 2.0]));
        }
    }
    n as f64 / 25.0
}

/// A zone is usable when it lies inside the map and most of it is open ground.
fn zone_ok(map: &BakedMap, speed: &Grid<u8>, c: Vec2) -> bool {
    inside(map, c, EDGE_M) && open_share(map, speed, c, 300.0) >= 0.6
}

/// Objective score: settlement, roads and prominence (key terrain, FM 3-90: terrain whose
/// seizure gives a marked advantage), plus a seeded share so maps give more than one battle.
fn objective_score(map: &BakedMap, p: Vec2, jitter: f64) -> Option<f64> {
    let (i, j) = map.elevation.cell_of(p[0], p[1]);
    if map.water_depth.get(i, j) > 0.0 {
        return None;
    }
    let near = |c: [f32; 2], r: f64| dist([c[0] as f64, c[1] as f64], p) <= r;
    let buildings = map.buildings.iter().filter(|b| near(b.centroid, 350.0)).count() as f64;
    let mut road = 0usize;
    let cell = map.elevation.cell;
    let steps = (150.0 / cell).ceil() as i64;
    let stride = (steps / 6).max(1);
    let mut samples = 0usize;
    for a in (-steps..=steps).step_by(stride as usize) {
        for b in (-steps..=steps).step_by(stride as usize) {
            let (x, y) = (p[0] + a as f64 * cell, p[1] + b as f64 * cell);
            let (ci, cj) = map.elevation.cell_of(x, y);
            samples += 1;
            road += usize::from(ROAD_COVER.contains(&map.landcover.get(ci, cj)));
        }
    }
    let h = map.elevation.height(p[0], p[1]);
    let ring: f64 = (0..8)
        .map(|k| {
            let a = k as f64 * std::f64::consts::TAU / 8.0;
            map.elevation.height(p[0] + 600.0 * a.cos(), p[1] + 600.0 * a.sin())
        })
        .sum::<f64>()
        / 8.0;
    let settle = (buildings / 20.0).min(1.0);
    let roads = (road as f64 / samples.max(1) as f64 * 4.0).min(1.0);
    let prominence = ((h - ring) / 30.0).clamp(0.0, 1.0);
    Some(settle + 0.6 * roads + 0.8 * prominence + 0.4 * jitter)
}

/// Pick the objective and axis. `stand_off` is the distance from the objective to the
/// approaching zones (m). `player_moves` / `enemy_moves`: which sides need a route onto the
/// objective (checked with that side's planning raster).
#[allow(clippy::too_many_arguments)]
pub fn choose(
    map: &BakedMap,
    player_speed: &Grid<u8>,
    enemy_speed: &Grid<u8>,
    player_moves: bool,
    enemy_moves: bool,
    stand_off: f64,
    rng: &mut ChaCha8Rng,
) -> Result<Site, String> {
    let size = size_m(map);
    let c = [map.elevation.width_m() / 2.0, map.elevation.height_m() / 2.0];
    // Candidates within the middle of the map on a 200 m lattice.
    let reach = (size * 0.18).min(1500.0);
    let mut cands: Vec<(f64, Vec2)> = Vec::new();
    let n = (reach / 200.0) as i64;
    for a in -n..=n {
        for b in -n..=n {
            let p = [c[0] + a as f64 * 200.0, c[1] + b as f64 * 200.0];
            if dist(p, c) > reach {
                continue;
            }
            let jitter = unit01(rng);
            if let Some(s) = objective_score(map, p, jitter) {
                cands.push((s, p));
            }
        }
    }
    // Best first; ties by position, so the order never depends on float noise in the sort.
    cands.sort_by(|x, y| y.0.total_cmp(&x.0).then(x.1[0].total_cmp(&y.1[0])).then(x.1[1].total_cmp(&y.1[1])));
    let first_dir = (rng.next_u64() % 8) as usize;
    let mut pf = Pathfinder::new();
    let cell = map.elevation.cell;
    let try_axis = |obj: Vec2, u: Vec2, d: f64, pf: &mut Pathfinder| -> Option<Site> {
        let pz = add(obj, u, -d);
        let ez = add(obj, u, d);
        if !zone_ok(map, player_speed, pz) || !zone_ok(map, enemy_speed, ez) {
            return None;
        }
        let player_route = if player_moves { Some(pf.find(player_speed, cell, pz, obj)?) } else { None };
        let enemy_route = if enemy_moves { Some(pf.find(enemy_speed, cell, ez, obj)?) } else { None };
        Some(Site {
            objective: obj,
            radius_m: 300.0,
            toward_enemy: u,
            player_zone: pz,
            enemy_zone: ez,
            player_route,
            enemy_route,
        })
    };
    let dir = |k: usize| {
        let a = ((first_dir + k) % 8) as f64 * std::f64::consts::TAU / 8.0;
        [a.sin(), a.cos()]
    };
    for shrink in [1.0, 0.85, 0.7] {
        let d = stand_off * shrink;
        for &(_, obj) in cands.iter().take(6) {
            for k in 0..8 {
                if let Some(site) = try_axis(obj, dir(k), d, &mut pf) {
                    return Ok(site);
                }
            }
        }
    }
    // A small map (an imported 4 km square) has no room for the full stand-off: every
    // candidate and direction at the longest stand-off that keeps both zones inside the map,
    // never under MIN_STAND_OFF_M. Maps that found a site above never get here.
    let (w, h) = (map.elevation.width_m(), map.elevation.height_m());
    for &(_, obj) in &cands {
        for k in 0..8 {
            let u = dir(k);
            let room = |p: f64, du: f64, len: f64| {
                if du.abs() < 1e-9 {
                    f64::INFINITY
                } else {
                    let lo = (p - EDGE_M) / du.abs();
                    let hi = (len - EDGE_M - p) / du.abs();
                    lo.min(hi)
                }
            };
            let fit = room(obj[0], u[0], w).min(room(obj[1], u[1], h)) - 10.0;
            let d = (stand_off * 0.7).min(fit);
            if d < MIN_STAND_OFF_M {
                continue;
            }
            if let Some(site) = try_axis(obj, u, d, &mut pf) {
                return Ok(site);
            }
        }
    }
    Err("NO USABLE OBJECTIVE AND AXIS ON THIS MAP".into())
}

/// The point at arc length fraction `f` along a route.
pub fn along(route: &[Vec2], f: f64) -> Vec2 {
    let total: f64 = route.windows(2).map(|w| dist(w[0], w[1])).sum();
    let mut want = total * f.clamp(0.0, 1.0);
    for w in route.windows(2) {
        let l = dist(w[0], w[1]);
        if want <= l && l > 0.0 {
            let t = want / l;
            return [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t];
        }
        want -= l;
    }
    *route.last().unwrap_or(&[0.0, 0.0])
}

/// Nearest standable point to `p` (spiral search to 400 m), avoiding `taken` by `gap` metres.
pub fn snap(map: &BakedMap, speed: &Grid<u8>, p: Vec2, taken: &[Vec2], gap: f64) -> Option<Vec2> {
    let free = |q: Vec2| standable(map, speed, q) && taken.iter().all(|t| dist(*t, q) >= gap);
    if free(p) {
        return Some(p);
    }
    for ring in 1..=20 {
        let r = ring as f64 * 20.0;
        let n = 8 * ring;
        for k in 0..n {
            let a = k as f64 * std::f64::consts::TAU / n as f64;
            let q = [p[0] + r * a.sin(), p[1] + r * a.cos()];
            if free(q) {
                return Some(q);
            }
        }
    }
    None
}
