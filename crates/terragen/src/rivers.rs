//! Stage 3 — rivers from flow accumulation, with hydraulic geometry (Leopold & Maddock 1953):
//! width = a·A^b, depth = c·A^d (A = drainage area in km², a proxy for discharge).
//! Rivers are emitted as vector features, carved later by the baker.

use terrain::Heightfield;
use terrain::contour::simplify;
use terrain::features::{River, RiverProps};

use crate::hydro::Flow;
use crate::recipe::RiverParams;

pub fn extract(hf: &Heightfield, flow: &Flow, p: &RiverParams) -> Vec<River> {
    let (w, h) = (hf.z.w, hf.z.h);
    let n = w * h;
    let min_a = p.min_area_m2 as f32;
    let channel = |k: usize| flow.area[k] >= min_a;
    // A head is a channel cell with no channel cell draining into it.
    let mut has_upstream = vec![false; n];
    for k in 0..n {
        let r = flow.receiver[k] as usize;
        if r != k && channel(k) {
            has_upstream[r] = true;
        }
    }
    // Process heads from the largest catchment down so main stems are traced first.
    let mut heads: Vec<usize> = (0..n).filter(|&k| channel(k) && !has_upstream[k]).collect();
    heads.sort_by(|&a, &b| {
        let oa = outlet_area(flow, a);
        let ob = outlet_area(flow, b);
        ob.total_cmp(&oa).then(a.cmp(&b))
    });
    let mut visited = vec![false; n];
    let mut rivers = Vec::new();
    let cell = hf.cell;
    let centre = |k: usize| [((k % w) as f64 + 0.5) * cell, ((k / w) as f64 + 0.5) * cell];
    for head in heads {
        let mut cells = vec![head];
        let mut c = head;
        visited[c] = true;
        loop {
            let r = flow.receiver[c] as usize;
            if r == c {
                break;
            }
            cells.push(r);
            if visited[r] {
                break; // joined an existing river
            }
            visited[r] = true;
            c = r;
        }
        let pts: Vec<[f32; 2]> = cells
            .iter()
            .map(|&k| {
                let p = centre(k);
                [p[0] as f32, p[1] as f32]
            })
            .collect();
        let length = cells.len() as f64 * cell;
        if length < p.min_length_m {
            continue;
        }
        let simp = simplify(&pts, (cell * 0.8) as f32, false);
        let pts = chaikin(&simp.iter().map(|q| [q[0] as f64, q[1] as f64]).collect::<Vec<_>>());
        let (mut width, mut depth) = (Vec::new(), Vec::new());
        for q in &pts {
            let (i, j) = hf.cell_of(q[0], q[1]);
            // Use the largest drainage area in the 3x3 neighbourhood (smoothed points may sit off-channel).
            let mut a: f32 = 0.0;
            for dj in -1i64..=1 {
                for di in -1i64..=1 {
                    let (x, y) = (i as i64 + di, j as i64 + dj);
                    if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                        a = a.max(flow.area[y as usize * w + x as usize]);
                    }
                }
            }
            let a_km2 = (a.max(min_a) as f64) / 1e6;
            width.push((p.width_coef * libm::pow(a_km2, p.width_exp)) as f32);
            depth.push((p.depth_coef * libm::pow(a_km2, p.depth_exp)) as f32);
        }
        rivers.push(River {
            id: rivers.len() as u32 + 1,
            points: pts,
            props: RiverProps { width_m: width, depth_m: depth },
        });
    }
    rivers
}

fn outlet_area(flow: &Flow, mut c: usize) -> f32 {
    let mut steps = 0;
    while flow.receiver[c] as usize != c && steps < 1_000_000 {
        c = flow.receiver[c] as usize;
        steps += 1;
    }
    flow.area[c]
}

/// One round of Chaikin corner cutting (keeps the end points).
fn chaikin(p: &[[f64; 2]]) -> Vec<[f64; 2]> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let mut out = vec![p[0]];
    for w in p.windows(2) {
        let (a, b) = (w[0], w[1]);
        out.push([0.75 * a[0] + 0.25 * b[0], 0.75 * a[1] + 0.25 * b[1]]);
        out.push([0.25 * a[0] + 0.75 * b[0], 0.25 * a[1] + 0.75 * b[1]]);
    }
    out.push(*p.last().unwrap());
    out
}

