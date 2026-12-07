//! Stage 4 — landform stamps (TERRAIN.md §3): discrete features that matter for hull-down
//! positions and dead ground, added to the eroded heightfield before flow routing (so basins
//! become lakes and gullies carry water like any other low line).
//!
//! - Swells: low elongated ridges, 1.5–3.5 m high and 150–400 m long (glacial and periglacial
//!   swells of the North European plain): a hull-down crest in otherwise open ground.
//! - Basins: closed hollows (kettle holes, ponds) 60–150 m across; the lake stage floods them.
//! - Gullies: V-shaped cuts 2–4 m deep down steep flanks along the steepest descent.
//! - Quarries: flat-floored pits with steep walls cut into a hillside.
//!
//! Sizes are generator tuning (estimates after typical landform dimensions), scaled per recipe.
//! Every stamp is placed from its own hash-keyed draws, so the result does not depend on
//! threads. Swells are added before erosion (`apply_before_erosion`), the rest after.

use terrain::{Heightfield, noise};

use crate::recipe::StampParams;

fn h01(k: u64, tag: i64, seed: u64) -> f64 {
    noise::hash01(k as i64, tag, seed)
}

fn count(per_km2: f64, area_km2: f64) -> u64 {
    libm::round(per_km2 * area_km2).max(0.0) as u64
}

/// Swells go on before erosion, so drainage cuts through them instead of being dammed.
pub fn apply_before_erosion(hf: &mut Heightfield, p: &StampParams, seed: u64) {
    let size = hf.z.w as f64 * hf.cell;
    let km2 = (size / 1000.0).powi(2);
    swells(hf, count(p.swells_per_km2, km2), p.scale, seed ^ 0x51);
}

/// Basins, gullies and quarries go on the eroded surface.
pub fn apply(hf: &mut Heightfield, p: &StampParams, seed: u64) {
    let size = hf.z.w as f64 * hf.cell;
    let km2 = (size / 1000.0).powi(2);
    basins(hf, count(p.basins_per_km2, km2), p.scale, seed ^ 0x52);
    gullies(hf, count(p.gullies_per_km2, km2), p.scale, seed ^ 0x53);
    quarries(hf, count(p.quarries_per_km2, km2), p.scale, seed ^ 0x54);
}

/// Add `f(x, y)` over the cells of the box `[x0, x1] × [y0, y1]` (metres).
fn over_box(hf: &mut Heightfield, b: [f64; 4], mut f: impl FnMut(f64, f64, f32) -> f32) {
    let c = hf.cell;
    let (w, h) = (hf.z.w, hf.z.h);
    let i0 = (b[0] / c).floor().max(0.0) as usize;
    let j0 = (b[1] / c).floor().max(0.0) as usize;
    let i1 = ((b[2] / c).ceil().max(0.0) as usize).min(w);
    let j1 = ((b[3] / c).ceil().max(0.0) as usize).min(h);
    for j in j0..j1 {
        for i in i0..i1 {
            let (x, y) = ((i as f64 + 0.5) * c, (j as f64 + 0.5) * c);
            let k = j * w + i;
            hf.z.data[k] = f(x, y, hf.z.data[k]);
        }
    }
}

fn swells(hf: &mut Heightfield, n: u64, scale: f64, seed: u64) {
    let size = hf.z.w as f64 * hf.cell;
    for k in 0..n {
        let (cx, cy) = (h01(k, 1, seed) * size, h01(k, 2, seed) * size);
        let len = 150.0 + 250.0 * h01(k, 3, seed);
        let wid = 40.0 + 40.0 * h01(k, 4, seed);
        let hgt = (1.5 + 2.0 * h01(k, 5, seed)) * scale;
        let az = h01(k, 6, seed) * std::f64::consts::PI;
        let (ux, uy) = (az.cos(), az.sin());
        let r = len.max(wid) * 1.2;
        over_box(hf, [cx - r, cy - r, cx + r, cy + r], |x, y, z| {
            let (dx, dy) = (x - cx, y - cy);
            let a = (dx * ux + dy * uy) / (len / 2.0);
            let b = (-dx * uy + dy * ux) / (wid / 2.0);
            let q = a * a + b * b;
            if q >= 1.0 {
                return z;
            }
            // Smooth dome: (1 - q)², zero slope at the rim.
            z + (hgt * (1.0 - q) * (1.0 - q)) as f32
        });
    }
}

/// Lowest-slope of `tries` random sites, away from the map edge.
fn flat_site(hf: &Heightfield, k: u64, tries: u64, margin: f64, seed: u64) -> [f64; 2] {
    let size = hf.z.w as f64 * hf.cell;
    let span = size - 2.0 * margin;
    let mut best = (f64::INFINITY, [size / 2.0, size / 2.0]);
    for t in 0..tries {
        let p = [margin + h01(k * 64 + t, 11, seed) * span, margin + h01(k * 64 + t, 12, seed) * span];
        let (gx, gy) = hf.gradient(p[0], p[1]);
        let s = gx.hypot(gy);
        if s < best.0 {
            best = (s, p);
        }
    }
    best.1
}

fn basins(hf: &mut Heightfield, n: u64, scale: f64, seed: u64) {
    for k in 0..n {
        let rad = 60.0 + 90.0 * h01(k, 3, seed);
        let depth = (2.0 + 2.5 * h01(k, 4, seed)) * scale;
        let [cx, cy] = flat_site(hf, k, 24, rad + 200.0, seed);
        over_box(hf, [cx - rad, cy - rad, cx + rad, cy + rad], |x, y, z| {
            let r = (x - cx).hypot(y - cy) / rad;
            if r >= 1.0 {
                return z;
            }
            let t = 1.0 - r * r;
            z - (depth * t * t) as f32
        });
    }
}

