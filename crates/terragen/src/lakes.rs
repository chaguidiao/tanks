//! Lakes (TERRAIN.md §3 stage 3): closed depressions of the heightfield that the
//! Priority-Flood fill (`hydro::Flow::filled`) raises by more than the recipe's depth over more
//! than its area hold water up to their spill level. Each becomes a `Lake` feature: the shore
//! traced by marching squares round the flooded cells, and the level.

use std::collections::VecDeque;

use terrain::contour::{self, ContourSpec};
use terrain::features::{Lake, LakeProps};
use terrain::{Grid, Heightfield};

use crate::hydro::Flow;
use crate::recipe::LakeParams;

/// Lakes in raster order of their first cell. Depressions touching the map edge are skipped
/// (they drain off the map).
pub fn extract(hf: &Heightfield, flow: &Flow, p: &LakeParams, first_id: u32) -> Vec<Lake> {
    let (w, h) = (hf.z.w, hf.z.h);
    let cell = hf.cell;
    let depth = |k: usize| flow.filled[k] - hf.z.data[k];
    let mut seen = vec![false; w * h];
    let mut mask = Grid::new(w, h, 0.0f32);
    let mut found: Vec<(f64, Lake)> = Vec::new();
    for start in 0..w * h {
        if seen[start] || depth(start) <= 0.05 {
            continue;
        }
        // 4-connected region of flooded cells.
        let mut region = Vec::new();
        let mut q = VecDeque::from([start]);
        seen[start] = true;
        let mut edge = false;
        let mut deepest = 0.0f32;
        while let Some(k) = q.pop_front() {
            region.push(k);
            let (i, j) = (k % w, k / w);
            edge |= i == 0 || j == 0 || i == w - 1 || j == h - 1;
            deepest = deepest.max(depth(k));
            let nb = [(i.wrapping_sub(1), j), (i + 1, j), (i, j.wrapping_sub(1)), (i, j + 1)];
            for (a, b) in nb {
                if a < w && b < h {
                    let n = b * w + a;
                    if !seen[n] && depth(n) > 0.05 {
                        seen[n] = true;
                        q.push_back(n);
                    }
                }
            }
        }
        let area = region.len() as f64 * cell * cell;
        if edge || area < p.min_area_m2 || area > p.max_area_m2 || (deepest as f64) < p.min_depth_m {
            continue;
        }
        let level = region.iter().map(|&k| flow.filled[k]).fold(f32::NEG_INFINITY, f32::max);
        let (mut i0, mut j0, mut i1, mut j1) = (w, h, 0, 0);
        for &k in &region {
            mask.data[k] = 0.9;
            let (i, j) = (k % w, k / w);
            (i0, j0, i1, j1) = (i0.min(i), j0.min(j), i1.max(i), j1.max(j));
        }
        let win = [i0.saturating_sub(2), j0.saturating_sub(2), (i1 + 2).min(w - 1), (j1 + 2).min(h - 1)];
        let spec = ContourSpec { interval: 0.5, intermediate_every: 0.5, index_every: 0.5, simplify_m: cell * 0.5 };
        let lines = contour::extract_window(&Heightfield::new(mask.clone(), cell), &spec, win);
        for &k in &region {
            mask.data[k] = 0.0;
        }
        let Some(shore) = lines.into_iter().filter(|l| l.closed).max_by_key(|l| l.points.len()) else { continue };
        let mut ring: Vec<[f64; 2]> = shore.points.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
        if ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
        }
        if ring.len() < 3 {
            continue;
        }
        let level_m = (libm::round(level as f64 * 100.0) / 100.0) as f32;
        found.push((area, Lake { id: 0, ring, props: LakeProps { level_m } }));
    }
    // The largest, up to the recipe's density; then raster order for the ids.
    let km2 = (w as f64 * cell) * (h as f64 * cell) / 1e6;
    let keep = libm::round(p.per_10km2 * km2 / 10.0).max(0.0) as usize;
    let mut order: Vec<usize> = (0..found.len()).collect();
    order.sort_by(|&a, &b| found[b].0.total_cmp(&found[a].0).then(a.cmp(&b)));
    order.truncate(keep);
    order.sort_unstable();
    order.into_iter().enumerate().map(|(n, k)| Lake { id: first_id + n as u32, ..found[k].1.clone() }).collect()
}

/// Mark the cells of the lakes as `water` land cover (so later stages route round them).
pub fn stamp(landcover: &mut Grid<u8>, hf: &Heightfield, lakes: &[Lake], water: u8) {
    let (w, h) = (hf.z.w, hf.z.h);
    for l in lakes {
        terrain::raster::fill_polygon(&l.ring, hf.cell, w, h, |i, j| {
            if hf.z.get(i, j) < l.props.level_m - 0.05 {
                landcover.set(i, j, water);
            }
        });
    }
}
