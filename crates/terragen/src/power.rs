//! Overhead power lines (TERRAIN.md §5.7; plan AIR-SUPPORT §7, TODO AS7): lines between two
//! opposite map edges on straight spans between angle pylons, routed round towns, villages and
//! water and across forest only where they must (a cleared corridor). They do not change the
//! ground; helicopters climb over the wires. Opt-in per recipe, so maps without it keep their
//! bake.

use sim_data::TerrainData;
use terrain::features::{PowerLine, PowerLineProps};
use terrain::path::Pathfinder;
use terrain::{Grid, Heightfield, Vec2, noise};

use crate::recipe::PowerParams;

const COARSE: usize = 8;

/// Up to `p.lines` lines, each from a seeded edge point to the opposite edge.
pub fn route(
    hf: &Heightfield,
    landcover: &Grid<u8>,
    p: &PowerParams,
    td: &TerrainData,
    seed: u64,
    first_id: u32,
) -> Vec<PowerLine> {
    let cell = hf.cell * COARSE as f64;
    let (w, h) = (hf.z.w / COARSE, hf.z.h / COARSE);
    let size = hf.z.w as f64 * hf.cell;
    // Cost: open ground is cheap; settlements and water are avoided, forest costs a corridor.
    let mut speed = Grid::new(w, h, 1u8);
    for j in 0..h {
        for i in 0..w {
            let lc = td.landcover(landcover.get((i * COARSE).min(landcover.w - 1), (j * COARSE).min(landcover.h - 1)));
            let v = if lc.is_water {
                5.0
            } else if lc.name == "town" || lc.name == "village" {
                3.0
            } else if lc.is_forest {
                40.0
            } else {
                100.0
            };
            speed.set(i, j, v as u8);
        }
    }
    let mut out = Vec::new();
    for n in 0..p.lines {
        let s = noise::hash_u64(seed ^ (n as u64 + 1).wrapping_mul(0x2545_f491_4f6c_dd1d));
        let t0 = 0.15 + 0.7 * noise::hash01(1, 2, s);
        let t1 = 0.15 + 0.7 * noise::hash01(3, 4, s);
        let inset = cell * 0.5;
        let (a, b): (Vec2, Vec2) = if noise::hash01(5, 6, s) < 0.5 {
            ([inset, t0 * size], [size - inset, t1 * size])
        } else {
            ([t0 * size, inset], [t1 * size, size - inset])
        };
        let Some(route) = Pathfinder::new().find(&speed, cell, a, b) else { continue };
        let legs = straighten(&route, p.straight_tolerance_m);
        let points = pylons(&legs, p.span_m);
        if points.len() >= 2 {
            out.push(PowerLine {
                id: first_id + out.len() as u32,
                points,
                props: PowerLineProps {
                    wire_height_m: p.wire_height_m as f32,
                    pylon_height_m: p.pylon_height_m as f32,
                },
            });
        }
    }
    out
}

/// Douglas-Peucker: the angle pylons of a line that follows `pts` within `tol` metres.
pub fn straighten(pts: &[Vec2], tol: f64) -> Vec<Vec2> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    let (k, d) = pts[1..pts.len() - 1]
        .iter()
        .enumerate()
        .map(|(k, &p)| (k + 1, terrain::raster::seg_dist(p, a, b)))
        .fold((0, -1.0), |m, x| if x.1 > m.1 { x } else { m });
    if d <= tol {
        return vec![a, b];
    }
    let mut left = straighten(&pts[..=k], tol);
    left.pop();
    left.extend(straighten(&pts[k..], tol));
    left
}

/// Pylons along straight legs: every angle point, and in between at no more than `span` m.
pub fn pylons(legs: &[Vec2], span: f64) -> Vec<Vec2> {
    let mut out = Vec::new();
    for s in legs.windows(2) {
        let (a, b) = (s[0], s[1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let n = (len / span).ceil().max(1.0) as usize;
        for k in 0..n {
            let t = k as f64 / n as f64;
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    if let Some(&last) = legs.last() {
        out.push(last);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_are_straight_and_no_longer_than_the_span() {
        let route: Vec<Vec2> =
            (0..=100).map(|i| [i as f64 * 40.0, if i < 50 { 0.0 } else { (i - 50) as f64 * 20.0 }]).collect();
        let legs = straighten(&route, 30.0);
        assert_eq!(legs.len(), 3, "{legs:?}");
        let p = pylons(&legs, 300.0);
        assert!(p.windows(2).all(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]) <= 300.0 + 1e-9));
        assert_eq!(p.first(), route.first());
        assert_eq!(p.last(), route.last());
    }
}