fn gullies(hf: &mut Heightfield, n: u64, scale: f64, seed: u64) {
    let size = hf.z.w as f64 * hf.cell;
    for k in 0..n {
        // A start on a steep flank: the steepest of a few draws.
        let mut start = (0.0, [0.0, 0.0]);
        for t in 0..16 {
            let p = [
                100.0 + h01(k * 32 + t, 21, seed) * (size - 200.0),
                100.0 + h01(k * 32 + t, 22, seed) * (size - 200.0),
            ];
            let (gx, gy) = hf.gradient(p[0], p[1]);
            let s = gx.hypot(gy);
            if s > start.0 {
                start = (s, p);
            }
        }
        if start.0 < 0.08 {
            continue;
        }
        let depth = (2.0 + 2.0 * h01(k, 23, seed)) * scale;
        let len = 200.0 + 200.0 * h01(k, 24, seed);
        // Trace the steepest descent in 4 m steps.
        let mut path = vec![start.1];
        let mut p = start.1;
        let mut walked = 0.0;
        while walked < len {
            let (gx, gy) = hf.gradient(p[0], p[1]);
            let g = gx.hypot(gy);
            if g < 0.02 {
                break;
            }
            p = [p[0] - gx / g * 4.0, p[1] - gy / g * 4.0];
            if p[0] < 0.0 || p[1] < 0.0 || p[0] > size || p[1] > size {
                break;
            }
            walked += 4.0;
            path.push(p);
        }
        if path.len() < 10 {
            continue;
        }
        // Carve a V: depth tapers in over the first and out over the last 20 % of the length.
        let half = 3.0 * depth;
        let nseg = path.len() - 1;
        let lo = path.iter().fold([f64::INFINITY; 2], |a, q| [a[0].min(q[0]), a[1].min(q[1])]);
        let hi = path.iter().fold([f64::NEG_INFINITY; 2], |a, q| [a[0].max(q[0]), a[1].max(q[1])]);
        over_box(hf, [lo[0] - half, lo[1] - half, hi[0] + half, hi[1] + half], |x, y, z| {
            let mut best = (f64::INFINITY, 0.0);
            for (s, w) in path.windows(2).enumerate() {
                let d = terrain::raster::seg_dist([x, y], w[0], w[1]);
                if d < best.0 {
                    best = (d, s as f64 / nseg as f64);
                }
            }
            let (d, t) = best;
            if d >= half {
                return z;
            }
            let taper = (t / 0.2).min((1.0 - t) / 0.2).clamp(0.0, 1.0);
            z - (depth * taper * (1.0 - d / half)) as f32
        });
    }
}

fn quarries(hf: &mut Heightfield, n: u64, scale: f64, seed: u64) {
    let size = hf.z.w as f64 * hf.cell;
    for k in 0..n {
        // A hillside: slope between 5 and 20 %.
        let mut site = None;
        for t in 0..32 {
            let p = [
                300.0 + h01(k * 64 + t, 31, seed) * (size - 600.0),
                300.0 + h01(k * 64 + t, 32, seed) * (size - 600.0),
            ];
            let (gx, gy) = hf.gradient(p[0], p[1]);
            let s = gx.hypot(gy);
            if (0.05..0.2).contains(&s) {
                site = Some(p);
                break;
            }
        }
        let Some([cx, cy]) = site else { continue };
        let rad = 50.0 + 50.0 * h01(k, 33, seed);
        let floor = (hf.height(cx, cy) - (6.0 + 6.0 * h01(k, 34, seed)) * scale) as f32;
        // Walls 2:1 from the floor's edge.
        let r = rad + 30.0;
        over_box(hf, [cx - r, cy - r, cx + r, cy + r], |x, y, z| {
            let d = (x - cx).hypot(y - cy);
            let lim = floor + ((d - rad).max(0.0) * 2.0) as f32;
            z.min(lim)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use terrain::Grid;

    fn flat(n: usize) -> Heightfield {
        Heightfield::new(Grid::new(n, n, 100.0), 4.0)
    }

    #[test]
    fn swells_rise_and_basins_sink_by_their_size() {
        let mut hf = flat(250);
        swells(&mut hf, 3, 1.0, 9);
        let hi = hf.z.data.iter().copied().fold(f32::MIN, f32::max);
        assert!((101.5..=103.6).contains(&hi), "swell crest {hi}");
        let mut hf = flat(250);
        basins(&mut hf, 2, 1.0, 9);
        let lo = hf.z.data.iter().copied().fold(f32::MAX, f32::min);
        assert!((95.4..=98.1).contains(&lo), "basin floor {lo}");
    }

    #[test]
    fn stamps_are_deterministic() {
        let mut a = flat(200);
        let mut b = flat(200);
        let p = StampParams {
            swells_per_km2: 2.0,
            basins_per_km2: 1.0,
            gullies_per_km2: 1.0,
            quarries_per_km2: 0.5,
            scale: 1.0,
        };
        for hf in [&mut a, &mut b] {
            apply_before_erosion(hf, &p, 3);
            apply(hf, &p, 3);
        }
        assert_eq!(a, b);
    }
}