/// Fords (TODO D7, TERRAIN.md §5.2): crossing points on shallow reaches with gentle banks, away
/// from the road bridges and from each other. The depth is the deepest channel depth near the
/// point, so the baker's clamp leaves the carved water as it was; the bottom follows the soil and
/// the reach's gradient (steep reaches keep a gravel bed).
pub fn place_fords(
    hf: &Heightfield,
    rivers: &[River],
    roads: &[terrain::features::Road],
    soil: &terrain::Grid<u8>,
    td: &sim_data::TerrainData,
    first_id: u32,
) -> Vec<terrain::features::Ford> {
    use terrain::features::{Ford, FordBottom, FordProps};
    use terrain::raster::seg_dist;
    const MAX_DEPTH: f32 = 1.0;
    const SPACING: f64 = 1500.0;
    const FROM_BRIDGE: f64 = 400.0;
    const FROM_SOURCE: f64 = 500.0;
    let size = hf.z.w as f64 * hf.cell;
    let soil_name = |p: [f64; 2]| {
        let (i, j) = hf.cell_of(p[0], p[1]);
        td.soil(soil.get(i, j)).name.as_str()
    };
    let crossings: Vec<[f64; 2]> = roads
        .iter()
        .flat_map(|r| r.points.windows(2))
        .flat_map(|s| {
            rivers
                .iter()
                .flat_map(move |rv| rv.points.windows(2))
                .filter_map(move |t| segment_cross(s[0], s[1], t[0], t[1]))
        })
        .collect();
    let mut out: Vec<Ford> = Vec::new();
    for r in rivers {
        let n = r.points.len();
        let mut from_start = 0.0;
        for k in 1..n.saturating_sub(1) {
            from_start += dist(r.points[k - 1], r.points[k]);
            let p = r.points[k];
            // Not at the head of a stream, where vehicles drive round it.
            if from_start < FROM_SOURCE {
                continue;
            }
            let (d, wd) = (r.props.depth_m[k], r.props.width_m[k]);
            if d > MAX_DEPTH || wd > 15.0 {
                continue;
            }
            if p[0] < 100.0 || p[1] < 100.0 || p[0] > size - 100.0 || p[1] > size - 100.0 {
                continue;
            }
            if crossings.iter().any(|c| dist(*c, p) < FROM_BRIDGE) || out.iter().any(|f| dist(f.at, p) < SPACING) {
                continue;
            }
            // Not at a confluence: no other river within 60 m.
            if rivers.iter().any(|o| o.id != r.id && o.points.windows(2).any(|s| seg_dist(p, s[0], s[1]) < 60.0)) {
                continue;
            }
            // Gentle banks: the ground either side, beyond the bank, within 12 % of the bed's level.
            let (a, b) = (r.points[k - 1], r.points[k + 1]);
            let len = dist(a, b).max(1e-6);
            let nrm = [-(b[1] - a[1]) / len, (b[0] - a[0]) / len];
            let off = wd as f64 / 2.0 + 10.0;
            let z0 = hf.height(p[0], p[1]);
            let gentle = [-1.0, 1.0].iter().all(|&sgn| {
                let q = [p[0] + nrm[0] * off * sgn, p[1] + nrm[1] * off * sgn];
                (hf.height(q[0], q[1]) - z0).abs() / off < 0.12
            });
            if !gentle {
                continue;
            }
            // Deepest channel depth within 60 m along the river (the baker's clamp is then a no-op).
            let mut s = 0.0;
            let mut depth = d;
            for j in (0..k).rev() {
                s += dist(r.points[j], r.points[j + 1]);
                if s > 60.0 {
                    break;
                }
                depth = depth.max(r.props.depth_m[j]);
            }
            s = 0.0;
            for j in k + 1..n {
                s += dist(r.points[j - 1], r.points[j]);
                if s > 60.0 {
                    break;
                }
                depth = depth.max(r.props.depth_m[j]);
            }
            if depth > MAX_DEPTH {
                continue;
            }
            let gradient = (hf.height(a[0], a[1]) - hf.height(b[0], b[1])).abs() / len;
            let bottom = match soil_name(p) {
                "gravel" => FordBottom::Gravel,
                _ if gradient > 0.004 => FordBottom::Gravel,
                "sand" => FordBottom::Sand,
                _ => FordBottom::Mud,
            };
            out.push(Ford {
                id: first_id + out.len() as u32,
                at: p,
                props: FordProps { depth_m: (depth * 10.0).ceil() / 10.0, bottom },
            });
        }
    }
    out
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    libm::hypot(a[0] - b[0], a[1] - b[1])
}

/// Intersection point of segments a-b and c-d, if they cross.
pub(crate) fn segment_cross(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> Option<[f64; 2]> {
    let r = [b[0] - a[0], b[1] - a[1]];
    let s = [d[0] - c[0], d[1] - c[1]];
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() < 1e-12 {
        return None;
    }
    let t = ((c[0] - a[0]) * s[1] - (c[1] - a[1]) * s[0]) / den;
    let u = ((c[0] - a[0]) * r[1] - (c[1] - a[1]) * r[0]) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| [a[0] + t * r[0], a[1] + t * r[1]])
}
